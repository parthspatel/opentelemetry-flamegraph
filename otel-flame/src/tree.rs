use crate::model::*;
use std::collections::HashMap;

/// A node in the span tree, with its span and children.
#[derive(Debug, Clone)]
pub struct SpanNode {
    pub span: Span,
    pub children: Vec<SpanNode>,
}

impl SpanNode {
    /// Maximum depth of the subtree rooted at this node.
    pub fn max_depth(&self) -> usize {
        if self.children.is_empty() {
            1
        } else {
            1 + self.children.iter().map(|c| c.max_depth()).max().unwrap_or(0)
        }
    }

    /// Total number of spans in this subtree (inclusive).
    pub fn span_count(&self) -> usize {
        1 + self.children.iter().map(|c| c.span_count()).sum::<usize>()
    }

    /// Sort children recursively by start time.
    pub fn sort_by_start_time(&mut self) {
        self.children.sort_by_key(|c| c.span.start_time_ns);
        for child in &mut self.children {
            child.sort_by_start_time();
        }
    }

    /// Sort children recursively by name (for aggregated flame graphs).
    pub fn sort_by_name(&mut self) {
        self.children.sort_by(|a, b| a.span.name.cmp(&b.span.name));
        for child in &mut self.children {
            child.sort_by_name();
        }
    }
}

/// Builds a forest of span trees from a flat list of spans.
///
/// Returns the root nodes and any warnings about structural issues.
pub struct SpanTree;

impl SpanTree {
    pub fn build(trace: &Trace) -> (Vec<SpanNode>, ParseWarnings) {
        let mut warnings = ParseWarnings::new();

        if trace.spans.is_empty() {
            return (vec![], warnings);
        }

        // Index spans by ID
        let mut span_map: HashMap<&str, &Span> = HashMap::new();
        let mut seen_ids: std::collections::HashSet<&str> = std::collections::HashSet::new();
        let mut valid_spans: Vec<&Span> = Vec::new();

        for span in &trace.spans {
            if !seen_ids.insert(&span.span_id) {
                warnings.push(
                    WarningKind::DuplicateSpanId,
                    format!("Duplicate span ID: {}", span.span_id),
                    Some(span.span_id.clone()),
                );
                continue;
            }
            if span.start_time_ns == 0 && span.end_time_ns == 0 {
                warnings.push(
                    WarningKind::MissingTimestamp,
                    format!("Span {} has no timing data", span.span_id),
                    Some(span.span_id.clone()),
                );
                continue;
            }
            span_map.insert(&span.span_id, span);
            valid_spans.push(span);
        }

        // Build children map
        let mut children_map: HashMap<&str, Vec<&Span>> = HashMap::new();
        let mut root_spans: Vec<&Span> = Vec::new();

        for span in &valid_spans {
            match &span.parent_span_id {
                Some(parent_id) if span_map.contains_key(parent_id.as_str()) => {
                    children_map
                        .entry(parent_id.as_str())
                        .or_default()
                        .push(span);
                }
                Some(parent_id) => {
                    // Orphan span — parent not found
                    warnings.push(
                        WarningKind::OrphanSpan,
                        format!(
                            "Span {} references missing parent {}",
                            span.span_id, parent_id
                        ),
                        Some(span.span_id.clone()),
                    );
                    root_spans.push(span);
                }
                None => {
                    root_spans.push(span);
                }
            }
        }

        // Check for clock skew and clamp
        // (done during node construction)

        // Recursively build tree
        fn build_node(
            span: &Span,
            children_map: &HashMap<&str, Vec<&Span>>,
            warnings: &mut ParseWarnings,
        ) -> SpanNode {
            let children = children_map
                .get(span.span_id.as_str())
                .map(|kids| {
                    kids.iter()
                        .map(|child| {
                            // Check clock skew
                            if child.start_time_ns < span.start_time_ns {
                                warnings.push(
                                    WarningKind::ClockSkew,
                                    format!(
                                        "Span {} starts before parent {}",
                                        child.span_id, span.span_id
                                    ),
                                    Some(child.span_id.clone()),
                                );
                            }
                            build_node(child, children_map, warnings)
                        })
                        .collect()
                })
                .unwrap_or_default();

            SpanNode {
                span: span.clone(),
                children,
            }
        }

        // Sort roots by start time
        let mut root_spans = root_spans;
        root_spans.sort_by_key(|s| s.start_time_ns);

        let roots: Vec<SpanNode> = root_spans
            .iter()
            .map(|s| build_node(s, &children_map, &mut warnings))
            .collect();

        (roots, warnings)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_span(id: &str, parent: Option<&str>, start: u64, end: u64) -> Span {
        Span {
            span_id: id.to_string(),
            parent_span_id: parent.map(|s| s.to_string()),
            trace_id: "trace-1".to_string(),
            name: format!("span-{id}"),
            service_name: "test-service".to_string(),
            kind: SpanKind::Internal,
            start_time_ns: start,
            end_time_ns: end,
            status: SpanStatus::Unset,
            attributes: HashMap::new(),
            events: vec![],
        }
    }

    #[test]
    fn test_empty_trace() {
        let trace = Trace {
            trace_id: "t1".into(),
            spans: vec![],
        };
        let (roots, warnings) = SpanTree::build(&trace);
        assert!(roots.is_empty());
        assert!(warnings.is_empty());
    }

    #[test]
    fn test_single_root() {
        let trace = Trace {
            trace_id: "t1".into(),
            spans: vec![make_span("a", None, 0, 100)],
        };
        let (roots, warnings) = SpanTree::build(&trace);
        assert_eq!(roots.len(), 1);
        assert_eq!(roots[0].span.span_id, "a");
        assert!(roots[0].children.is_empty());
        assert!(warnings.is_empty());
    }

    #[test]
    fn test_parent_child() {
        let trace = Trace {
            trace_id: "t1".into(),
            spans: vec![
                make_span("a", None, 0, 100),
                make_span("b", Some("a"), 10, 50),
                make_span("c", Some("a"), 60, 90),
            ],
        };
        let (roots, warnings) = SpanTree::build(&trace);
        assert_eq!(roots.len(), 1);
        assert_eq!(roots[0].children.len(), 2);
        assert_eq!(roots[0].children[0].span.span_id, "b");
        assert_eq!(roots[0].children[1].span.span_id, "c");
        assert!(warnings.is_empty());
    }

    #[test]
    fn test_deep_tree() {
        let trace = Trace {
            trace_id: "t1".into(),
            spans: vec![
                make_span("a", None, 0, 100),
                make_span("b", Some("a"), 10, 90),
                make_span("c", Some("b"), 20, 80),
                make_span("d", Some("c"), 30, 70),
            ],
        };
        let (roots, _) = SpanTree::build(&trace);
        assert_eq!(roots[0].max_depth(), 4);
        assert_eq!(roots[0].span_count(), 4);
    }

    #[test]
    fn test_orphan_span() {
        let trace = Trace {
            trace_id: "t1".into(),
            spans: vec![
                make_span("a", None, 0, 100),
                make_span("b", Some("missing"), 10, 50),
            ],
        };
        let (roots, warnings) = SpanTree::build(&trace);
        // Orphan becomes a root
        assert_eq!(roots.len(), 2);
        assert!(warnings.has_errors_of_kind(WarningKind::OrphanSpan));
    }

    #[test]
    fn test_duplicate_span_id() {
        let trace = Trace {
            trace_id: "t1".into(),
            spans: vec![
                make_span("a", None, 0, 100),
                make_span("a", None, 50, 150),
            ],
        };
        let (roots, warnings) = SpanTree::build(&trace);
        assert_eq!(roots.len(), 1); // First one kept
        assert!(warnings.has_errors_of_kind(WarningKind::DuplicateSpanId));
    }

    #[test]
    fn test_missing_timestamp() {
        let trace = Trace {
            trace_id: "t1".into(),
            spans: vec![make_span("a", None, 0, 0), make_span("b", None, 10, 50)],
        };
        let (roots, warnings) = SpanTree::build(&trace);
        assert_eq!(roots.len(), 1);
        assert_eq!(roots[0].span.span_id, "b");
        assert!(warnings.has_errors_of_kind(WarningKind::MissingTimestamp));
    }

    #[test]
    fn test_clock_skew() {
        let trace = Trace {
            trace_id: "t1".into(),
            spans: vec![
                make_span("a", None, 100, 500),
                make_span("b", Some("a"), 50, 200), // starts before parent
            ],
        };
        let (roots, warnings) = SpanTree::build(&trace);
        assert_eq!(roots.len(), 1);
        assert_eq!(roots[0].children.len(), 1);
        assert!(warnings.has_errors_of_kind(WarningKind::ClockSkew));
    }

    #[test]
    fn test_multiple_roots() {
        let trace = Trace {
            trace_id: "t1".into(),
            spans: vec![
                make_span("a", None, 0, 100),
                make_span("b", None, 200, 300),
            ],
        };
        let (roots, warnings) = SpanTree::build(&trace);
        assert_eq!(roots.len(), 2);
        assert!(warnings.is_empty());
    }

    #[test]
    fn test_sort_by_start_time() {
        let trace = Trace {
            trace_id: "t1".into(),
            spans: vec![
                make_span("a", None, 0, 100),
                make_span("c", Some("a"), 60, 90),
                make_span("b", Some("a"), 10, 50),
            ],
        };
        let (mut roots, _) = SpanTree::build(&trace);
        roots[0].sort_by_start_time();
        assert_eq!(roots[0].children[0].span.span_id, "b");
        assert_eq!(roots[0].children[1].span.span_id, "c");
    }

    #[test]
    fn test_sort_by_name() {
        let trace = Trace {
            trace_id: "t1".into(),
            spans: vec![
                make_span("a", None, 0, 100),
                make_span("c", Some("a"), 60, 90),
                make_span("b", Some("a"), 10, 50),
            ],
        };
        let (mut roots, _) = SpanTree::build(&trace);
        roots[0].sort_by_name();
        // "span-b" comes before "span-c" alphabetically
        assert_eq!(roots[0].children[0].span.span_id, "b");
        assert_eq!(roots[0].children[1].span.span_id, "c");
    }

    #[test]
    fn test_complex_tree() {
        // A realistic multi-service trace
        let mut spans = vec![
            make_span("root", None, 0, 1000),
            make_span("auth", Some("root"), 10, 100),
            make_span("db-query-1", Some("auth"), 20, 80),
            make_span("handler", Some("root"), 100, 900),
            make_span("db-query-2", Some("handler"), 150, 400),
            make_span("cache-check", Some("handler"), 110, 140),
            make_span("response", Some("root"), 900, 990),
        ];
        // Make services realistic
        spans[0].service_name = "api-gateway".into();
        spans[1].service_name = "auth-service".into();
        spans[2].service_name = "auth-service".into();
        spans[3].service_name = "api-gateway".into();
        spans[4].service_name = "database".into();
        spans[5].service_name = "cache".into();
        spans[6].service_name = "api-gateway".into();

        let trace = Trace {
            trace_id: "t1".into(),
            spans,
        };
        let (roots, warnings) = SpanTree::build(&trace);
        assert!(warnings.is_empty());
        assert_eq!(roots.len(), 1);
        assert_eq!(roots[0].children.len(), 3); // auth, handler, response
        assert_eq!(roots[0].max_depth(), 3);
        assert_eq!(roots[0].span_count(), 7);
    }
}

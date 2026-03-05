use crate::model::*;
use crate::tree::{SpanNode, SpanTree};
use std::collections::HashMap;

/// How to transform the trace into a flame graph.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TransformMode {
    /// Time-ordered flame chart — x-axis is wall clock time.
    /// Shows parallelism and temporal relationships.
    FlameChart,
    /// Aggregated flame graph — identical span paths are merged.
    /// X-axis is total duration. Sorted alphabetically.
    FlameGraph,
}

impl Default for TransformMode {
    fn default() -> Self {
        Self::FlameChart
    }
}

/// Metadata about a single frame in the flame graph.
#[derive(Debug, Clone, PartialEq)]
pub struct FrameMetadata {
    pub service_name: String,
    pub span_kind: SpanKind,
    pub status: SpanStatus,
    pub span_id: Option<String>,
    pub duration_ns: u64,
    pub attributes: HashMap<String, AttributeValue>,
    /// Number of spans merged into this frame (for FlameGraph mode).
    pub merge_count: u32,
}

/// A single frame in the flame graph.
#[derive(Debug, Clone, PartialEq)]
pub struct FlameFrame {
    /// Display name of this frame.
    pub name: String,
    /// Nesting depth (0 = root level).
    pub depth: usize,
    /// Normalized x position (0.0 to 1.0).
    pub x_start: f64,
    /// Normalized width (0.0 to 1.0).
    pub width: f64,
    /// Frame metadata for rendering.
    pub metadata: FrameMetadata,
    /// Child frames.
    pub children: Vec<FlameFrame>,
}

/// A complete flame graph ready for rendering.
#[derive(Debug, Clone)]
pub struct FlameGraph {
    /// Root-level frames.
    pub root_frames: Vec<FlameFrame>,
    /// Total duration of the trace in nanoseconds.
    pub total_duration_ns: u64,
    /// Maximum depth of any frame.
    pub max_depth: usize,
    /// Title for the flame graph.
    pub title: String,
    /// The transform mode used.
    pub mode: TransformMode,
    /// Total number of frames.
    pub frame_count: usize,
}

impl FlameGraph {
    /// Build a flame graph from a trace.
    pub fn from_trace(trace: &Trace, mode: TransformMode) -> (Self, ParseWarnings) {
        let (roots, warnings) = SpanTree::build(trace);

        if roots.is_empty() {
            return (
                FlameGraph {
                    root_frames: vec![],
                    total_duration_ns: 0,
                    max_depth: 0,
                    title: "Empty trace".into(),
                    mode,
                    frame_count: 0,
                },
                warnings,
            );
        }

        let total_duration_ns = trace.duration_ns();
        let trace_start = trace.start_time_ns();

        let root_frames = match mode {
            TransformMode::FlameChart => {
                Self::build_flame_chart(&roots, trace_start, total_duration_ns, 0)
            }
            TransformMode::FlameGraph => {
                Self::build_flame_graph(&roots, total_duration_ns)
            }
        };

        let max_depth = Self::compute_max_depth(&root_frames);
        let frame_count = Self::count_frames(&root_frames);
        let services = trace.service_names().join(", ");
        let title = format!(
            "Trace {} ({}) — {:.2}ms",
            &trace.trace_id,
            services,
            total_duration_ns as f64 / 1_000_000.0
        );

        (
            FlameGraph {
                root_frames,
                total_duration_ns,
                max_depth,
                title,
                mode,
                frame_count,
            },
            warnings,
        )
    }

    fn build_flame_chart(
        roots: &[SpanNode],
        trace_start: u64,
        total_duration: u64,
        depth: usize,
    ) -> Vec<FlameFrame> {
        if total_duration == 0 {
            return vec![];
        }

        let mut sorted_roots = roots.to_vec();
        sorted_roots.sort_by_key(|n| n.span.start_time_ns);

        sorted_roots
            .iter()
            .map(|node| {
                let x_start =
                    (node.span.start_time_ns.saturating_sub(trace_start)) as f64 / total_duration as f64;
                let width = node.span.duration_ns() as f64 / total_duration as f64;

                let children = Self::build_flame_chart(
                    &node.children,
                    trace_start,
                    total_duration,
                    depth + 1,
                );

                FlameFrame {
                    name: node.span.name.clone(),
                    depth,
                    x_start,
                    width,
                    metadata: FrameMetadata {
                        service_name: node.span.service_name.clone(),
                        span_kind: node.span.kind,
                        status: node.span.status,
                        span_id: Some(node.span.span_id.clone()),
                        duration_ns: node.span.duration_ns(),
                        attributes: node.span.attributes.clone(),
                        merge_count: 1,
                    },
                    children,
                }
            })
            .collect()
    }

    fn build_flame_graph(roots: &[SpanNode], total_duration: u64) -> Vec<FlameFrame> {
        if total_duration == 0 {
            return vec![];
        }

        // Collect all paths and their durations
        let mut path_durations: HashMap<Vec<String>, (u64, SpanNode)> = HashMap::new();
        for root in roots {
            Self::collect_paths(root, &mut vec![], &mut path_durations);
        }

        // Build the merged tree
        let mut merged: HashMap<String, MergedNode> = HashMap::new();
        for root in roots {
            Self::merge_node(root, &mut merged);
        }

        // Convert merged tree to frames
        let total_root_duration: u64 = merged.values().map(|n| n.total_duration).sum();
        let scale = if total_root_duration > 0 {
            total_duration as f64 / total_root_duration as f64
        } else {
            1.0
        };

        let mut entries: Vec<_> = merged.into_iter().collect();
        entries.sort_by(|a, b| a.0.cmp(&b.0));

        let mut x_cursor = 0.0;
        entries
            .into_iter()
            .map(|(name, node)| {
                let width = (node.total_duration as f64 * scale) / total_duration as f64;
                let frame = Self::merged_to_frame(&name, &node, x_cursor, width, 0, total_duration);
                x_cursor += width;
                frame
            })
            .collect()
    }

    fn collect_paths(
        node: &SpanNode,
        current_path: &mut Vec<String>,
        paths: &mut HashMap<Vec<String>, (u64, SpanNode)>,
    ) {
        current_path.push(node.span.name.clone());
        let entry = paths
            .entry(current_path.clone())
            .or_insert((0, node.clone()));
        entry.0 += node.span.duration_ns();

        for child in &node.children {
            Self::collect_paths(child, current_path, paths);
        }
        current_path.pop();
    }

    fn merge_node(node: &SpanNode, merged: &mut HashMap<String, MergedNode>) {
        let entry = merged.entry(node.span.name.clone()).or_insert_with(|| MergedNode {
            total_duration: 0,
            count: 0,
            service_name: node.span.service_name.clone(),
            span_kind: node.span.kind,
            status: node.span.status,
            children: HashMap::new(),
        });
        entry.total_duration += node.span.duration_ns();
        entry.count += 1;
        if node.span.status.is_error() {
            entry.status = SpanStatus::Error;
        }

        for child in &node.children {
            Self::merge_node(child, &mut entry.children);
        }
    }

    fn merged_to_frame(
        name: &str,
        node: &MergedNode,
        x_start: f64,
        width: f64,
        depth: usize,
        total_duration: u64,
    ) -> FlameFrame {
        let mut child_entries: Vec<_> = node.children.iter().collect();
        child_entries.sort_by(|a, b| a.0.cmp(b.0));

        let child_total: u64 = child_entries.iter().map(|(_, n)| n.total_duration).sum();
        let child_scale = if child_total > 0 && width > 0.0 {
            width / (child_total as f64 / total_duration as f64)
        } else {
            1.0
        };

        let mut x_cursor = x_start;
        let children: Vec<FlameFrame> = child_entries
            .into_iter()
            .map(|(cname, cnode)| {
                let child_width = (cnode.total_duration as f64 / total_duration as f64) * child_scale;
                let child_width = child_width.min(width - (x_cursor - x_start));
                let frame =
                    Self::merged_to_frame(cname, cnode, x_cursor, child_width, depth + 1, total_duration);
                x_cursor += child_width;
                frame
            })
            .collect();

        FlameFrame {
            name: name.to_string(),
            depth,
            x_start,
            width,
            metadata: FrameMetadata {
                service_name: node.service_name.clone(),
                span_kind: node.span_kind,
                status: node.status,
                span_id: None,
                duration_ns: node.total_duration,
                attributes: HashMap::new(),
                merge_count: node.count,
            },
            children,
        }
    }

    fn compute_max_depth(frames: &[FlameFrame]) -> usize {
        frames
            .iter()
            .map(|f| {
                if f.children.is_empty() {
                    f.depth + 1
                } else {
                    Self::compute_max_depth(&f.children)
                }
            })
            .max()
            .unwrap_or(0)
    }

    fn count_frames(frames: &[FlameFrame]) -> usize {
        frames
            .iter()
            .map(|f| 1 + Self::count_frames(&f.children))
            .sum()
    }

    /// Flatten all frames into a depth-first list (useful for rendering).
    pub fn flatten(&self) -> Vec<&FlameFrame> {
        let mut result = vec![];
        fn walk<'a>(frames: &'a [FlameFrame], out: &mut Vec<&'a FlameFrame>) {
            for frame in frames {
                out.push(frame);
                walk(&frame.children, out);
            }
        }
        walk(&self.root_frames, &mut result);
        result
    }
}

#[derive(Debug, Clone)]
struct MergedNode {
    total_duration: u64,
    count: u32,
    service_name: String,
    span_kind: SpanKind,
    status: SpanStatus,
    children: HashMap<String, MergedNode>,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_span(id: &str, parent: Option<&str>, name: &str, service: &str, start: u64, end: u64) -> Span {
        Span {
            span_id: id.to_string(),
            parent_span_id: parent.map(|s| s.to_string()),
            trace_id: "trace-1".to_string(),
            name: name.to_string(),
            service_name: service.to_string(),
            kind: SpanKind::Server,
            start_time_ns: start,
            end_time_ns: end,
            status: SpanStatus::Ok,
            attributes: HashMap::new(),
            events: vec![],
        }
    }

    fn make_trace(spans: Vec<Span>) -> Trace {
        Trace {
            trace_id: "trace-1".into(),
            spans,
        }
    }

    #[test]
    fn test_empty_trace() {
        let trace = make_trace(vec![]);
        let (fg, _) = FlameGraph::from_trace(&trace, TransformMode::FlameChart);
        assert!(fg.root_frames.is_empty());
        assert_eq!(fg.max_depth, 0);
        assert_eq!(fg.frame_count, 0);
    }

    #[test]
    fn test_single_span_flamechart() {
        let trace = make_trace(vec![make_span("a", None, "GET /", "api", 0, 1000)]);
        let (fg, warnings) = FlameGraph::from_trace(&trace, TransformMode::FlameChart);
        assert!(warnings.is_empty());
        assert_eq!(fg.root_frames.len(), 1);
        assert_eq!(fg.root_frames[0].name, "GET /");
        assert_eq!(fg.root_frames[0].depth, 0);
        assert!((fg.root_frames[0].x_start - 0.0).abs() < 1e-10);
        assert!((fg.root_frames[0].width - 1.0).abs() < 1e-10);
        assert_eq!(fg.max_depth, 1);
        assert_eq!(fg.frame_count, 1);
    }

    #[test]
    fn test_parent_child_flamechart() {
        let trace = make_trace(vec![
            make_span("a", None, "GET /", "api", 0, 1000),
            make_span("b", Some("a"), "db query", "db", 200, 800),
        ]);
        let (fg, _) = FlameGraph::from_trace(&trace, TransformMode::FlameChart);
        assert_eq!(fg.root_frames.len(), 1);
        assert_eq!(fg.root_frames[0].children.len(), 1);

        let child = &fg.root_frames[0].children[0];
        assert_eq!(child.name, "db query");
        assert_eq!(child.depth, 1);
        assert!((child.x_start - 0.2).abs() < 1e-10);
        assert!((child.width - 0.6).abs() < 1e-10);
        assert_eq!(fg.max_depth, 2);
    }

    #[test]
    fn test_parallel_children_flamechart() {
        let trace = make_trace(vec![
            make_span("a", None, "handler", "api", 0, 1000),
            make_span("b", Some("a"), "db-1", "db", 100, 400),
            make_span("c", Some("a"), "db-2", "db", 500, 900),
        ]);
        let (fg, _) = FlameGraph::from_trace(&trace, TransformMode::FlameChart);
        let children = &fg.root_frames[0].children;
        assert_eq!(children.len(), 2);

        // First child
        assert_eq!(children[0].name, "db-1");
        assert!((children[0].x_start - 0.1).abs() < 1e-10);
        assert!((children[0].width - 0.3).abs() < 1e-10);

        // Second child
        assert_eq!(children[1].name, "db-2");
        assert!((children[1].x_start - 0.5).abs() < 1e-10);
        assert!((children[1].width - 0.4).abs() < 1e-10);
    }

    #[test]
    fn test_flamegraph_mode_merges_identical() {
        let trace = make_trace(vec![
            make_span("a", None, "handler", "api", 0, 1000),
            make_span("b", Some("a"), "db query", "db", 100, 400),
            make_span("c", Some("a"), "db query", "db", 500, 900),
        ]);
        let (fg, _) = FlameGraph::from_trace(&trace, TransformMode::FlameGraph);

        // In flamegraph mode, the two "db query" spans should be merged
        let handler = &fg.root_frames[0];
        assert_eq!(handler.name, "handler");
        assert_eq!(handler.children.len(), 1); // merged into one
        assert_eq!(handler.children[0].name, "db query");
        assert_eq!(handler.children[0].metadata.merge_count, 2);
    }

    #[test]
    fn test_flamegraph_preserves_duration() {
        let trace = make_trace(vec![
            make_span("a", None, "handler", "api", 0, 1000),
            make_span("b", Some("a"), "db", "db", 100, 400),
            make_span("c", Some("a"), "db", "db", 500, 900),
        ]);
        let (fg, _) = FlameGraph::from_trace(&trace, TransformMode::FlameGraph);

        let db = &fg.root_frames[0].children[0];
        assert_eq!(db.metadata.duration_ns, 700); // 300 + 400
    }

    #[test]
    fn test_flamechart_metadata() {
        let mut span = make_span("a", None, "GET /users", "api", 0, 5_000_000);
        span.status = SpanStatus::Error;
        span.kind = SpanKind::Server;
        span.attributes
            .insert("http.method".into(), AttributeValue::String("GET".into()));

        let trace = make_trace(vec![span]);
        let (fg, _) = FlameGraph::from_trace(&trace, TransformMode::FlameChart);

        let frame = &fg.root_frames[0];
        assert_eq!(frame.metadata.service_name, "api");
        assert_eq!(frame.metadata.span_kind, SpanKind::Server);
        assert_eq!(frame.metadata.status, SpanStatus::Error);
        assert_eq!(frame.metadata.duration_ns, 5_000_000);
        assert_eq!(frame.metadata.merge_count, 1);
        assert!(frame.metadata.attributes.contains_key("http.method"));
    }

    #[test]
    fn test_flatten() {
        let trace = make_trace(vec![
            make_span("a", None, "root", "api", 0, 1000),
            make_span("b", Some("a"), "child1", "api", 100, 400),
            make_span("c", Some("a"), "child2", "api", 500, 900),
            make_span("d", Some("b"), "grandchild", "db", 150, 350),
        ]);
        let (fg, _) = FlameGraph::from_trace(&trace, TransformMode::FlameChart);
        let flat = fg.flatten();
        assert_eq!(flat.len(), 4);
        assert_eq!(flat[0].name, "root");
        assert_eq!(flat[1].name, "child1");
        assert_eq!(flat[2].name, "grandchild");
        assert_eq!(flat[3].name, "child2");
    }

    #[test]
    fn test_title_generation() {
        let mut s1 = make_span("a", None, "root", "api-gateway", 0, 1_000_000);
        s1.service_name = "api-gateway".into();
        let mut s2 = make_span("b", Some("a"), "query", "database", 100, 500_000);
        s2.service_name = "database".into();

        let trace = Trace {
            trace_id: "abc123def456".into(),
            spans: vec![s1, s2],
        };
        let (fg, _) = FlameGraph::from_trace(&trace, TransformMode::FlameChart);
        assert!(fg.title.contains("abc123def456"));
        assert!(fg.title.contains("api-gateway"));
        assert!(fg.title.contains("database"));
    }

    #[test]
    fn test_deep_nesting() {
        let spans: Vec<Span> = (0..10)
            .map(|i| {
                let parent = if i == 0 {
                    None
                } else {
                    Some(format!("s{}", i - 1))
                };
                make_span(
                    &format!("s{i}"),
                    parent.as_deref(),
                    &format!("level-{i}"),
                    "svc",
                    i * 10,
                    (i + 1) * 100,
                )
            })
            .collect();

        let trace = make_trace(spans);
        let (fg, _) = FlameGraph::from_trace(&trace, TransformMode::FlameChart);
        assert_eq!(fg.max_depth, 10);
        assert_eq!(fg.frame_count, 10);
    }

    #[test]
    fn test_flamegraph_error_propagation() {
        let mut s1 = make_span("a", None, "handler", "api", 0, 1000);
        s1.status = SpanStatus::Ok;
        let mut s2 = make_span("b", Some("a"), "db", "db", 100, 400);
        s2.status = SpanStatus::Error;
        let mut s3 = make_span("c", Some("a"), "db", "db", 500, 900);
        s3.status = SpanStatus::Ok;

        let trace = make_trace(vec![s1, s2, s3]);
        let (fg, _) = FlameGraph::from_trace(&trace, TransformMode::FlameGraph);

        // Merged "db" frame should have Error status since one was error
        let db = &fg.root_frames[0].children[0];
        assert_eq!(db.metadata.status, SpanStatus::Error);
    }

    #[test]
    fn test_frame_x_positions_sum_to_one_flamechart() {
        let trace = make_trace(vec![
            make_span("a", None, "root", "api", 0, 1000),
        ]);
        let (fg, _) = FlameGraph::from_trace(&trace, TransformMode::FlameChart);
        let total_width: f64 = fg.root_frames.iter().map(|f| f.width).sum();
        assert!((total_width - 1.0).abs() < 1e-10);
    }
}

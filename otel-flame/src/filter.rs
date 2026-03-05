use crate::model::*;

/// Criteria for filtering spans within a trace.
#[derive(Debug, Clone, Default)]
pub struct SpanFilter {
    /// Only include spans from these services.
    pub service_names: Option<Vec<String>>,
    /// Only include spans of these kinds.
    pub span_kinds: Option<Vec<SpanKind>>,
    /// Only include spans with this status.
    pub status: Option<SpanStatus>,
    /// Only include spans with duration >= this value (nanoseconds).
    pub min_duration_ns: Option<u64>,
    /// Only include spans with duration <= this value (nanoseconds).
    pub max_duration_ns: Option<u64>,
    /// Only include spans whose name matches this substring (case-insensitive).
    pub name_contains: Option<String>,
    /// Only include spans that have this attribute key.
    pub has_attribute: Option<String>,
}

impl SpanFilter {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn with_service(mut self, name: impl Into<String>) -> Self {
        self.service_names
            .get_or_insert_with(Vec::new)
            .push(name.into());
        self
    }

    pub fn with_min_duration_ms(mut self, ms: f64) -> Self {
        self.min_duration_ns = Some((ms * 1_000_000.0) as u64);
        self
    }

    pub fn with_max_duration_ms(mut self, ms: f64) -> Self {
        self.max_duration_ns = Some((ms * 1_000_000.0) as u64);
        self
    }

    pub fn with_status(mut self, status: SpanStatus) -> Self {
        self.status = Some(status);
        self
    }

    pub fn with_name_contains(mut self, pattern: impl Into<String>) -> Self {
        self.name_contains = Some(pattern.into());
        self
    }

    pub fn with_span_kind(mut self, kind: SpanKind) -> Self {
        self.span_kinds.get_or_insert_with(Vec::new).push(kind);
        self
    }

    pub fn with_attribute(mut self, key: impl Into<String>) -> Self {
        self.has_attribute = Some(key.into());
        self
    }

    /// Returns true if the span matches all filter criteria.
    pub fn matches(&self, span: &Span) -> bool {
        if let Some(services) = &self.service_names {
            if !services.iter().any(|s| s == &span.service_name) {
                return false;
            }
        }
        if let Some(kinds) = &self.span_kinds {
            if !kinds.contains(&span.kind) {
                return false;
            }
        }
        if let Some(status) = &self.status {
            if &span.status != status {
                return false;
            }
        }
        if let Some(min) = self.min_duration_ns {
            if span.duration_ns() < min {
                return false;
            }
        }
        if let Some(max) = self.max_duration_ns {
            if span.duration_ns() > max {
                return false;
            }
        }
        if let Some(pattern) = &self.name_contains {
            if !span.name.to_lowercase().contains(&pattern.to_lowercase()) {
                return false;
            }
        }
        if let Some(key) = &self.has_attribute {
            if !span.attributes.contains_key(key) {
                return false;
            }
        }
        true
    }

    /// Apply filter to a trace, returning a new trace with only matching spans.
    /// Parent references to filtered-out spans are cleared (orphans become roots).
    pub fn apply(&self, trace: &Trace) -> Trace {
        let matching_ids: std::collections::HashSet<&str> = trace
            .spans
            .iter()
            .filter(|s| self.matches(s))
            .map(|s| s.span_id.as_str())
            .collect();

        let spans = trace
            .spans
            .iter()
            .filter(|s| self.matches(s))
            .map(|s| {
                let mut span = s.clone();
                // Clear parent if parent was filtered out
                if let Some(ref parent_id) = span.parent_span_id {
                    if !matching_ids.contains(parent_id.as_str()) {
                        span.parent_span_id = None;
                    }
                }
                span
            })
            .collect();

        Trace {
            trace_id: trace.trace_id.clone(),
            spans,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    fn make_span(
        id: &str,
        name: &str,
        service: &str,
        kind: SpanKind,
        status: SpanStatus,
        start: u64,
        end: u64,
    ) -> Span {
        Span {
            span_id: id.to_string(),
            parent_span_id: None,
            trace_id: "t1".to_string(),
            name: name.to_string(),
            service_name: service.to_string(),
            kind,
            start_time_ns: start,
            end_time_ns: end,
            status,
            attributes: HashMap::new(),
            events: vec![],
        }
    }

    #[test]
    fn test_empty_filter_matches_all() {
        let filter = SpanFilter::new();
        let span = make_span("1", "test", "svc", SpanKind::Server, SpanStatus::Ok, 0, 100);
        assert!(filter.matches(&span));
    }

    #[test]
    fn test_filter_by_service() {
        let filter = SpanFilter::new().with_service("api");
        let s1 = make_span("1", "op", "api", SpanKind::Server, SpanStatus::Ok, 0, 100);
        let s2 = make_span("2", "op", "db", SpanKind::Client, SpanStatus::Ok, 0, 100);
        assert!(filter.matches(&s1));
        assert!(!filter.matches(&s2));
    }

    #[test]
    fn test_filter_by_multiple_services() {
        let filter = SpanFilter::new().with_service("api").with_service("cache");
        let s1 = make_span("1", "op", "api", SpanKind::Server, SpanStatus::Ok, 0, 100);
        let s2 = make_span("2", "op", "cache", SpanKind::Client, SpanStatus::Ok, 0, 100);
        let s3 = make_span("3", "op", "db", SpanKind::Client, SpanStatus::Ok, 0, 100);
        assert!(filter.matches(&s1));
        assert!(filter.matches(&s2));
        assert!(!filter.matches(&s3));
    }

    #[test]
    fn test_filter_by_min_duration() {
        let filter = SpanFilter::new().with_min_duration_ms(10.0);
        let fast = make_span("1", "op", "svc", SpanKind::Internal, SpanStatus::Ok, 0, 5_000_000); // 5ms
        let slow = make_span(
            "2",
            "op",
            "svc",
            SpanKind::Internal,
            SpanStatus::Ok,
            0,
            20_000_000,
        ); // 20ms
        assert!(!filter.matches(&fast));
        assert!(filter.matches(&slow));
    }

    #[test]
    fn test_filter_by_max_duration() {
        let filter = SpanFilter::new().with_max_duration_ms(10.0);
        let fast = make_span("1", "op", "svc", SpanKind::Internal, SpanStatus::Ok, 0, 5_000_000);
        let slow = make_span(
            "2",
            "op",
            "svc",
            SpanKind::Internal,
            SpanStatus::Ok,
            0,
            20_000_000,
        );
        assert!(filter.matches(&fast));
        assert!(!filter.matches(&slow));
    }

    #[test]
    fn test_filter_by_status() {
        let filter = SpanFilter::new().with_status(SpanStatus::Error);
        let ok = make_span("1", "op", "svc", SpanKind::Internal, SpanStatus::Ok, 0, 100);
        let err = make_span("2", "op", "svc", SpanKind::Internal, SpanStatus::Error, 0, 100);
        assert!(!filter.matches(&ok));
        assert!(filter.matches(&err));
    }

    #[test]
    fn test_filter_by_name() {
        let filter = SpanFilter::new().with_name_contains("query");
        let s1 = make_span("1", "GET /api", "svc", SpanKind::Server, SpanStatus::Ok, 0, 100);
        let s2 = make_span(
            "2",
            "DB Query Users",
            "svc",
            SpanKind::Client,
            SpanStatus::Ok,
            0,
            100,
        );
        assert!(!filter.matches(&s1));
        assert!(filter.matches(&s2)); // case-insensitive
    }

    #[test]
    fn test_filter_by_span_kind() {
        let filter = SpanFilter::new().with_span_kind(SpanKind::Server);
        let server = make_span("1", "op", "svc", SpanKind::Server, SpanStatus::Ok, 0, 100);
        let client = make_span("2", "op", "svc", SpanKind::Client, SpanStatus::Ok, 0, 100);
        assert!(filter.matches(&server));
        assert!(!filter.matches(&client));
    }

    #[test]
    fn test_filter_by_attribute() {
        let filter = SpanFilter::new().with_attribute("http.method");
        let mut with_attr = make_span("1", "op", "svc", SpanKind::Server, SpanStatus::Ok, 0, 100);
        with_attr
            .attributes
            .insert("http.method".into(), AttributeValue::String("GET".into()));
        let without = make_span("2", "op", "svc", SpanKind::Server, SpanStatus::Ok, 0, 100);
        assert!(filter.matches(&with_attr));
        assert!(!filter.matches(&without));
    }

    #[test]
    fn test_combined_filters() {
        let filter = SpanFilter::new()
            .with_service("api")
            .with_status(SpanStatus::Error)
            .with_min_duration_ms(5.0);

        // Matches all criteria
        let s1 = make_span(
            "1",
            "op",
            "api",
            SpanKind::Server,
            SpanStatus::Error,
            0,
            10_000_000,
        );
        assert!(filter.matches(&s1));

        // Wrong service
        let s2 = make_span(
            "2",
            "op",
            "db",
            SpanKind::Server,
            SpanStatus::Error,
            0,
            10_000_000,
        );
        assert!(!filter.matches(&s2));

        // Not error
        let s3 = make_span(
            "3",
            "op",
            "api",
            SpanKind::Server,
            SpanStatus::Ok,
            0,
            10_000_000,
        );
        assert!(!filter.matches(&s3));

        // Too fast
        let s4 = make_span(
            "4",
            "op",
            "api",
            SpanKind::Server,
            SpanStatus::Error,
            0,
            1_000_000,
        );
        assert!(!filter.matches(&s4));
    }

    #[test]
    fn test_apply_filter_to_trace() {
        let trace = Trace {
            trace_id: "t1".into(),
            spans: vec![
                {
                    let mut s = make_span("root", "GET /", "api", SpanKind::Server, SpanStatus::Ok, 0, 1000);
                    s.parent_span_id = None;
                    s
                },
                {
                    let mut s =
                        make_span("child", "db query", "db", SpanKind::Client, SpanStatus::Ok, 100, 500);
                    s.parent_span_id = Some("root".into());
                    s
                },
            ],
        };

        let filter = SpanFilter::new().with_service("db");
        let filtered = filter.apply(&trace);
        assert_eq!(filtered.spans.len(), 1);
        assert_eq!(filtered.spans[0].span_id, "child");
        // Parent was filtered out, so parent_span_id is cleared
        assert!(filtered.spans[0].parent_span_id.is_none());
    }

    #[test]
    fn test_apply_preserves_valid_parents() {
        let trace = Trace {
            trace_id: "t1".into(),
            spans: vec![
                make_span("a", "op1", "api", SpanKind::Server, SpanStatus::Ok, 0, 1000),
                {
                    let mut s =
                        make_span("b", "op2", "api", SpanKind::Server, SpanStatus::Ok, 100, 500);
                    s.parent_span_id = Some("a".into());
                    s
                },
            ],
        };

        let filter = SpanFilter::new().with_service("api");
        let filtered = filter.apply(&trace);
        assert_eq!(filtered.spans.len(), 2);
        assert_eq!(
            filtered.spans[1].parent_span_id,
            Some("a".to_string())
        );
    }
}

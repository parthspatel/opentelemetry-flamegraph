use serde::{Deserialize, Serialize};
use std::collections::HashMap;

/// A 16-byte trace identifier, represented as a 32-character hex string.
pub type TraceId = String;

/// An 8-byte span identifier, represented as a 16-character hex string.
pub type SpanId = String;

/// The kind of span, following the OTel specification.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[repr(u32)]
pub enum SpanKind {
    #[default]
    Unspecified = 0,
    Internal = 1,
    Server = 2,
    Client = 3,
    Producer = 4,
    Consumer = 5,
}

impl SpanKind {
    pub fn from_u32(v: u32) -> Self {
        match v {
            1 => Self::Internal,
            2 => Self::Server,
            3 => Self::Client,
            4 => Self::Producer,
            5 => Self::Consumer,
            _ => Self::Unspecified,
        }
    }

    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Unspecified => "UNSPECIFIED",
            Self::Internal => "INTERNAL",
            Self::Server => "SERVER",
            Self::Client => "CLIENT",
            Self::Producer => "PRODUCER",
            Self::Consumer => "CONSUMER",
        }
    }
}

/// Span status code.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[repr(u32)]
pub enum SpanStatus {
    #[default]
    Unset = 0,
    Ok = 1,
    Error = 2,
}

impl SpanStatus {
    pub fn from_u32(v: u32) -> Self {
        match v {
            1 => Self::Ok,
            2 => Self::Error,
            _ => Self::Unset,
        }
    }

    pub fn is_error(&self) -> bool {
        matches!(self, Self::Error)
    }
}

/// A value in a span attribute.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum AttributeValue {
    String(String),
    Int(i64),
    Float(f64),
    Bool(bool),
}

impl std::fmt::Display for AttributeValue {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::String(s) => write!(f, "{s}"),
            Self::Int(i) => write!(f, "{i}"),
            Self::Float(v) => write!(f, "{v}"),
            Self::Bool(b) => write!(f, "{b}"),
        }
    }
}

/// A timestamped event within a span.
#[derive(Debug, Clone, PartialEq)]
pub struct SpanEvent {
    pub name: String,
    pub timestamp_ns: u64,
    pub attributes: HashMap<String, AttributeValue>,
}

/// Resource information associated with a service.
#[derive(Debug, Clone, PartialEq)]
pub struct Resource {
    pub service_name: String,
    pub attributes: HashMap<String, AttributeValue>,
}

/// A single span in a trace.
#[derive(Debug, Clone, PartialEq)]
pub struct Span {
    pub span_id: SpanId,
    pub parent_span_id: Option<SpanId>,
    pub trace_id: TraceId,
    pub name: String,
    pub service_name: String,
    pub kind: SpanKind,
    pub start_time_ns: u64,
    pub end_time_ns: u64,
    pub status: SpanStatus,
    pub attributes: HashMap<String, AttributeValue>,
    pub events: Vec<SpanEvent>,
}

impl Span {
    /// Duration in nanoseconds.
    pub fn duration_ns(&self) -> u64 {
        self.end_time_ns.saturating_sub(self.start_time_ns)
    }

    /// Duration in milliseconds (f64).
    pub fn duration_ms(&self) -> f64 {
        self.duration_ns() as f64 / 1_000_000.0
    }

    /// Whether this is a root span (no parent).
    pub fn is_root(&self) -> bool {
        self.parent_span_id.is_none()
    }
}

/// A complete trace consisting of spans from one or more services.
#[derive(Debug, Clone)]
pub struct Trace {
    pub trace_id: TraceId,
    pub spans: Vec<Span>,
}

impl Trace {
    /// Total duration of the trace (from earliest start to latest end).
    pub fn duration_ns(&self) -> u64 {
        let start = self.spans.iter().map(|s| s.start_time_ns).min().unwrap_or(0);
        let end = self.spans.iter().map(|s| s.end_time_ns).max().unwrap_or(0);
        end.saturating_sub(start)
    }

    /// Earliest start time across all spans.
    pub fn start_time_ns(&self) -> u64 {
        self.spans.iter().map(|s| s.start_time_ns).min().unwrap_or(0)
    }

    /// Latest end time across all spans.
    pub fn end_time_ns(&self) -> u64 {
        self.spans.iter().map(|s| s.end_time_ns).max().unwrap_or(0)
    }

    /// All unique service names in this trace.
    pub fn service_names(&self) -> Vec<String> {
        let mut names: Vec<String> = self
            .spans
            .iter()
            .map(|s| s.service_name.clone())
            .collect::<std::collections::HashSet<_>>()
            .into_iter()
            .collect();
        names.sort();
        names
    }

    /// Find root spans (spans with no parent).
    pub fn root_spans(&self) -> Vec<&Span> {
        self.spans.iter().filter(|s| s.is_root()).collect()
    }
}

/// Warnings produced during parsing or transformation.
#[derive(Debug, Clone, PartialEq)]
pub struct Warning {
    pub kind: WarningKind,
    pub message: String,
    pub span_id: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum WarningKind {
    OrphanSpan,
    ClockSkew,
    MissingTimestamp,
    DuplicateSpanId,
}

#[derive(Debug, Clone, Default)]
pub struct ParseWarnings {
    pub warnings: Vec<Warning>,
}

impl ParseWarnings {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn push(&mut self, kind: WarningKind, message: String, span_id: Option<String>) {
        self.warnings.push(Warning {
            kind,
            message,
            span_id,
        });
    }

    pub fn is_empty(&self) -> bool {
        self.warnings.is_empty()
    }

    pub fn has_errors_of_kind(&self, kind: WarningKind) -> bool {
        self.warnings.iter().any(|w| w.kind == kind)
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
    fn test_span_kind_from_u32() {
        assert_eq!(SpanKind::from_u32(0), SpanKind::Unspecified);
        assert_eq!(SpanKind::from_u32(1), SpanKind::Internal);
        assert_eq!(SpanKind::from_u32(2), SpanKind::Server);
        assert_eq!(SpanKind::from_u32(3), SpanKind::Client);
        assert_eq!(SpanKind::from_u32(4), SpanKind::Producer);
        assert_eq!(SpanKind::from_u32(5), SpanKind::Consumer);
        assert_eq!(SpanKind::from_u32(99), SpanKind::Unspecified);
    }

    #[test]
    fn test_span_kind_as_str() {
        assert_eq!(SpanKind::Server.as_str(), "SERVER");
        assert_eq!(SpanKind::Client.as_str(), "CLIENT");
    }

    #[test]
    fn test_span_status_from_u32() {
        assert_eq!(SpanStatus::from_u32(0), SpanStatus::Unset);
        assert_eq!(SpanStatus::from_u32(1), SpanStatus::Ok);
        assert_eq!(SpanStatus::from_u32(2), SpanStatus::Error);
        assert_eq!(SpanStatus::from_u32(99), SpanStatus::Unset);
    }

    #[test]
    fn test_span_status_is_error() {
        assert!(!SpanStatus::Unset.is_error());
        assert!(!SpanStatus::Ok.is_error());
        assert!(SpanStatus::Error.is_error());
    }

    #[test]
    fn test_attribute_value_display() {
        assert_eq!(AttributeValue::String("hello".into()).to_string(), "hello");
        assert_eq!(AttributeValue::Int(42).to_string(), "42");
        assert_eq!(AttributeValue::Float(3.14).to_string(), "3.14");
        assert_eq!(AttributeValue::Bool(true).to_string(), "true");
    }

    #[test]
    fn test_span_duration() {
        let span = make_span("1", None, 1000, 5000);
        assert_eq!(span.duration_ns(), 4000);
        assert_eq!(span.duration_ms(), 0.004);
    }

    #[test]
    fn test_span_duration_saturating() {
        let span = make_span("1", None, 5000, 1000);
        assert_eq!(span.duration_ns(), 0);
    }

    #[test]
    fn test_span_is_root() {
        let root = make_span("1", None, 0, 100);
        let child = make_span("2", Some("1"), 10, 50);
        assert!(root.is_root());
        assert!(!child.is_root());
    }

    #[test]
    fn test_trace_duration() {
        let trace = Trace {
            trace_id: "t1".to_string(),
            spans: vec![
                make_span("1", None, 100, 500),
                make_span("2", Some("1"), 200, 600),
            ],
        };
        assert_eq!(trace.duration_ns(), 500); // 600 - 100
        assert_eq!(trace.start_time_ns(), 100);
        assert_eq!(trace.end_time_ns(), 600);
    }

    #[test]
    fn test_trace_empty() {
        let trace = Trace {
            trace_id: "t1".to_string(),
            spans: vec![],
        };
        assert_eq!(trace.duration_ns(), 0);
        assert!(trace.root_spans().is_empty());
        assert!(trace.service_names().is_empty());
    }

    #[test]
    fn test_trace_service_names() {
        let mut s1 = make_span("1", None, 0, 100);
        s1.service_name = "api".to_string();
        let mut s2 = make_span("2", Some("1"), 10, 50);
        s2.service_name = "db".to_string();
        let mut s3 = make_span("3", Some("1"), 20, 60);
        s3.service_name = "api".to_string();

        let trace = Trace {
            trace_id: "t1".to_string(),
            spans: vec![s1, s2, s3],
        };
        assert_eq!(trace.service_names(), vec!["api", "db"]);
    }

    #[test]
    fn test_trace_root_spans() {
        let trace = Trace {
            trace_id: "t1".to_string(),
            spans: vec![
                make_span("1", None, 0, 100),
                make_span("2", Some("1"), 10, 50),
                make_span("3", None, 50, 150),
            ],
        };
        let roots = trace.root_spans();
        assert_eq!(roots.len(), 2);
        assert_eq!(roots[0].span_id, "1");
        assert_eq!(roots[1].span_id, "3");
    }

    #[test]
    fn test_parse_warnings() {
        let mut w = ParseWarnings::new();
        assert!(w.is_empty());

        w.push(
            WarningKind::OrphanSpan,
            "orphan found".into(),
            Some("span-1".into()),
        );
        assert!(!w.is_empty());
        assert!(w.has_errors_of_kind(WarningKind::OrphanSpan));
        assert!(!w.has_errors_of_kind(WarningKind::ClockSkew));
    }
}

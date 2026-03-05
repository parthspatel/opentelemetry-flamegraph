use crate::model::*;
use serde::Deserialize;
use std::collections::HashMap;

/// Error type for OTLP JSON parsing.
#[derive(Debug, thiserror::Error)]
pub enum OtlpJsonError {
    #[error("JSON parse error: {0}")]
    JsonError(#[from] serde_json::Error),
    #[error("No resource spans found")]
    NoResourceSpans,
    #[error("No spans found in trace data")]
    NoSpans,
}

// --- Wire format types (serde) ---

/// OTLP JSON supports both string and number encodings for u64 values.
/// Nanosecond timestamps and enum values may appear as either.
#[derive(Debug, Clone, Deserialize)]
#[serde(untagged)]
pub enum StringOrNumber {
    String(String),
    Number(u64),
}

impl StringOrNumber {
    pub fn as_u64(&self) -> u64 {
        match self {
            Self::String(s) => s.parse().unwrap_or(0),
            Self::Number(n) => *n,
        }
    }
}

#[derive(Debug, Deserialize)]
pub struct OtlpTracesData {
    #[serde(alias = "resourceSpans")]
    pub resource_spans: Vec<OtlpResourceSpans>,
}

#[derive(Debug, Deserialize)]
pub struct OtlpResourceSpans {
    pub resource: Option<OtlpResource>,
    #[serde(alias = "scopeSpans")]
    pub scope_spans: Vec<OtlpScopeSpans>,
}

#[derive(Debug, Deserialize)]
pub struct OtlpResource {
    pub attributes: Option<Vec<OtlpKeyValue>>,
}

#[derive(Debug, Deserialize)]
pub struct OtlpScopeSpans {
    pub scope: Option<OtlpScope>,
    pub spans: Vec<OtlpSpan>,
}

#[derive(Debug, Deserialize)]
pub struct OtlpScope {
    pub name: Option<String>,
    pub version: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct OtlpSpan {
    #[serde(alias = "traceId")]
    pub trace_id: String,
    #[serde(alias = "spanId")]
    pub span_id: String,
    #[serde(alias = "parentSpanId", default)]
    pub parent_span_id: Option<String>,
    pub name: String,
    pub kind: Option<StringOrNumber>,
    #[serde(alias = "startTimeUnixNano")]
    pub start_time_unix_nano: StringOrNumber,
    #[serde(alias = "endTimeUnixNano")]
    pub end_time_unix_nano: StringOrNumber,
    pub status: Option<OtlpStatus>,
    pub attributes: Option<Vec<OtlpKeyValue>>,
    pub events: Option<Vec<OtlpEvent>>,
}

#[derive(Debug, Deserialize)]
pub struct OtlpStatus {
    pub code: Option<StringOrNumber>,
    pub message: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct OtlpEvent {
    pub name: String,
    #[serde(alias = "timeUnixNano")]
    pub time_unix_nano: Option<StringOrNumber>,
    pub attributes: Option<Vec<OtlpKeyValue>>,
}

#[derive(Debug, Deserialize)]
pub struct OtlpKeyValue {
    pub key: String,
    pub value: OtlpAnyValue,
}

#[derive(Debug, Deserialize)]
pub struct OtlpAnyValue {
    #[serde(alias = "stringValue")]
    pub string_value: Option<String>,
    #[serde(alias = "intValue")]
    pub int_value: Option<StringOrNumber>,
    #[serde(alias = "doubleValue")]
    pub double_value: Option<f64>,
    #[serde(alias = "boolValue")]
    pub bool_value: Option<bool>,
}

// --- Conversion functions ---

fn convert_attributes(attrs: &Option<Vec<OtlpKeyValue>>) -> HashMap<String, AttributeValue> {
    let mut map = HashMap::new();
    if let Some(attrs) = attrs {
        for kv in attrs {
            if let Some(v) = convert_any_value(&kv.value) {
                map.insert(kv.key.clone(), v);
            }
        }
    }
    map
}

fn convert_any_value(v: &OtlpAnyValue) -> Option<AttributeValue> {
    if let Some(s) = &v.string_value {
        Some(AttributeValue::String(s.clone()))
    } else if let Some(i) = &v.int_value {
        Some(AttributeValue::Int(i.as_u64() as i64))
    } else if let Some(d) = v.double_value {
        Some(AttributeValue::Float(d))
    } else if let Some(b) = v.bool_value {
        Some(AttributeValue::Bool(b))
    } else {
        None
    }
}

fn extract_service_name(resource: &Option<OtlpResource>) -> String {
    if let Some(res) = resource {
        if let Some(attrs) = &res.attributes {
            for kv in attrs {
                if kv.key == "service.name" {
                    if let Some(s) = &kv.value.string_value {
                        return s.clone();
                    }
                }
            }
        }
    }
    "unknown".to_string()
}

/// Parse OTLP JSON trace data into our internal model.
pub fn parse_otlp_json(json_str: &str) -> Result<(Vec<Trace>, ParseWarnings), OtlpJsonError> {
    let data: OtlpTracesData = serde_json::from_str(json_str)?;
    let warnings = ParseWarnings::new();

    if data.resource_spans.is_empty() {
        return Err(OtlpJsonError::NoResourceSpans);
    }

    // Collect all spans grouped by trace_id
    let mut trace_map: HashMap<String, Vec<Span>> = HashMap::new();

    for rs in &data.resource_spans {
        let service_name = extract_service_name(&rs.resource);

        for ss in &rs.scope_spans {
            for otlp_span in &ss.spans {
                let parent_span_id = otlp_span
                    .parent_span_id
                    .as_ref()
                    .filter(|s| !s.is_empty())
                    .cloned();

                let kind = otlp_span
                    .kind
                    .as_ref()
                    .map(|k| SpanKind::from_u32(k.as_u64() as u32))
                    .unwrap_or_default();

                let status = otlp_span
                    .status
                    .as_ref()
                    .and_then(|s| s.code.as_ref())
                    .map(|c| SpanStatus::from_u32(c.as_u64() as u32))
                    .unwrap_or_default();

                let events = otlp_span
                    .events
                    .as_ref()
                    .map(|evts| {
                        evts.iter()
                            .map(|e| SpanEvent {
                                name: e.name.clone(),
                                timestamp_ns: e
                                    .time_unix_nano
                                    .as_ref()
                                    .map(|t| t.as_u64())
                                    .unwrap_or(0),
                                attributes: convert_attributes(&e.attributes),
                            })
                            .collect()
                    })
                    .unwrap_or_default();

                let span = Span {
                    span_id: otlp_span.span_id.clone(),
                    parent_span_id,
                    trace_id: otlp_span.trace_id.clone(),
                    name: otlp_span.name.clone(),
                    service_name: service_name.clone(),
                    kind,
                    start_time_ns: otlp_span.start_time_unix_nano.as_u64(),
                    end_time_ns: otlp_span.end_time_unix_nano.as_u64(),
                    status,
                    attributes: convert_attributes(&otlp_span.attributes),
                    events,
                };

                trace_map
                    .entry(span.trace_id.clone())
                    .or_default()
                    .push(span);
            }
        }
    }

    if trace_map.is_empty() {
        return Err(OtlpJsonError::NoSpans);
    }

    let traces: Vec<Trace> = trace_map
        .into_iter()
        .map(|(trace_id, spans)| Trace { trace_id, spans })
        .collect();

    Ok((traces, warnings))
}

/// Parse a single trace from OTLP JSON. Returns the first trace found.
pub fn parse_single_trace(json_str: &str) -> Result<(Trace, ParseWarnings), OtlpJsonError> {
    let (mut traces, warnings) = parse_otlp_json(json_str)?;
    if traces.is_empty() {
        return Err(OtlpJsonError::NoSpans);
    }
    Ok((traces.remove(0), warnings))
}

#[cfg(test)]
mod tests {
    use super::*;

    const SIMPLE_TRACE_JSON: &str = r#"{
        "resourceSpans": [{
            "resource": {
                "attributes": [{
                    "key": "service.name",
                    "value": { "stringValue": "my-service" }
                }]
            },
            "scopeSpans": [{
                "scope": { "name": "my-library", "version": "1.0.0" },
                "spans": [{
                    "traceId": "5b8efff798038103d269b633813fc60c",
                    "spanId": "eee19b7ec3c1b174",
                    "name": "GET /api/users",
                    "kind": 2,
                    "startTimeUnixNano": "1000000000",
                    "endTimeUnixNano": "2000000000",
                    "status": { "code": 1 },
                    "attributes": [{
                        "key": "http.method",
                        "value": { "stringValue": "GET" }
                    }, {
                        "key": "http.status_code",
                        "value": { "intValue": "200" }
                    }]
                }]
            }]
        }]
    }"#;

    const MULTI_SPAN_TRACE_JSON: &str = r#"{
        "resourceSpans": [{
            "resource": {
                "attributes": [{
                    "key": "service.name",
                    "value": { "stringValue": "api-gateway" }
                }]
            },
            "scopeSpans": [{
                "spans": [{
                    "traceId": "trace123",
                    "spanId": "span-root",
                    "name": "GET /api",
                    "kind": 2,
                    "startTimeUnixNano": "1000000",
                    "endTimeUnixNano": "5000000",
                    "status": { "code": 1 }
                }, {
                    "traceId": "trace123",
                    "spanId": "span-child1",
                    "parentSpanId": "span-root",
                    "name": "auth check",
                    "kind": 1,
                    "startTimeUnixNano": "1100000",
                    "endTimeUnixNano": "1500000"
                }, {
                    "traceId": "trace123",
                    "spanId": "span-child2",
                    "parentSpanId": "span-root",
                    "name": "db query",
                    "kind": 3,
                    "startTimeUnixNano": "2000000",
                    "endTimeUnixNano": "4500000",
                    "status": { "code": 2 }
                }]
            }]
        }]
    }"#;

    const CAMEL_CASE_JSON: &str = r#"{
        "resourceSpans": [{
            "resource": {
                "attributes": [{
                    "key": "service.name",
                    "value": { "stringValue": "test-svc" }
                }]
            },
            "scopeSpans": [{
                "spans": [{
                    "traceId": "abc123",
                    "spanId": "def456",
                    "parentSpanId": "",
                    "name": "root",
                    "kind": 2,
                    "startTimeUnixNano": "100",
                    "endTimeUnixNano": "900"
                }]
            }]
        }]
    }"#;

    const NUMERIC_VALUES_JSON: &str = r#"{
        "resourceSpans": [{
            "resource": {
                "attributes": [{
                    "key": "service.name",
                    "value": { "stringValue": "test-svc" }
                }]
            },
            "scopeSpans": [{
                "spans": [{
                    "traceId": "abc",
                    "spanId": "def",
                    "name": "op",
                    "kind": 1,
                    "startTimeUnixNano": 1000,
                    "endTimeUnixNano": 2000,
                    "status": { "code": 1 }
                }]
            }]
        }]
    }"#;

    const MULTI_SERVICE_JSON: &str = r#"{
        "resourceSpans": [{
            "resource": {
                "attributes": [{
                    "key": "service.name",
                    "value": { "stringValue": "frontend" }
                }]
            },
            "scopeSpans": [{
                "spans": [{
                    "traceId": "t1",
                    "spanId": "s1",
                    "name": "page load",
                    "kind": 2,
                    "startTimeUnixNano": "0",
                    "endTimeUnixNano": "10000"
                }]
            }]
        }, {
            "resource": {
                "attributes": [{
                    "key": "service.name",
                    "value": { "stringValue": "backend" }
                }]
            },
            "scopeSpans": [{
                "spans": [{
                    "traceId": "t1",
                    "spanId": "s2",
                    "parentSpanId": "s1",
                    "name": "api call",
                    "kind": 2,
                    "startTimeUnixNano": "1000",
                    "endTimeUnixNano": "8000"
                }]
            }]
        }]
    }"#;

    const EVENTS_JSON: &str = r#"{
        "resourceSpans": [{
            "resource": {
                "attributes": [{
                    "key": "service.name",
                    "value": { "stringValue": "svc" }
                }]
            },
            "scopeSpans": [{
                "spans": [{
                    "traceId": "t1",
                    "spanId": "s1",
                    "name": "op",
                    "kind": 1,
                    "startTimeUnixNano": "1000",
                    "endTimeUnixNano": "5000",
                    "events": [{
                        "name": "exception",
                        "timeUnixNano": "3000",
                        "attributes": [{
                            "key": "exception.message",
                            "value": { "stringValue": "something failed" }
                        }]
                    }]
                }]
            }]
        }]
    }"#;

    #[test]
    fn test_parse_simple_trace() {
        let (trace, warnings) = parse_single_trace(SIMPLE_TRACE_JSON).unwrap();
        assert!(warnings.is_empty());
        assert_eq!(trace.trace_id, "5b8efff798038103d269b633813fc60c");
        assert_eq!(trace.spans.len(), 1);

        let span = &trace.spans[0];
        assert_eq!(span.name, "GET /api/users");
        assert_eq!(span.service_name, "my-service");
        assert_eq!(span.kind, SpanKind::Server);
        assert_eq!(span.status, SpanStatus::Ok);
        assert_eq!(span.start_time_ns, 1_000_000_000);
        assert_eq!(span.end_time_ns, 2_000_000_000);
        assert_eq!(span.duration_ns(), 1_000_000_000);
        assert!(span.is_root());

        assert_eq!(
            span.attributes.get("http.method"),
            Some(&AttributeValue::String("GET".into()))
        );
        assert_eq!(
            span.attributes.get("http.status_code"),
            Some(&AttributeValue::Int(200))
        );
    }

    #[test]
    fn test_parse_multi_span_trace() {
        let (trace, _) = parse_single_trace(MULTI_SPAN_TRACE_JSON).unwrap();
        assert_eq!(trace.spans.len(), 3);

        let root = trace.spans.iter().find(|s| s.span_id == "span-root").unwrap();
        assert!(root.is_root());
        assert_eq!(root.kind, SpanKind::Server);
        assert_eq!(root.status, SpanStatus::Ok);

        let child1 = trace
            .spans
            .iter()
            .find(|s| s.span_id == "span-child1")
            .unwrap();
        assert_eq!(child1.parent_span_id, Some("span-root".to_string()));
        assert_eq!(child1.kind, SpanKind::Internal);

        let child2 = trace
            .spans
            .iter()
            .find(|s| s.span_id == "span-child2")
            .unwrap();
        assert_eq!(child2.kind, SpanKind::Client);
        assert_eq!(child2.status, SpanStatus::Error);
    }

    #[test]
    fn test_parse_empty_parent_span_id() {
        let (trace, _) = parse_single_trace(CAMEL_CASE_JSON).unwrap();
        assert_eq!(trace.spans.len(), 1);
        assert!(trace.spans[0].is_root()); // Empty string treated as no parent
    }

    #[test]
    fn test_parse_numeric_timestamps() {
        let (trace, _) = parse_single_trace(NUMERIC_VALUES_JSON).unwrap();
        let span = &trace.spans[0];
        assert_eq!(span.start_time_ns, 1000);
        assert_eq!(span.end_time_ns, 2000);
    }

    #[test]
    fn test_parse_multi_service_trace() {
        let (traces, _) = parse_otlp_json(MULTI_SERVICE_JSON).unwrap();
        assert_eq!(traces.len(), 1); // Same trace_id

        let trace = &traces[0];
        assert_eq!(trace.spans.len(), 2);

        let services: Vec<&str> = trace.spans.iter().map(|s| s.service_name.as_str()).collect();
        assert!(services.contains(&"frontend"));
        assert!(services.contains(&"backend"));
    }

    #[test]
    fn test_parse_events() {
        let (trace, _) = parse_single_trace(EVENTS_JSON).unwrap();
        let span = &trace.spans[0];
        assert_eq!(span.events.len(), 1);
        assert_eq!(span.events[0].name, "exception");
        assert_eq!(span.events[0].timestamp_ns, 3000);
        assert_eq!(
            span.events[0].attributes.get("exception.message"),
            Some(&AttributeValue::String("something failed".into()))
        );
    }

    #[test]
    fn test_parse_no_resource_spans() {
        let json = r#"{ "resourceSpans": [] }"#;
        let err = parse_otlp_json(json).unwrap_err();
        assert!(matches!(err, OtlpJsonError::NoResourceSpans));
    }

    #[test]
    fn test_parse_invalid_json() {
        let err = parse_otlp_json("not json").unwrap_err();
        assert!(matches!(err, OtlpJsonError::JsonError(_)));
    }

    #[test]
    fn test_parse_no_spans() {
        let json = r#"{
            "resourceSpans": [{
                "resource": { "attributes": [] },
                "scopeSpans": [{ "spans": [] }]
            }]
        }"#;
        let err = parse_otlp_json(json).unwrap_err();
        assert!(matches!(err, OtlpJsonError::NoSpans));
    }

    #[test]
    fn test_parse_missing_optional_fields() {
        let json = r#"{
            "resourceSpans": [{
                "scopeSpans": [{
                    "spans": [{
                        "traceId": "t1",
                        "spanId": "s1",
                        "name": "op",
                        "startTimeUnixNano": "1000",
                        "endTimeUnixNano": "2000"
                    }]
                }]
            }]
        }"#;
        let (trace, _) = parse_single_trace(json).unwrap();
        let span = &trace.spans[0];
        assert_eq!(span.service_name, "unknown"); // No resource
        assert_eq!(span.kind, SpanKind::Unspecified); // No kind
        assert_eq!(span.status, SpanStatus::Unset); // No status
        assert!(span.attributes.is_empty());
        assert!(span.events.is_empty());
    }

    #[test]
    fn test_parse_attribute_types() {
        let json = r#"{
            "resourceSpans": [{
                "resource": { "attributes": [{ "key": "service.name", "value": { "stringValue": "svc" } }] },
                "scopeSpans": [{
                    "spans": [{
                        "traceId": "t1",
                        "spanId": "s1",
                        "name": "op",
                        "startTimeUnixNano": "1000",
                        "endTimeUnixNano": "2000",
                        "attributes": [
                            { "key": "str_attr", "value": { "stringValue": "hello" } },
                            { "key": "int_attr", "value": { "intValue": "42" } },
                            { "key": "float_attr", "value": { "doubleValue": 3.14 } },
                            { "key": "bool_attr", "value": { "boolValue": true } }
                        ]
                    }]
                }]
            }]
        }"#;
        let (trace, _) = parse_single_trace(json).unwrap();
        let attrs = &trace.spans[0].attributes;
        assert_eq!(attrs.get("str_attr"), Some(&AttributeValue::String("hello".into())));
        assert_eq!(attrs.get("int_attr"), Some(&AttributeValue::Int(42)));
        assert_eq!(attrs.get("float_attr"), Some(&AttributeValue::Float(3.14)));
        assert_eq!(attrs.get("bool_attr"), Some(&AttributeValue::Bool(true)));
    }

    #[test]
    fn test_parse_multiple_traces() {
        let json = r#"{
            "resourceSpans": [{
                "resource": { "attributes": [{ "key": "service.name", "value": { "stringValue": "svc" } }] },
                "scopeSpans": [{
                    "spans": [
                        { "traceId": "trace-A", "spanId": "s1", "name": "op1", "startTimeUnixNano": "100", "endTimeUnixNano": "200" },
                        { "traceId": "trace-B", "spanId": "s2", "name": "op2", "startTimeUnixNano": "300", "endTimeUnixNano": "400" }
                    ]
                }]
            }]
        }"#;
        let (traces, _) = parse_otlp_json(json).unwrap();
        assert_eq!(traces.len(), 2);
    }
}

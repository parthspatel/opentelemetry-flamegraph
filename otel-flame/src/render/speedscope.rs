use crate::render::{RenderError, RenderOptions, Renderer};
use crate::transform::{FlameFrame, FlameGraph};
use serde::Serialize;
use std::collections::HashMap;

/// Exports a flame graph in speedscope JSON format.
/// See: https://www.speedscope.app/file-format-spec.html
pub struct SpeedscopeExporter;

impl SpeedscopeExporter {
    pub fn new() -> Self {
        Self
    }
}

#[derive(Serialize)]
struct SpeedscopeFile {
    #[serde(rename = "$schema")]
    schema: String,
    shared: SpeedscopeShared,
    profiles: Vec<SpeedscopeProfile>,
    name: String,
    #[serde(rename = "activeProfileIndex")]
    active_profile_index: usize,
    exporter: String,
}

#[derive(Serialize)]
struct SpeedscopeShared {
    frames: Vec<SpeedscopeFrame>,
}

#[derive(Serialize)]
struct SpeedscopeFrame {
    name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    file: Option<String>,
}

#[derive(Serialize)]
struct SpeedscopeProfile {
    #[serde(rename = "type")]
    profile_type: String,
    name: String,
    unit: String,
    #[serde(rename = "startValue")]
    start_value: f64,
    #[serde(rename = "endValue")]
    end_value: f64,
    events: Vec<SpeedscopeEvent>,
}

#[derive(Serialize)]
struct SpeedscopeEvent {
    #[serde(rename = "type")]
    event_type: String,
    at: f64,
    frame: usize,
}

fn collect_frames_and_events(
    flame_frame: &FlameFrame,
    frame_index: &mut HashMap<String, usize>,
    frames: &mut Vec<SpeedscopeFrame>,
    events: &mut Vec<SpeedscopeEvent>,
    total_duration_ns: u64,
) {
    let frame_key = format!("{} [{}]", flame_frame.name, flame_frame.metadata.service_name);

    let idx = if let Some(&idx) = frame_index.get(&frame_key) {
        idx
    } else {
        let idx = frames.len();
        frames.push(SpeedscopeFrame {
            name: frame_key.clone(),
            file: Some(flame_frame.metadata.service_name.clone()),
        });
        frame_index.insert(frame_key, idx);
        idx
    };

    let start_ns = flame_frame.x_start * total_duration_ns as f64;
    let end_ns = start_ns + flame_frame.width * total_duration_ns as f64;

    // Open event
    events.push(SpeedscopeEvent {
        event_type: "O".to_string(),
        at: start_ns / 1_000.0, // Convert to microseconds
        frame: idx,
    });

    // Process children
    for child in &flame_frame.children {
        collect_frames_and_events(child, frame_index, frames, events, total_duration_ns);
    }

    // Close event
    events.push(SpeedscopeEvent {
        event_type: "C".to_string(),
        at: end_ns / 1_000.0,
        frame: idx,
    });
}

impl Renderer for SpeedscopeExporter {
    fn render(&self, graph: &FlameGraph, opts: &RenderOptions) -> Result<String, RenderError> {
        if graph.root_frames.is_empty() {
            return Err(RenderError::EmptyGraph);
        }

        let mut frame_index: HashMap<String, usize> = HashMap::new();
        let mut frames = vec![];
        let mut events = vec![];

        for root in &graph.root_frames {
            collect_frames_and_events(
                root,
                &mut frame_index,
                &mut frames,
                &mut events,
                graph.total_duration_ns,
            );
        }

        // Sort events by time
        events.sort_by(|a, b| a.at.partial_cmp(&b.at).unwrap_or(std::cmp::Ordering::Equal));

        let title = opts.title.as_deref().unwrap_or(&graph.title);

        let file = SpeedscopeFile {
            schema: "https://www.speedscope.app/file-format-spec.json".to_string(),
            shared: SpeedscopeShared { frames },
            profiles: vec![SpeedscopeProfile {
                profile_type: "evented".to_string(),
                name: title.to_string(),
                unit: "microseconds".to_string(),
                start_value: 0.0,
                end_value: graph.total_duration_ns as f64 / 1_000.0,
                events,
            }],
            name: title.to_string(),
            active_profile_index: 0,
            exporter: "otel-flame".to_string(),
        };

        serde_json::to_string_pretty(&file)
            .map_err(|e| RenderError::Other(format!("JSON serialization error: {e}")))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::*;
    use crate::transform::TransformMode;

    fn make_span(id: &str, parent: Option<&str>, name: &str, service: &str, start: u64, end: u64) -> Span {
        Span {
            span_id: id.to_string(),
            parent_span_id: parent.map(|s| s.to_string()),
            trace_id: "test".to_string(),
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

    #[test]
    fn test_speedscope_single_span() {
        let trace = crate::model::Trace {
            trace_id: "t1".into(),
            spans: vec![make_span("a", None, "GET /api", "api", 0, 1_000_000)],
        };
        let (fg, _) = FlameGraph::from_trace(&trace, TransformMode::FlameChart);
        let exporter = SpeedscopeExporter::new();
        let json = exporter.render(&fg, &RenderOptions::default()).unwrap();

        // Validate it's parseable JSON
        let parsed: serde_json::Value = serde_json::from_str(&json).unwrap();
        assert_eq!(
            parsed["$schema"],
            "https://www.speedscope.app/file-format-spec.json"
        );
        assert_eq!(parsed["exporter"], "otel-flame");
        assert_eq!(parsed["profiles"][0]["type"], "evented");
        assert_eq!(parsed["profiles"][0]["unit"], "microseconds");

        // Should have frames
        let frames = parsed["shared"]["frames"].as_array().unwrap();
        assert!(!frames.is_empty());
        assert!(frames[0]["name"].as_str().unwrap().contains("GET /api"));

        // Should have open and close events
        let events = parsed["profiles"][0]["events"].as_array().unwrap();
        assert_eq!(events.len(), 2); // Open + Close
        assert_eq!(events[0]["type"], "O");
        assert_eq!(events[1]["type"], "C");
    }

    #[test]
    fn test_speedscope_nested() {
        let trace = crate::model::Trace {
            trace_id: "t1".into(),
            spans: vec![
                make_span("a", None, "handler", "api", 0, 10_000_000),
                make_span("b", Some("a"), "query", "db", 1_000_000, 8_000_000),
            ],
        };
        let (fg, _) = FlameGraph::from_trace(&trace, TransformMode::FlameChart);
        let exporter = SpeedscopeExporter::new();
        let json = exporter.render(&fg, &RenderOptions::default()).unwrap();

        let parsed: serde_json::Value = serde_json::from_str(&json).unwrap();
        let frames = parsed["shared"]["frames"].as_array().unwrap();
        assert_eq!(frames.len(), 2); // handler + query

        let events = parsed["profiles"][0]["events"].as_array().unwrap();
        assert_eq!(events.len(), 4); // O(handler), O(query), C(query), C(handler)
    }

    #[test]
    fn test_speedscope_deduplicates_frames() {
        let trace = crate::model::Trace {
            trace_id: "t1".into(),
            spans: vec![
                make_span("a", None, "handler", "api", 0, 10_000_000),
                make_span("b", Some("a"), "query", "db", 1_000_000, 4_000_000),
                make_span("c", Some("a"), "query", "db", 5_000_000, 9_000_000),
            ],
        };
        let (fg, _) = FlameGraph::from_trace(&trace, TransformMode::FlameChart);
        let exporter = SpeedscopeExporter::new();
        let json = exporter.render(&fg, &RenderOptions::default()).unwrap();

        let parsed: serde_json::Value = serde_json::from_str(&json).unwrap();
        let frames = parsed["shared"]["frames"].as_array().unwrap();
        assert_eq!(frames.len(), 2); // handler + query (deduplicated)
    }

    #[test]
    fn test_speedscope_empty() {
        let trace = crate::model::Trace {
            trace_id: "t1".into(),
            spans: vec![],
        };
        let (fg, _) = FlameGraph::from_trace(&trace, TransformMode::FlameChart);
        let exporter = SpeedscopeExporter::new();
        let result = exporter.render(&fg, &RenderOptions::default());
        assert!(result.is_err());
    }
}

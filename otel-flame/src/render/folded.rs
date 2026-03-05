use crate::render::{RenderError, RenderOptions, Renderer};
use crate::transform::{FlameFrame, FlameGraph};

/// Exports a flame graph in Brendan Gregg's folded/collapsed stack format.
///
/// Format: `frame1;frame2;frame3 count`
/// Where count is duration in microseconds.
pub struct FoldedExporter;

impl FoldedExporter {
    pub fn new() -> Self {
        Self
    }

    fn collect_paths(frame: &FlameFrame, current_path: &mut Vec<String>, output: &mut Vec<String>) {
        current_path.push(format!(
            "{} [{}]",
            frame.name, frame.metadata.service_name
        ));

        // Emit this path with duration in microseconds
        let duration_us = frame.metadata.duration_ns / 1000;
        if duration_us > 0 {
            output.push(format!("{} {}", current_path.join(";"), duration_us));
        }

        for child in &frame.children {
            Self::collect_paths(child, current_path, output);
        }

        current_path.pop();
    }
}

impl Renderer for FoldedExporter {
    fn render(&self, graph: &FlameGraph, _opts: &RenderOptions) -> Result<String, RenderError> {
        if graph.root_frames.is_empty() {
            return Err(RenderError::EmptyGraph);
        }

        let mut lines = vec![];
        let mut path = vec![];

        for frame in &graph.root_frames {
            Self::collect_paths(frame, &mut path, &mut lines);
        }

        lines.sort();
        Ok(lines.join("\n"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::*;
    use crate::transform::TransformMode;
    use std::collections::HashMap;

    fn make_span(
        id: &str,
        parent: Option<&str>,
        name: &str,
        service: &str,
        start: u64,
        end: u64,
    ) -> Span {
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
    fn test_folded_single_span() {
        let trace = crate::model::Trace {
            trace_id: "t1".into(),
            spans: vec![make_span("a", None, "GET /api", "api", 0, 5_000_000)], // 5ms = 5000us
        };
        let (fg, _) = FlameGraph::from_trace(&trace, TransformMode::FlameChart);
        let exporter = FoldedExporter::new();
        let output = exporter.render(&fg, &RenderOptions::default()).unwrap();

        assert_eq!(output, "GET /api [api] 5000");
    }

    #[test]
    fn test_folded_nested_spans() {
        let trace = crate::model::Trace {
            trace_id: "t1".into(),
            spans: vec![
                make_span("a", None, "handler", "api", 0, 10_000_000),
                make_span("b", Some("a"), "db query", "db", 1_000_000, 8_000_000),
            ],
        };
        let (fg, _) = FlameGraph::from_trace(&trace, TransformMode::FlameChart);
        let exporter = FoldedExporter::new();
        let output = exporter.render(&fg, &RenderOptions::default()).unwrap();
        let lines: Vec<&str> = output.lines().collect();

        assert_eq!(lines.len(), 2);
        assert!(lines.iter().any(|l| *l == "handler [api] 10000"));
        assert!(lines
            .iter()
            .any(|l| *l == "handler [api];db query [db] 7000"));
    }

    #[test]
    fn test_folded_sorted() {
        let trace = crate::model::Trace {
            trace_id: "t1".into(),
            spans: vec![
                make_span("a", None, "z-handler", "api", 0, 10_000_000),
                make_span("b", None, "a-handler", "api", 10_000_000, 20_000_000),
            ],
        };
        let (fg, _) = FlameGraph::from_trace(&trace, TransformMode::FlameChart);
        let exporter = FoldedExporter::new();
        let output = exporter.render(&fg, &RenderOptions::default()).unwrap();
        let lines: Vec<&str> = output.lines().collect();

        // Should be alphabetically sorted
        assert!(lines[0].starts_with("a-handler"));
        assert!(lines[1].starts_with("z-handler"));
    }

    #[test]
    fn test_folded_empty() {
        let trace = crate::model::Trace {
            trace_id: "t1".into(),
            spans: vec![],
        };
        let (fg, _) = FlameGraph::from_trace(&trace, TransformMode::FlameChart);
        let exporter = FoldedExporter::new();
        let result = exporter.render(&fg, &RenderOptions::default());
        assert!(result.is_err());
    }

    #[test]
    fn test_folded_deep_nesting() {
        let trace = crate::model::Trace {
            trace_id: "t1".into(),
            spans: vec![
                make_span("a", None, "root", "s1", 0, 100_000),
                make_span("b", Some("a"), "mid", "s2", 10_000, 90_000),
                make_span("c", Some("b"), "leaf", "s3", 20_000, 80_000),
            ],
        };
        let (fg, _) = FlameGraph::from_trace(&trace, TransformMode::FlameChart);
        let exporter = FoldedExporter::new();
        let output = exporter.render(&fg, &RenderOptions::default()).unwrap();

        assert!(output.contains("root [s1];mid [s2];leaf [s3]"));
    }
}

use crate::render::{RenderError, RenderOptions, Renderer};
use crate::transform::{FlameFrame, FlameGraph};

/// Renders a flame graph as colored ASCII art for terminal display.
pub struct TerminalRenderer;

impl TerminalRenderer {
    pub fn new() -> Self {
        Self
    }

    fn render_frame_line(frame: &FlameFrame, total_cols: u32) -> String {
        let start_col = (frame.x_start * total_cols as f64).round() as usize;
        let width_cols = (frame.width * total_cols as f64).round().max(1.0) as usize;

        let indent = " ".repeat(start_col);

        let duration_ms = frame.metadata.duration_ns as f64 / 1_000_000.0;
        let label = format!(
            "{} ({:.2}ms)",
            frame.name, duration_ms
        );

        // Truncate label to fit
        let display_label = if label.len() > width_cols.saturating_sub(2) {
            if width_cols > 4 {
                format!("[{}]", &label[..width_cols.saturating_sub(3)])
            } else {
                "[ ]".to_string()
            }
        } else {
            let padding = width_cols.saturating_sub(label.len()).saturating_sub(2);
            format!("[{}{}]", label, " ".repeat(padding))
        };

        // Color based on status
        let colored = if frame.metadata.status.is_error() {
            format!("\x1b[31m{display_label}\x1b[0m") // Red
        } else {
            display_label
        };

        format!("{indent}{colored}")
    }
}

impl Renderer for TerminalRenderer {
    fn render(&self, graph: &FlameGraph, opts: &RenderOptions) -> Result<String, RenderError> {
        if graph.root_frames.is_empty() {
            return Err(RenderError::EmptyGraph);
        }

        let cols = opts.width.min(200); // Terminal typically < 200 cols
        let title = opts.title.as_deref().unwrap_or(&graph.title);

        let mut lines = vec![];
        lines.push(format!("╔{}╗", "═".repeat(cols as usize - 2)));
        lines.push(format!("║ {:<width$}║", title, width = cols as usize - 3));
        lines.push(format!("╠{}╣", "═".repeat(cols as usize - 2)));

        // Group frames by depth for rendering
        let all_frames = graph.flatten();
        let mut depth_frames: Vec<Vec<&FlameFrame>> = vec![vec![]; graph.max_depth];
        for frame in &all_frames {
            if frame.depth < depth_frames.len() {
                depth_frames[frame.depth].push(frame);
            }
        }

        for depth_level in &depth_frames {
            if depth_level.is_empty() {
                continue;
            }
            let mut line_parts: Vec<String> = vec![];
            for frame in depth_level {
                line_parts.push(Self::render_frame_line(frame, cols));
            }
            // Merge frame parts for this depth level
            lines.push(line_parts.join(""));
        }

        lines.push(format!("╚{}╝", "═".repeat(cols as usize - 2)));

        let duration_ms = graph.total_duration_ns as f64 / 1_000_000.0;
        lines.push(format!(
            "Frames: {} | Depth: {} | Duration: {:.2}ms",
            graph.frame_count, graph.max_depth, duration_ms
        ));

        Ok(lines.join("\n"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::*;
    use crate::transform::TransformMode;
    use std::collections::HashMap;

    fn make_span(id: &str, parent: Option<&str>, name: &str, start: u64, end: u64) -> Span {
        Span {
            span_id: id.to_string(),
            parent_span_id: parent.map(|s| s.to_string()),
            trace_id: "test".to_string(),
            name: name.to_string(),
            service_name: "svc".to_string(),
            kind: SpanKind::Server,
            start_time_ns: start,
            end_time_ns: end,
            status: SpanStatus::Ok,
            attributes: HashMap::new(),
            events: vec![],
        }
    }

    #[test]
    fn test_terminal_render_single_span() {
        let trace = crate::model::Trace {
            trace_id: "t1".into(),
            spans: vec![make_span("a", None, "GET /api", 0, 1_000_000)],
        };
        let (fg, _) = FlameGraph::from_trace(&trace, TransformMode::FlameChart);
        let renderer = TerminalRenderer::new();
        let opts = RenderOptions {
            width: 80,
            ..Default::default()
        };
        let output = renderer.render(&fg, &opts).unwrap();

        assert!(output.contains("GET /api"));
        assert!(output.contains("Frames: 1"));
    }

    #[test]
    fn test_terminal_render_with_error() {
        let mut span = make_span("a", None, "failing-op", 0, 1000);
        span.status = SpanStatus::Error;
        let trace = crate::model::Trace {
            trace_id: "t1".into(),
            spans: vec![span],
        };
        let (fg, _) = FlameGraph::from_trace(&trace, TransformMode::FlameChart);
        let renderer = TerminalRenderer::new();
        let opts = RenderOptions {
            width: 80,
            ..Default::default()
        };
        let output = renderer.render(&fg, &opts).unwrap();

        assert!(output.contains("\x1b[31m")); // Red ANSI
    }

    #[test]
    fn test_terminal_empty_graph() {
        let trace = crate::model::Trace {
            trace_id: "t1".into(),
            spans: vec![],
        };
        let (fg, _) = FlameGraph::from_trace(&trace, TransformMode::FlameChart);
        let renderer = TerminalRenderer::new();
        let result = renderer.render(&fg, &RenderOptions::default());
        assert!(result.is_err());
    }
}

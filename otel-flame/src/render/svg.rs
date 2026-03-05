use crate::model::SpanStatus;
use crate::render::{ColorScheme, RenderError, RenderOptions, Renderer};
use crate::transform::{FlameFrame, FlameGraph};

pub struct SvgRenderer;

impl SvgRenderer {
    pub fn new() -> Self {
        Self
    }

    fn frame_color(frame: &FlameFrame, scheme: ColorScheme) -> String {
        match scheme {
            ColorScheme::ByStatus => match frame.metadata.status {
                SpanStatus::Error => "rgb(235, 80, 80)".to_string(),
                SpanStatus::Ok => "rgb(80, 190, 80)".to_string(),
                SpanStatus::Unset => "rgb(230, 180, 60)".to_string(),
            },
            ColorScheme::ByKind => {
                let hue = match frame.metadata.span_kind {
                    crate::model::SpanKind::Server => 200,   // blue
                    crate::model::SpanKind::Client => 30,    // orange
                    crate::model::SpanKind::Producer => 120, // green
                    crate::model::SpanKind::Consumer => 280, // purple
                    crate::model::SpanKind::Internal => 50,  // yellow
                    crate::model::SpanKind::Unspecified => 0, // red
                };
                format!("hsl({hue}, 70%, 60%)")
            }
            ColorScheme::Hot => {
                // Classic warm palette based on depth
                let r = 205 + ((frame.depth as u32 * 50) % 50);
                let g = 60 + ((frame.depth as u32 * 30) % 140);
                let b = 30 + ((frame.depth as u32 * 20) % 55);
                format!("rgb({r}, {g}, {b})")
            }
            ColorScheme::ByService => {
                // Consistent color per service name using simple hash
                let hash = frame
                    .metadata
                    .service_name
                    .bytes()
                    .fold(0u32, |acc, b| acc.wrapping_mul(31).wrapping_add(b as u32));
                let hue = hash % 360;
                let sat = 55 + (hash / 360) % 25;
                let light = 55 + (hash / 9000) % 15;
                format!("hsl({hue}, {sat}%, {light}%)")
            }
        }
    }

    fn escape_xml(s: &str) -> String {
        s.replace('&', "&amp;")
            .replace('<', "&lt;")
            .replace('>', "&gt;")
            .replace('"', "&quot;")
            .replace('\'', "&apos;")
    }

    fn render_frame(
        frame: &FlameFrame,
        opts: &RenderOptions,
        color_scheme: ColorScheme,
    ) -> String {
        let x = (frame.x_start * opts.width as f64).round();
        let w = (frame.width * opts.width as f64).round();
        let y = (frame.depth as f64) * opts.frame_height as f64;

        if w < 1.0 {
            return String::new();
        }

        let color = Self::frame_color(frame, color_scheme);
        let title = Self::escape_xml(&frame.name);
        let duration_ms = frame.metadata.duration_ns as f64 / 1_000_000.0;
        let service = Self::escape_xml(&frame.metadata.service_name);

        let tooltip = format!(
            "{title} ({service}) — {duration_ms:.2}ms [{}]",
            frame.metadata.span_kind.as_str()
        );

        let text_fits = w > (opts.font_size as f64 * 3.0);
        let text_elem = if text_fits {
            let truncated = if title.len() as f64 * opts.font_size as f64 * 0.6 > w {
                let max_chars = (w / (opts.font_size as f64 * 0.6)) as usize;
                if max_chars > 2 {
                    format!("{}..", &title[..max_chars.min(title.len()).saturating_sub(2)])
                } else {
                    String::new()
                }
            } else {
                title.clone()
            };
            format!(
                r#"<text x="{}" y="{}" font-size="{}" fill="rgb(0,0,0)">{}</text>"#,
                x + 3.0,
                y + opts.frame_height as f64 - 4.0,
                opts.font_size,
                truncated
            )
        } else {
            String::new()
        };

        let status_indicator = if frame.metadata.status.is_error() {
            format!(
                r#"<rect x="{}" y="{}" width="3" height="{}" fill="rgb(200,0,0)" />"#,
                x, y, opts.frame_height
            )
        } else {
            String::new()
        };

        format!(
            r#"<g class="frame" data-name="{title}"><title>{tooltip}</title><rect x="{x}" y="{y}" width="{w}" height="{fh}" fill="{color}" rx="1" ry="1" />{status_indicator}{text_elem}</g>"#,
            fh = opts.frame_height - 1,
        )
    }

    fn render_interactive_script() -> &'static str {
        r#"<script type="text/ecmascript"><![CDATA[
var details = document.getElementById("details");
var frames = document.querySelectorAll(".frame");
frames.forEach(function(f) {
    f.addEventListener("mouseenter", function() {
        var t = f.querySelector("title");
        if (t) details.textContent = t.textContent;
    });
    f.addEventListener("mouseleave", function() {
        details.textContent = " ";
    });
});

var searchInput = document.getElementById("search");
if (searchInput) {
    searchInput.addEventListener("input", function() {
        var q = searchInput.value.toLowerCase();
        frames.forEach(function(f) {
            var name = f.getAttribute("data-name") || "";
            var rect = f.querySelector("rect");
            if (!rect) return;
            if (q && name.toLowerCase().indexOf(q) >= 0) {
                rect.setAttribute("fill", "rgb(230, 100, 230)");
            } else {
                // Reset would need original color stored
            }
        });
    });
}
]]></script>"#
    }
}

impl Renderer for SvgRenderer {
    fn render(&self, graph: &FlameGraph, opts: &RenderOptions) -> Result<String, RenderError> {
        if graph.root_frames.is_empty() {
            return Err(RenderError::EmptyGraph);
        }

        let title = opts.title.as_deref().unwrap_or(&graph.title);
        let title_height = 30.0;
        let search_height = 25.0;
        let details_height = 20.0;
        let header_height = title_height + search_height + details_height;
        let content_height = (graph.max_depth as f64) * opts.frame_height as f64;
        let total_height = header_height + content_height + 10.0;

        let mut svg = String::with_capacity(4096);

        // SVG header
        svg.push_str(&format!(
            r#"<?xml version="1.0" standalone="no"?>
<!DOCTYPE svg PUBLIC "-//W3C//DTD SVG 1.1//EN" "http://www.w3.org/Graphics/SVG/1.1/DTD/svg11.dtd">
<svg version="1.1" width="{w}" height="{h}" xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink">
<style>
  .frame rect {{ stroke: rgb(192,192,192); stroke-width: 0.5; cursor: pointer; }}
  .frame rect:hover {{ stroke: rgb(0,0,0); stroke-width: 1; }}
  .frame text {{ font-family: monospace; pointer-events: none; }}
</style>
<rect x="0" y="0" width="{w}" height="{h}" fill="rgb(240,240,240)" />
"#,
            w = opts.width,
            h = total_height,
        ));

        // Title
        svg.push_str(&format!(
            r#"<text x="{}" y="20" font-size="16" font-family="monospace" fill="rgb(0,0,0)">{}</text>
"#,
            opts.width / 2,
            Self::escape_xml(title)
        ));

        // Search box
        svg.push_str(&format!(
            r#"<foreignObject x="10" y="{}" width="200" height="20">
  <body xmlns="http://www.w3.org/1999/xhtml">
    <input id="search" type="text" placeholder="Search..." style="width:190px;font-size:11px;" />
  </body>
</foreignObject>
"#,
            title_height
        ));

        // Details bar
        svg.push_str(&format!(
            r#"<text id="details" x="10" y="{}" font-size="12" font-family="monospace" fill="rgb(0,0,0)"> </text>
"#,
            title_height + search_height + 14.0
        ));

        // Render all frames
        svg.push_str(&format!(
            r#"<g transform="translate(0, {})">"#,
            header_height
        ));
        let all_frames = graph.flatten();
        for frame in &all_frames {
            if frame.width < opts.min_width_fraction {
                continue;
            }
            let frame_svg = Self::render_frame(frame, opts, opts.color_scheme);
            if !frame_svg.is_empty() {
                svg.push_str(&frame_svg);
                svg.push('\n');
            }
        }
        svg.push_str("</g>\n");

        // Interactive script
        svg.push_str(Self::render_interactive_script());
        svg.push_str("\n</svg>\n");

        Ok(svg)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::*;
    use crate::transform::TransformMode;
    use std::collections::HashMap;

    fn make_trace(spans: Vec<Span>) -> crate::model::Trace {
        crate::model::Trace {
            trace_id: "test-trace".into(),
            spans,
        }
    }

    fn make_span(id: &str, parent: Option<&str>, name: &str, start: u64, end: u64) -> Span {
        Span {
            span_id: id.to_string(),
            parent_span_id: parent.map(|s| s.to_string()),
            trace_id: "test-trace".to_string(),
            name: name.to_string(),
            service_name: "test-service".to_string(),
            kind: SpanKind::Server,
            start_time_ns: start,
            end_time_ns: end,
            status: SpanStatus::Ok,
            attributes: HashMap::new(),
            events: vec![],
        }
    }

    #[test]
    fn test_render_empty_graph() {
        let trace = make_trace(vec![]);
        let (fg, _) = FlameGraph::from_trace(&trace, TransformMode::FlameChart);
        let renderer = SvgRenderer::new();
        let result = renderer.render(&fg, &RenderOptions::default());
        assert!(matches!(result, Err(RenderError::EmptyGraph)));
    }

    #[test]
    fn test_render_single_span() {
        let trace = make_trace(vec![make_span("a", None, "GET /api", 0, 1_000_000)]);
        let (fg, _) = FlameGraph::from_trace(&trace, TransformMode::FlameChart);
        let renderer = SvgRenderer::new();
        let svg = renderer.render(&fg, &RenderOptions::default()).unwrap();

        assert!(svg.contains("<?xml"));
        assert!(svg.contains("<svg"));
        assert!(svg.contains("GET /api"));
        assert!(svg.contains("</svg>"));
        assert!(svg.contains("class=\"frame\""));
    }

    #[test]
    fn test_render_multi_span() {
        let trace = make_trace(vec![
            make_span("a", None, "root", 0, 1000),
            make_span("b", Some("a"), "child-1", 100, 500),
            make_span("c", Some("a"), "child-2", 600, 900),
        ]);
        let (fg, _) = FlameGraph::from_trace(&trace, TransformMode::FlameChart);
        let renderer = SvgRenderer::new();
        let svg = renderer.render(&fg, &RenderOptions::default()).unwrap();

        assert!(svg.contains("root"));
        assert!(svg.contains("child-1"));
        assert!(svg.contains("child-2"));
    }

    #[test]
    fn test_render_with_error_status() {
        let mut span = make_span("a", None, "failing", 0, 1000);
        span.status = SpanStatus::Error;

        let trace = make_trace(vec![span]);
        let (fg, _) = FlameGraph::from_trace(&trace, TransformMode::FlameChart);
        let renderer = SvgRenderer::new();
        let opts = RenderOptions {
            color_scheme: ColorScheme::ByStatus,
            ..Default::default()
        };
        let svg = renderer.render(&fg, &opts).unwrap();

        assert!(svg.contains("235, 80, 80")); // Error red
    }

    #[test]
    fn test_render_with_custom_title() {
        let trace = make_trace(vec![make_span("a", None, "op", 0, 1000)]);
        let (fg, _) = FlameGraph::from_trace(&trace, TransformMode::FlameChart);
        let renderer = SvgRenderer::new();
        let opts = RenderOptions {
            title: Some("My Custom Title".into()),
            ..Default::default()
        };
        let svg = renderer.render(&fg, &opts).unwrap();

        assert!(svg.contains("My Custom Title"));
    }

    #[test]
    fn test_render_escapes_xml() {
        let trace = make_trace(vec![make_span("a", None, "GET /api?q=<test>&x=1", 0, 1000)]);
        let (fg, _) = FlameGraph::from_trace(&trace, TransformMode::FlameChart);
        let renderer = SvgRenderer::new();
        let svg = renderer.render(&fg, &RenderOptions::default()).unwrap();

        assert!(!svg.contains("q=<test>")); // Should be escaped
        assert!(svg.contains("&lt;test&gt;"));
        assert!(svg.contains("&amp;"));
    }

    #[test]
    fn test_render_color_schemes() {
        let trace = make_trace(vec![make_span("a", None, "op", 0, 1000)]);
        let (fg, _) = FlameGraph::from_trace(&trace, TransformMode::FlameChart);
        let renderer = SvgRenderer::new();

        // Each scheme should produce valid SVG
        for scheme in [
            ColorScheme::ByService,
            ColorScheme::ByStatus,
            ColorScheme::ByKind,
            ColorScheme::Hot,
        ] {
            let opts = RenderOptions {
                color_scheme: scheme,
                ..Default::default()
            };
            let svg = renderer.render(&fg, &opts).unwrap();
            assert!(svg.contains("<svg"));
            assert!(svg.contains("</svg>"));
        }
    }

    #[test]
    fn test_render_includes_interactive_script() {
        let trace = make_trace(vec![make_span("a", None, "op", 0, 1000)]);
        let (fg, _) = FlameGraph::from_trace(&trace, TransformMode::FlameChart);
        let renderer = SvgRenderer::new();
        let svg = renderer.render(&fg, &RenderOptions::default()).unwrap();

        assert!(svg.contains("<script"));
        assert!(svg.contains("mouseenter"));
        assert!(svg.contains("search"));
    }

    #[test]
    fn test_render_custom_dimensions() {
        let trace = make_trace(vec![make_span("a", None, "op", 0, 1000)]);
        let (fg, _) = FlameGraph::from_trace(&trace, TransformMode::FlameChart);
        let renderer = SvgRenderer::new();
        let opts = RenderOptions {
            width: 800,
            frame_height: 24,
            font_size: 14,
            ..Default::default()
        };
        let svg = renderer.render(&fg, &opts).unwrap();

        assert!(svg.contains("width=\"800\""));
    }
}

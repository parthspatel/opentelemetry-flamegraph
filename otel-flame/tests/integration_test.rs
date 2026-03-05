use otel_flame::ingest::otlp_json;
use otel_flame::filter::SpanFilter;
use otel_flame::render::folded::FoldedExporter;
use otel_flame::render::html::HtmlRenderer;
use otel_flame::render::speedscope::SpeedscopeExporter;
use otel_flame::render::svg::SvgRenderer;
use otel_flame::render::terminal::TerminalRenderer;
use otel_flame::render::{RenderOptions, Renderer, ColorScheme};
use otel_flame::transform::{FlameGraph, TransformMode};
use otel_flame::model::*;

fn load_fixture(name: &str) -> String {
    let path = format!("{}/testdata/{}", env!("CARGO_MANIFEST_DIR").replace("/otel-flame", ""), name);
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("Failed to read {}: {}", path, e))
}

// --- End-to-end: parse → transform → render ---

#[test]
fn test_e2e_simple_trace_to_svg() {
    let json = load_fixture("simple_trace.json");
    let (trace, warnings) = otlp_json::parse_single_trace(&json).unwrap();
    assert!(warnings.is_empty());
    assert_eq!(trace.spans.len(), 5);
    assert_eq!(trace.trace_id, "5b8efff798038103d269b633813fc60c");

    let (fg, _) = FlameGraph::from_trace(&trace, TransformMode::FlameChart);
    assert_eq!(fg.frame_count, 5);
    assert_eq!(fg.max_depth, 3); // root → fetch users → SELECT

    let svg = SvgRenderer::new()
        .render(&fg, &RenderOptions::default())
        .unwrap();
    assert!(svg.contains("<svg"));
    assert!(svg.contains("GET /api/users"));
    assert!(svg.contains("authenticate"));
    assert!(svg.contains("fetch users"));
    assert!(svg.contains("SELECT * FROM users"));
    assert!(svg.contains("serialize response"));
}

#[test]
fn test_e2e_simple_trace_to_html() {
    let json = load_fixture("simple_trace.json");
    let (trace, _) = otlp_json::parse_single_trace(&json).unwrap();
    let (fg, _) = FlameGraph::from_trace(&trace, TransformMode::FlameChart);

    let html = HtmlRenderer::new()
        .render(&fg, &RenderOptions::default())
        .unwrap();
    assert!(html.contains("<!DOCTYPE html>"));
    assert!(html.contains("<svg"));
    assert!(html.contains("GET /api/users"));
    assert!(html.contains("otel-flame"));
}

#[test]
fn test_e2e_simple_trace_to_terminal() {
    let json = load_fixture("simple_trace.json");
    let (trace, _) = otlp_json::parse_single_trace(&json).unwrap();
    let (fg, _) = FlameGraph::from_trace(&trace, TransformMode::FlameChart);

    let opts = RenderOptions { width: 120, ..Default::default() };
    let output = TerminalRenderer::new().render(&fg, &opts).unwrap();
    assert!(output.contains("GET /api/users"));
    assert!(output.contains("Frames: 5"));
}

#[test]
fn test_e2e_simple_trace_to_folded() {
    let json = load_fixture("simple_trace.json");
    let (trace, _) = otlp_json::parse_single_trace(&json).unwrap();
    let (fg, _) = FlameGraph::from_trace(&trace, TransformMode::FlameChart);

    let output = FoldedExporter::new()
        .render(&fg, &RenderOptions::default())
        .unwrap();
    let lines: Vec<&str> = output.lines().collect();
    assert!(!lines.is_empty());

    // Should contain the full path for the DB query
    assert!(lines.iter().any(|l| l.contains("GET /api/users")
        && l.contains("fetch users")
        && l.contains("SELECT * FROM users")));
}

#[test]
fn test_e2e_simple_trace_to_speedscope() {
    let json = load_fixture("simple_trace.json");
    let (trace, _) = otlp_json::parse_single_trace(&json).unwrap();
    let (fg, _) = FlameGraph::from_trace(&trace, TransformMode::FlameChart);

    let output = SpeedscopeExporter::new()
        .render(&fg, &RenderOptions::default())
        .unwrap();
    let parsed: serde_json::Value = serde_json::from_str(&output).unwrap();
    assert_eq!(parsed["$schema"], "https://www.speedscope.app/file-format-spec.json");
    assert_eq!(parsed["exporter"], "otel-flame");

    let frames = parsed["shared"]["frames"].as_array().unwrap();
    assert_eq!(frames.len(), 5);
}

// --- Multi-service trace ---

#[test]
fn test_e2e_multi_service_trace() {
    let json = load_fixture("multi_service_trace.json");
    let (trace, _) = otlp_json::parse_single_trace(&json).unwrap();

    assert_eq!(trace.spans.len(), 4);
    let services = trace.service_names();
    assert_eq!(services, vec!["api-server", "database", "frontend"]);

    let (fg, _) = FlameGraph::from_trace(&trace, TransformMode::FlameChart);
    assert_eq!(fg.max_depth, 3);

    let svg = SvgRenderer::new()
        .render(&fg, &RenderOptions::default())
        .unwrap();
    assert!(svg.contains("page load"));
    assert!(svg.contains("GET /api/data"));
    assert!(svg.contains("cache lookup"));
    assert!(svg.contains("SELECT query"));
}

// --- Error trace ---

#[test]
fn test_e2e_error_trace() {
    let json = load_fixture("error_trace.json");
    let (trace, _) = otlp_json::parse_single_trace(&json).unwrap();

    assert_eq!(trace.spans.len(), 3);

    let root = trace.spans.iter().find(|s| s.is_root()).unwrap();
    assert_eq!(root.status, SpanStatus::Error);
    assert_eq!(root.events.len(), 1);
    assert_eq!(root.events[0].name, "exception");

    let gateway_span = trace.spans.iter().find(|s| s.name == "charge gateway").unwrap();
    assert_eq!(gateway_span.status, SpanStatus::Error);

    // Render with status colors
    let (fg, _) = FlameGraph::from_trace(&trace, TransformMode::FlameChart);
    let opts = RenderOptions {
        color_scheme: ColorScheme::ByStatus,
        ..Default::default()
    };
    let svg = SvgRenderer::new().render(&fg, &opts).unwrap();
    assert!(svg.contains("235, 80, 80")); // Error red
    assert!(svg.contains("80, 190, 80")); // OK green for validate card
}

// --- Filtering ---

#[test]
fn test_filter_by_service() {
    let json = load_fixture("multi_service_trace.json");
    let (trace, _) = otlp_json::parse_single_trace(&json).unwrap();

    let filter = SpanFilter::new().with_service("database");
    let filtered = filter.apply(&trace);
    assert_eq!(filtered.spans.len(), 1);
    assert_eq!(filtered.spans[0].name, "SELECT query");
}

#[test]
fn test_filter_by_duration() {
    let json = load_fixture("multi_service_trace.json");
    let (trace, _) = otlp_json::parse_single_trace(&json).unwrap();

    // Only spans >= 100ms
    let filter = SpanFilter::new().with_min_duration_ms(100.0);
    let filtered = filter.apply(&trace);

    // page load = 200ms, GET /api/data = 170ms, SELECT query = 120ms, cache lookup = 10ms
    assert_eq!(filtered.spans.len(), 3);
    assert!(filtered.spans.iter().all(|s| s.duration_ms() >= 100.0));
}

#[test]
fn test_filter_by_status_error() {
    let json = load_fixture("error_trace.json");
    let (trace, _) = otlp_json::parse_single_trace(&json).unwrap();

    let filter = SpanFilter::new().with_status(SpanStatus::Error);
    let filtered = filter.apply(&trace);
    assert_eq!(filtered.spans.len(), 2); // process payment + charge gateway
}

// --- Transform modes ---

#[test]
fn test_flamegraph_mode_aggregation() {
    let json = load_fixture("simple_trace.json");
    let (trace, _) = otlp_json::parse_single_trace(&json).unwrap();

    let (fg_chart, _) = FlameGraph::from_trace(&trace, TransformMode::FlameChart);
    let (fg_graph, _) = FlameGraph::from_trace(&trace, TransformMode::FlameGraph);

    // FlameChart preserves each span individually
    assert_eq!(fg_chart.frame_count, 5);

    // FlameGraph merges identical names (in this case no duplicates, so same count)
    assert_eq!(fg_graph.frame_count, 5);
}

// --- Color schemes ---

#[test]
fn test_all_color_schemes_produce_valid_svg() {
    let json = load_fixture("simple_trace.json");
    let (trace, _) = otlp_json::parse_single_trace(&json).unwrap();
    let (fg, _) = FlameGraph::from_trace(&trace, TransformMode::FlameChart);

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
        let svg = SvgRenderer::new().render(&fg, &opts).unwrap();
        assert!(svg.starts_with("<?xml"));
        assert!(svg.contains("</svg>"));
    }
}

// --- Edge cases ---

#[test]
fn test_attributes_preserved() {
    let json = load_fixture("simple_trace.json");
    let (trace, _) = otlp_json::parse_single_trace(&json).unwrap();

    let root = trace.spans.iter().find(|s| s.name == "GET /api/users").unwrap();
    assert_eq!(
        root.attributes.get("http.method"),
        Some(&AttributeValue::String("GET".into()))
    );
    assert_eq!(
        root.attributes.get("http.status_code"),
        Some(&AttributeValue::Int(200))
    );

    let db_span = trace.spans.iter().find(|s| s.name == "SELECT * FROM users").unwrap();
    assert_eq!(
        db_span.attributes.get("db.system"),
        Some(&AttributeValue::String("postgresql".into()))
    );
}

#[test]
fn test_events_preserved() {
    let json = load_fixture("error_trace.json");
    let (trace, _) = otlp_json::parse_single_trace(&json).unwrap();

    let root = trace.spans.iter().find(|s| s.name == "process payment").unwrap();
    assert_eq!(root.events.len(), 1);

    let event = &root.events[0];
    assert_eq!(event.name, "exception");
    assert_eq!(
        event.attributes.get("exception.type"),
        Some(&AttributeValue::String("TimeoutError".into()))
    );
}

#[test]
fn test_float_attributes_preserved() {
    let json = load_fixture("error_trace.json");
    let (trace, _) = otlp_json::parse_single_trace(&json).unwrap();

    let root = trace.spans.iter().find(|s| s.name == "process payment").unwrap();
    assert_eq!(
        root.attributes.get("payment.amount"),
        Some(&AttributeValue::Float(49.99))
    );
}

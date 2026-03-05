# Product Design: otel-flame

## Vision

A fast, Rust-native CLI tool and library that converts OpenTelemetry trace data into interactive flame graph visualizations. It bridges the gap between distributed tracing (which shows *what* happened) and flame graph visualization (which makes temporal relationships instantly visible).

## Problem Statement

Today, viewing OTel traces requires running Jaeger/Tempo/Zipkin UIs. These are heavyweight web applications. Engineers often need:

1. **Quick local visualization** of trace data exported during development/debugging
2. **CI/CD integration** — rendering trace flame graphs as build artifacts
3. **Offline analysis** — viewing traces without a running backend
4. **Programmatic rendering** — embedding flame graph generation in Rust tooling
5. **Export to standard formats** — interoperability with speedscope, pprof, etc.

## Target Users

1. **Backend engineers** instrumenting services with OpenTelemetry
2. **SRE/DevOps** analyzing production traces offline
3. **Platform teams** building observability tooling
4. **CI/CD systems** generating trace visualizations as artifacts

## Core Capabilities

### Input Sources
1. **OTLP JSON files** — exported from OTel Collector or SDKs
2. **OTLP HTTP endpoint** — act as a lightweight OTLP receiver
3. **Jaeger API** — fetch traces from a running Jaeger instance
4. **Tempo API** — fetch traces from Grafana Tempo
5. **stdin** — pipe OTLP JSON from other tools

### Rendering Outputs
1. **SVG** — static interactive flame graphs (primary, like Brendan Gregg's)
2. **HTML** — self-contained interactive viewer with zoom/search/tooltips
3. **Folded stacks** — export to Brendan Gregg's collapsed format for use with other tools
4. **JSON (speedscope)** — export to speedscope format for advanced analysis
5. **Terminal** — ASCII flame graph for quick CLI viewing

### Visualization Modes
1. **Trace Flame Chart** — time-ordered, x-axis = wall clock, shows span parallelism
2. **Aggregated Flame Graph** — merged identical spans, x-axis = total duration, Gregg-style
3. **Service Map** — (stretch) shows inter-service call flow

### Key Features
- **Color by**: service, span kind, status (error=red), duration percentile, custom attribute
- **Filter**: by service name, span kind, status, minimum duration, attribute match
- **Search**: regex highlighting across span names
- **Zoom**: click to zoom into subtrees
- **Metadata**: tooltips showing span attributes, events, timing
- **Differential**: compare two traces side-by-side

## Non-Goals (v1)

- Full-featured tracing UI (Jaeger replacement)
- Continuous profiling (Pyroscope replacement)
- Real-time streaming visualization
- WebGL/Canvas rendering (SVG + HTML is sufficient for v1)

## CLI Interface

```bash
# From OTLP JSON file
otel-flame render trace.json -o flame.svg

# From OTLP JSON on stdin
cat trace.json | otel-flame render - -o flame.svg

# From Jaeger
otel-flame fetch jaeger --trace-id abc123 --endpoint http://localhost:16686 | otel-flame render - -o flame.html

# From Tempo
otel-flame fetch tempo --trace-id abc123 --endpoint http://localhost:3200 -o flame.svg

# As OTLP receiver (listen, collect, render)
otel-flame listen --port 4318 --output-dir ./traces/

# Export to folded stacks
otel-flame export folded trace.json > trace.folded

# Export to speedscope
otel-flame export speedscope trace.json -o trace.speedscope.json

# Terminal rendering
otel-flame render trace.json --format terminal

# Filter and render
otel-flame render trace.json --service "api-gateway" --min-duration 10ms -o filtered.svg

# Differential
otel-flame diff baseline.json canary.json -o diff.svg
```

## Library API (Rust)

```rust
use otel_flame::{OtlpTrace, FlameGraph, RenderOptions, OutputFormat};

// Parse OTLP JSON
let trace = OtlpTrace::from_json(json_str)?;

// Build flame graph
let flame = FlameGraph::from_trace(&trace, &FlameGraphOptions::default())?;

// Render to SVG
let svg = flame.render_svg(&RenderOptions::default())?;

// Render to HTML
let html = flame.render_html(&RenderOptions::default())?;

// Export to folded stacks
let folded = flame.to_folded_stacks()?;
```

## Success Metrics

1. Renders a 1000-span trace to SVG in < 100ms
2. Output SVGs are visually correct and match expected flame graph conventions
3. Supports all standard OTLP JSON trace exports without errors
4. Library API is ergonomic and well-documented

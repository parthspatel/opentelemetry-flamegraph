# High-Level Architecture

## System Overview

```
┌─────────────────────────────────────────────────────────────────┐
│                         otel-flame                              │
│                                                                 │
│  ┌──────────┐    ┌──────────┐    ┌───────────┐    ┌──────────┐ │
│  │  Ingest   │───▶│  Model   │───▶│ Transform │───▶│  Render  │ │
│  │  Layer    │    │  Layer   │    │  Layer    │    │  Layer   │ │
│  └──────────┘    └──────────┘    └───────────┘    └──────────┘ │
│       ▲                                                │       │
│       │                                                ▼       │
│  ┌──────────┐                                    ┌──────────┐  │
│  │  Source   │                                    │  Output  │  │
│  │ Adapters  │                                    │ Formats  │  │
│  └──────────┘                                    └──────────┘  │
│                                                                 │
│  ┌──────────────────────────────────────────────────────────┐  │
│  │                      CLI Layer                            │  │
│  └──────────────────────────────────────────────────────────┘  │
│                                                                 │
└─────────────────────────────────────────────────────────────────┘
```

## Layer Architecture

### Layer 1: Ingest (Source Adapters)

Responsible for acquiring trace data from various sources.

```
Sources:
  ├── OtlpJsonFileSource     — Read OTLP JSON from file/stdin
  ├── OtlpHttpSource         — Receive OTLP HTTP POST (act as collector)
  ├── JaegerSource            — Fetch from Jaeger Query API
  └── TempoSource             — Fetch from Grafana Tempo API
```

Each source implements:
```rust
pub trait TraceSource {
    async fn fetch_trace(&self, opts: &FetchOptions) -> Result<RawTrace>;
    fn source_type(&self) -> &str;
}
```

### Layer 2: Model (Core Data Types)

The internal representation of trace data, independent of wire format.

```rust
pub struct Trace {
    pub trace_id: TraceId,
    pub spans: Vec<Span>,
    pub resources: HashMap<String, Resource>,
}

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
```

Key operations:
- **Tree construction**: Build parent-child tree from flat span list
- **Validation**: Ensure trace consistency (no cycles, valid times)
- **Filtering**: By service, duration, status, attributes

### Layer 3: Transform (Trace → Flame Graph)

Converts the trace model into renderable flame graph structures.

```
Transform Modes:
  ├── TraceFlameChart    — Time-ordered spans (flamechart mode)
  ├── AggregatedFlame    — Merged identical paths (flamegraph mode)
  └── FoldedStacks       — Export as collapsed format
```

```rust
pub struct FlameFrame {
    pub name: String,
    pub depth: usize,
    pub x_start: f64,      // Normalized 0.0-1.0
    pub width: f64,         // Normalized 0.0-1.0
    pub metadata: FrameMetadata,
    pub children: Vec<FlameFrame>,
}

pub struct FlameGraph {
    pub frames: Vec<FlameFrame>,
    pub total_duration_ns: u64,
    pub max_depth: usize,
    pub title: String,
}
```

### Layer 4: Render (Output Generation)

Produces final output from flame graph structures.

```
Renderers:
  ├── SvgRenderer        — Interactive SVG (Gregg-style)
  ├── HtmlRenderer       — Self-contained HTML with JS
  ├── TerminalRenderer   — ASCII art for CLI
  ├── FoldedExporter     — Brendan Gregg folded format
  └── SpeedscopeExporter — Speedscope JSON format
```

```rust
pub trait Renderer {
    fn render(&self, graph: &FlameGraph, opts: &RenderOptions) -> Result<String>;
    fn content_type(&self) -> &str;
}
```

### Layer 5: CLI

Ties everything together with a user-facing command interface.

```
Commands:
  ├── render   — Transform trace data to flame graph
  ├── fetch    — Retrieve traces from backends
  ├── export   — Convert to interchange formats
  ├── listen   — Run as OTLP HTTP receiver
  └── diff     — Compare two traces
```

## Crate Structure

```
otel-flame/
├── Cargo.toml                 # Workspace root
├── crates/
│   ├── otel-flame-core/       # Model + Transform (no I/O)
│   │   ├── src/
│   │   │   ├── lib.rs
│   │   │   ├── model.rs       # Core data types
│   │   │   ├── tree.rs        # Span tree construction
│   │   │   ├── transform.rs   # Trace → FlameGraph
│   │   │   ├── filter.rs      # Span filtering
│   │   │   └── validate.rs    # Trace validation
│   │   └── Cargo.toml
│   ├── otel-flame-ingest/     # Source adapters
│   │   ├── src/
│   │   │   ├── lib.rs
│   │   │   ├── otlp_json.rs   # OTLP JSON parser
│   │   │   ├── jaeger.rs      # Jaeger API client
│   │   │   └── tempo.rs       # Tempo API client
│   │   └── Cargo.toml
│   ├── otel-flame-render/     # Renderers + exporters
│   │   ├── src/
│   │   │   ├── lib.rs
│   │   │   ├── svg.rs         # SVG renderer
│   │   │   ├── html.rs        # HTML renderer
│   │   │   ├── terminal.rs    # Terminal renderer
│   │   │   ├── folded.rs      # Folded stacks exporter
│   │   │   └── speedscope.rs  # Speedscope exporter
│   │   └── Cargo.toml
│   └── otel-flame-cli/        # CLI binary
│       ├── src/
│       │   ├── main.rs
│       │   └── commands/
│       │       ├── mod.rs
│       │       ├── render.rs
│       │       ├── fetch.rs
│       │       ├── export.rs
│       │       └── listen.rs
│       └── Cargo.toml
└── docs/
    └── design/
```

## Dependency Strategy

| Dependency | Purpose | Crate |
|-----------|---------|-------|
| `serde` + `serde_json` | JSON parsing/serialization | core, ingest |
| `clap` | CLI argument parsing | cli |
| `reqwest` | HTTP client for Jaeger/Tempo | ingest |
| `tokio` | Async runtime | ingest, cli |
| `axum` | OTLP HTTP receiver | cli (listen command) |
| `svg` | SVG generation | render |
| `thiserror` | Error types | all |

## Data Flow

```
Input File/API ──▶ TraceSource::fetch_trace()
                         │
                         ▼
                     RawTrace (JSON/protobuf bytes)
                         │
                    parse/deserialize
                         │
                         ▼
                     Trace (internal model)
                         │
                    filter (optional)
                         │
                         ▼
                     Trace (filtered)
                         │
                    transform
                         │
                         ▼
                     FlameGraph
                         │
                    render/export
                         │
                         ▼
                 SVG / HTML / terminal / folded / speedscope
```

## Error Handling Strategy

- Use `thiserror` for library errors, `anyhow` for CLI
- Each layer defines its own error enum
- Errors include context (span_id, trace_id, source info)
- Graceful degradation: skip malformed spans with warnings, don't fail entire trace

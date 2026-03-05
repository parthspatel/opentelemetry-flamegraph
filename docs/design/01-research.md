# Research: Flame Graph Standards, OTel Formats, and Monitoring Ecosystem

## 1. Flame Graph Standards and Formats

### 1.1 Brendan Gregg's Original Flame Graph

The flame graph was invented by Brendan Gregg in 2011. The pipeline is three stages:

1. **Raw profiler output** (perf, DTrace, etc.)
2. **Folded stacks** — a simple text format: `frame1;frame2;frame3 count`
3. **SVG output** — interactive SVGs with embedded JavaScript

Key characteristics:
- **X-axis**: alphabetically sorted (NOT time-ordered) — this is what distinguishes flame graphs from flame charts
- **Y-axis**: stack depth
- **Width**: proportional to sample count / time
- **Interactivity**: hover details, click-to-zoom, regex search (magenta highlighting)
- **Color schemes**: hot, mem, io, java, js, etc.
- **Modes**: normal (flames up), inverted/icicle (flames down), differential, flamechart (time-ordered)

### 1.2 Standard Interchange Formats

| Format | Type | Strengths | Weaknesses |
|--------|------|-----------|------------|
| **Collapsed/Folded Stacks** | Text (`frame;frame count`) | Universal, simple, tiny | No metadata, no timing |
| **pprof** | Protocol Buffer (gzip) | Rich metadata, string table dedup, CPU/mem/mutex profiles | Binary, Google-specific |
| **Speedscope** | JSON with schema | EventedProfile + SampledProfile, 3 views | Larger files |
| **Chrome Trace Event** | JSON timeline | Wide tooling support | Flame *chart*, not flame graph |
| **Firefox Profiler** | JSON (struct-of-arrays) | High performance layout, used by samply | Complex schema |

### 1.3 Modern Flame Graph Viewers

| Viewer | Technology | Key Features |
|--------|-----------|--------------|
| **speedscope** | WebGL | 60fps on 100MB+ profiles, browser-only, 10+ import formats |
| **pprof web** | Go server | flame/graph/top/source views |
| **Jaeger UI** | React | Distributed tracing flame graph for trace spans |
| **Grafana Pyroscope** | React | Flame/table/sandwich views, AI interpretation, trace-profile linking |
| **Firefox Profiler** | Web app | Call tree/flame graph/stack chart views |
| **flame.cat** | Rust/egui/WASM | 10 input formats, 5 visualization modes |

### 1.4 Rendering Technology Comparison

| Technology | Profile Size | Pros | Cons |
|-----------|-------------|------|------|
| **SVG** | Small-medium (<10K elements) | Native DOM, text, interactivity | Slow at scale |
| **Canvas 2D** | Medium-large (10K-50K) | Fast rendering | Manual hit-testing |
| **WebGL** | Massive (100K+) | GPU-accelerated, 60fps | Complex, text rendering hard |
| **Terminal/TUI** | Any | No browser needed, CLI-native | Limited interactivity |

### 1.5 Rust Ecosystem

| Crate | Purpose |
|-------|---------|
| `inferno` | Port of Gregg's toolkit, ~20x faster, library API |
| `cargo-flamegraph` | Built on inferno, cross-platform profiling |
| `fxprof-processed-profile` | Generates Firefox Profiler format |
| `samply` | Rust profiler using Firefox Profiler UI |
| `pprof-rs` | CPU profiler outputting pprof protobuf |
| `tracing-flame` | Generates folded stacks from `tracing` instrumentation |

---

## 2. OpenTelemetry Trace Data Model

### 2.1 OTLP Protocol

- **Transports**: gRPC (port 4317), HTTP (port 4318)
- **Encodings**: Binary protobuf (`application/x-protobuf`), JSON (`application/json`)
- **HTTP endpoint**: `POST /v1/traces`
- **JSON quirks**: trace_id/span_id are hex-encoded strings; enum values are integers; 64-bit ints are decimal strings

### 2.2 Data Hierarchy

```
TracesData
  └── ResourceSpans[]
        ├── Resource (service.name, service.version, ...)
        └── ScopeSpans[]
              ├── InstrumentationScope (library name + version)
              └── Span[]
```

### 2.3 Span Structure

| Field | Type | Notes |
|-------|------|-------|
| `trace_id` | 16 bytes (hex) | Shared by all spans in a trace |
| `span_id` | 8 bytes (hex) | Unique per span |
| `parent_span_id` | bytes | Empty for root spans |
| `name` | string | Required, describes the operation |
| `kind` | enum | UNSPECIFIED(0), INTERNAL(1), SERVER(2), CLIENT(3), PRODUCER(4), CONSUMER(5) |
| `start_time_unix_nano` | fixed64 | Nanosecond UNIX epoch |
| `end_time_unix_nano` | fixed64 | Must be >= start_time |
| `status` | Status | UNSET(0), OK(1), ERROR(2) |
| `attributes` | KeyValue[] | Arbitrary key-value pairs |
| `events` | Event[] | Timestamped annotations |
| `links` | Link[] | Cross-trace references |

Duration is derived: `end_time_unix_nano - start_time_unix_nano`

### 2.4 Parent-Child Relationships

- Root spans have empty `parent_span_id`
- Child spans reference parent via `parent_span_id`
- All spans in a trace share the same `trace_id`
- The tree structure is reconstructed by the consumer

### 2.5 Rust OTel Crates

| Crate | Purpose |
|-------|---------|
| `opentelemetry` | Core API traits |
| `opentelemetry_sdk` | SDK implementation with `SpanData` |
| `opentelemetry-otlp` | OTLP exporter (HTTP default, gRPC optional) |
| `opentelemetry-proto` | Wire format protobuf types |

`SpanData` fields in Rust SDK: `span_context`, `parent_span_id`, `span_kind`, `name`, `start_time`/`end_time` (SystemTime), `attributes`, `events`, `links`, `status`, `instrumentation_scope`

### 2.6 Export Format Status

| Format | Status |
|--------|--------|
| OTLP/gRPC | **Stable**, recommended |
| OTLP/HTTP protobuf | **Stable**, recommended |
| OTLP/HTTP JSON | **Stable**, good for debugging |
| Jaeger native | **Deprecated** — Jaeger now supports OTLP natively |
| Zipkin | Being removed from OTel spec December 2026 |

---

## 3. Production Monitoring Ecosystem

### 3.1 Prometheus

- **Role**: Metrics monitoring (not tracing), but central to the observability ecosystem
- **Data Model**: Dimensional — metric name + labels = time series
- **PromQL**: Query language for dashboards, alerts, ad-hoc queries
- **Remote Write**: HTTP POST protocol for forwarding metrics to external storage
- **Relevance**: Our tool complements Prometheus by providing trace visualization

### 3.2 Grafana Ecosystem

#### Grafana Tempo (Trace Backend)
- Microservices architecture (Distributor, Ingester, Querier, Compactor, Metrics Generator)
- Object storage backend (S3/GCS/Azure), Parquet columnar format
- **TraceQL**: Query language inspired by PromQL/LogQL
- **API**: `GET /api/traces/<traceID>`, tag search, streaming results
- Accepts Jaeger, OTLP, and Zipkin formats

#### Grafana Pyroscope (Continuous Profiling)
- Less than 2-3% CPU overhead for continuous profiling
- **Views**: Flame graph, Top Table, Sandwich (callers/callees), Comparison/Diff
- Links profiling data with trace spans for code-level analysis

#### Grafana Flame Graph Panel Data Format
- **Nested Set Model**: depth-first traversal of call tree
- **Required Fields**: `level` (int), `label` (string), `value` (total), `self` (exclusive)

### 3.3 Trace Backend APIs

| Backend | Protocol | Endpoint | Port |
|---------|----------|----------|------|
| Jaeger v3 | gRPC | `jaeger.api_v3.QueryService` | 16685 |
| Jaeger v3 | HTTP | `/api/v3/*` | 16686 |
| Tempo | HTTP | `GET /api/traces/<traceID>` | configurable |
| Zipkin | HTTP | `GET /trace/{traceId}` | 9411 |
| AWS X-Ray | AWS API | `GetTraceSummaries` + `BatchGetTraces` | N/A |

### 3.4 Continuous Profiling vs Trace Flame Graphs

- **Tracing** tells you *what* is slow (service/span level)
- **Profiling** tells you *why* (code/function level)
- **Span Profiling** bridges both — correlates profiles with trace spans
- Profiling flame graphs: x-axis = sample population, width = CPU time, sorted alphabetically
- Trace flame graphs: x-axis = wall-clock time, width = span duration, sorted by start time

### 3.5 OTel Collector Integration Patterns

- **Fan-Out**: `fanoutconsumer` sends copies to multiple exporters independently
- **Multiple Exporters**: Same pipeline lists multiple, using `type/name` syntax (`otlp/1`, `otlp/2`)
- **Routing**: Conditional fan-out based on attributes (e.g., `service.namespace`)
- **Resilience**: Independent queue and retry with backpressure per exporter

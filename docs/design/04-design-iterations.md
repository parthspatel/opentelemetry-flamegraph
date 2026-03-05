# Deep Recursive Design Analysis — 5 Iterations

## Iteration 1: Crate Structure — Monolith vs Workspace

### Option A: Single Crate
- **Pros**: Simpler build, single dependency tree, easier to get started
- **Cons**: Can't use library without CLI deps, longer compile times, harder to test in isolation

### Option B: Workspace with 4 Crates (core/ingest/render/cli)
- **Pros**: Clean separation of concerns, library users only pull what they need, parallel compilation
- **Cons**: More boilerplate, cross-crate dependency management, version coordination

### Option C: Workspace with 2 Crates (lib/cli)
- **Pros**: Balance of simplicity and separation, library is one import
- **Cons**: Library still pulls render + ingest deps even if user only needs one

### Decision: **Option C — 2 crates (lib + cli)**

**Rationale**: For a v1, the 4-crate workspace is premature. The 2-crate split gives us the critical separation (library vs binary) without boilerplate. Internal modules within the lib crate provide logical separation. We can split further if/when the crate grows.

**Revised structure**:
```
otel-flame/
├── Cargo.toml          # Workspace
├── otel-flame/         # Library crate
│   ├── Cargo.toml
│   └── src/
│       ├── lib.rs
│       ├── model.rs
│       ├── tree.rs
│       ├── transform.rs
│       ├── filter.rs
│       ├── ingest/
│       │   ├── mod.rs
│       │   └── otlp_json.rs
│       └── render/
│           ├── mod.rs
│           ├── svg.rs
│           ├── html.rs
│           ├── terminal.rs
│           ├── folded.rs
│           └── speedscope.rs
├── otel-flame-cli/     # Binary crate
│   ├── Cargo.toml
│   └── src/
│       └── main.rs
└── docs/
```

---

## Iteration 2: OTLP JSON Parsing Strategy

### Option A: Use `opentelemetry-proto` crate
- **Pros**: Official types, guaranteed compatibility, protobuf support
- **Cons**: Heavy dependency tree (tonic, prost), ties us to OTel SDK version, complex types

### Option B: Hand-written serde types
- **Pros**: Lightweight, exact fields we need, no unnecessary deps, full control
- **Cons**: Must maintain compatibility ourselves, could miss edge cases

### Option C: Use `serde_json::Value` and extract dynamically
- **Pros**: Zero-boilerplate, handles any JSON shape
- **Cons**: No type safety, runtime errors, poor performance, terrible DX

### Option D: Hand-written serde types with comprehensive test fixtures
- **Pros**: Lightweight like B, but validated against real OTLP exports, catches edge cases
- **Cons**: Upfront test fixture work

### Decision: **Option D — Hand-written serde types with real fixtures**

**Rationale**: The `opentelemetry-proto` crate brings in gRPC/protobuf deps we don't need for JSON parsing. Hand-written types let us map exactly to our internal model. Real OTLP JSON fixtures (from OTel Collector exports) validate correctness. We support both camelCase (JSON) and snake_case (proto) field names via serde aliases.

**Key types**:
```rust
#[derive(Deserialize)]
pub struct OtlpTracesData {
    #[serde(alias = "resourceSpans")]
    pub resource_spans: Vec<OtlpResourceSpans>,
}

#[derive(Deserialize)]
pub struct OtlpSpan {
    #[serde(alias = "traceId")]
    pub trace_id: String,
    #[serde(alias = "spanId")]
    pub span_id: String,
    #[serde(alias = "parentSpanId", default)]
    pub parent_span_id: Option<String>,
    pub name: String,
    pub kind: Option<u32>,
    #[serde(alias = "startTimeUnixNano")]
    pub start_time_unix_nano: StringOrNumber,
    #[serde(alias = "endTimeUnixNano")]
    pub end_time_unix_nano: StringOrNumber,
    // ...
}
```

---

## Iteration 3: Trace-to-FlameGraph Transform Design

### The core question: How do we map OTel spans to flame graph frames?

### Option A: Direct span tree → frame tree (1:1 mapping)
Each span becomes a frame. Parent-child relationships become frame nesting.
- **Pros**: Simple, preserves trace structure exactly
- **Cons**: Not a true "flame graph" (it's a flame *chart*), no merging of identical operations

### Option B: Aggregate by span name path
Merge spans with identical ancestry paths (like `service-a/GET /api → service-b/query_db`).
Width = sum of durations.
- **Pros**: True Gregg-style flame graph, reveals hot paths
- **Cons**: Loses temporal ordering, can't see parallelism

### Option C: Support both modes via enum
```rust
pub enum TransformMode {
    FlameChart,      // Time-ordered, shows parallelism
    FlameGraph,      // Aggregated, shows hot paths
}
```
- **Pros**: User chooses what they need
- **Cons**: More code, more tests

### Decision: **Option C — Both modes**

**Rationale**: These serve fundamentally different analysis needs. A flame *chart* (time-ordered) helps debug a specific request. A flame *graph* (aggregated) helps find systemic hotspots across many requests. Both are essential.

**Implementation approach**:

For FlameChart:
1. Build span tree from parent-child relationships
2. X-axis position = `(span.start_time - trace.start_time) / trace.duration`
3. Width = `span.duration / trace.duration`
4. Depth = tree depth

For FlameGraph:
1. Build span tree
2. For each root, walk the tree and create path strings: `root_name;child_name;grandchild_name`
3. Sum durations for identical paths
4. Sort alphabetically (Gregg convention)
5. Compute normalized x positions and widths

---

## Iteration 4: SVG Rendering Approach

### Option A: Use the `svg` crate
- **Pros**: Type-safe SVG construction, no string templating bugs
- **Cons**: Another dependency, may not support all SVG features we need

### Option B: Use `inferno` crate's rendering
- **Pros**: Battle-tested, Gregg-compatible output, handles all edge cases
- **Cons**: Designed for CPU profiles not OTel traces, may not fit our data model

### Option C: Hand-roll SVG with string formatting
- **Pros**: Zero deps, full control, can match Gregg's output exactly
- **Cons**: String manipulation bugs, escaping issues, harder to maintain

### Option D: Template-based SVG generation
Use a minimal template approach with structured builders.
- **Pros**: Clean separation of layout logic and SVG output, testable
- **Cons**: Custom code to maintain

### Decision: **Option D — Template-based with structured builders**

**Rationale**: The `svg` crate adds dependency for minimal gain. `inferno` is designed for profiling data, not traces. Hand-rolled strings are bug-prone. A structured builder gives us type safety without external deps:

```rust
pub struct SvgRenderer {
    pub width: u32,
    pub height_per_frame: u32,
    pub font_size: u32,
    pub color_scheme: ColorScheme,
}

impl SvgRenderer {
    fn render_frame(&self, frame: &FlameFrame, y: f64) -> String {
        // Build rect + text with proper escaping
    }

    fn render_header(&self, graph: &FlameGraph) -> String { ... }
    fn render_script(&self) -> String { ... }  // Zoom/search JS
    fn render_footer(&self) -> String { ... }
}
```

**Color scheme**:
- Default: color by service name (consistent hashing → warm palette)
- Error spans: red tones
- Status OK: green tones
- Duration outliers: highlighted

---

## Iteration 5: Error Handling and Edge Cases

### Problem: Real-world OTLP data is messy

Edge cases discovered through research:
1. **Orphan spans**: `parent_span_id` references a span not in the trace
2. **Clock skew**: child span starts before parent
3. **Missing timestamps**: `start_time_unix_nano = 0`
4. **Duplicate span IDs**: multiple spans with same ID
5. **Enormous traces**: 100K+ spans
6. **Empty traces**: zero spans after filtering
7. **Cross-trace links**: spans linking to other traces
8. **String vs number timestamps**: OTLP JSON encodes u64 as strings

### Option A: Strict validation — reject malformed traces
- **Pros**: Guarantees clean data for rendering
- **Cons**: Users can't visualize partially valid traces

### Option B: Lenient parsing — skip bad spans, warn
- **Pros**: Always produces output, real-world friendly
- **Cons**: Output might be misleading

### Option C: Validation with repair — fix what we can, warn about rest
- **Pros**: Best of both worlds
- **Cons**: More complex logic

### Decision: **Option C — Validate and repair**

**Repair strategies**:

| Issue | Repair | Warning |
|-------|--------|---------|
| Orphan spans | Attach to synthetic root | "N orphan spans attached to root" |
| Clock skew | Clamp child to parent bounds | "Span X adjusted for clock skew" |
| Missing timestamps | Exclude from rendering | "Span X excluded: no timing data" |
| Duplicate span IDs | Keep first, skip duplicates | "Duplicate span ID: X" |
| String timestamps | Parse as u64 | (silent, expected) |
| Empty trace | Render empty state | "No spans to render" |

**Warning infrastructure**:
```rust
pub struct ParseWarnings {
    pub warnings: Vec<Warning>,
}

pub struct Warning {
    pub kind: WarningKind,
    pub message: String,
    pub span_id: Option<String>,
}

pub enum WarningKind {
    OrphanSpan,
    ClockSkew,
    MissingTimestamp,
    DuplicateSpanId,
    UnknownAttribute,
}
```

---

## Summary of Decisions

| Decision | Choice | Rationale |
|----------|--------|-----------|
| Crate structure | 2 crates (lib + cli) | Simplicity for v1, split later if needed |
| OTLP parsing | Hand-written serde + test fixtures | Lightweight, validated, no heavy deps |
| Transform | Both FlameChart + FlameGraph modes | Serve different analysis needs |
| SVG rendering | Template-based builder | Type-safe, zero deps, full control |
| Error handling | Validate and repair with warnings | Real-world friendly, always produces output |

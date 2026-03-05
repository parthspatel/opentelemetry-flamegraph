use clap::{Parser, Subcommand, ValueEnum};
use otel_flame::ingest::otlp_json;
use otel_flame::render::folded::FoldedExporter;
use otel_flame::render::html::HtmlRenderer;
use otel_flame::render::speedscope::SpeedscopeExporter;
use otel_flame::render::svg::SvgRenderer;
use otel_flame::render::terminal::TerminalRenderer;
use otel_flame::render::{OutputFormat, RenderOptions, Renderer, ColorScheme};
use otel_flame::transform::{FlameGraph, TransformMode};
use otel_flame::filter::SpanFilter;
use std::io::Read;
use std::path::PathBuf;

#[derive(Parser)]
#[command(name = "otel-flame")]
#[command(about = "Convert OpenTelemetry traces into flame graph visualizations")]
#[command(version)]
struct Cli {
    #[command(subcommand)]
    command: Commands,
}

#[derive(Subcommand)]
enum Commands {
    /// Render an OTLP JSON trace file as a flame graph
    Render {
        /// Input file (use - for stdin)
        input: String,

        /// Output file path
        #[arg(short, long)]
        output: Option<PathBuf>,

        /// Output format (auto-detected from file extension if not specified)
        #[arg(short, long)]
        format: Option<FormatArg>,

        /// Visualization mode
        #[arg(short, long, default_value = "chart")]
        mode: ModeArg,

        /// Color scheme
        #[arg(short, long, default_value = "service")]
        color: ColorArg,

        /// Width in pixels
        #[arg(short, long, default_value = "1200")]
        width: u32,

        /// Custom title
        #[arg(long)]
        title: Option<String>,

        /// Filter by service name
        #[arg(long)]
        service: Option<String>,

        /// Filter by minimum duration in milliseconds
        #[arg(long)]
        min_duration: Option<f64>,

        /// Filter by name substring
        #[arg(long)]
        name_contains: Option<String>,
    },

    /// Export trace data to an interchange format
    Export {
        /// Export format
        #[arg(value_enum)]
        format: ExportFormatArg,

        /// Input OTLP JSON file
        input: String,

        /// Output file (stdout if not specified)
        #[arg(short, long)]
        output: Option<PathBuf>,
    },
}

#[derive(Clone, ValueEnum)]
enum FormatArg {
    Svg,
    Html,
    Terminal,
}

#[derive(Clone, ValueEnum)]
enum ModeArg {
    Chart,
    Graph,
}

#[derive(Clone, ValueEnum)]
enum ColorArg {
    Service,
    Status,
    Kind,
    Hot,
}

#[derive(Clone, ValueEnum)]
enum ExportFormatArg {
    Folded,
    Speedscope,
}

fn read_input(input: &str) -> Result<String, Box<dyn std::error::Error>> {
    if input == "-" {
        let mut buf = String::new();
        std::io::stdin().read_to_string(&mut buf)?;
        Ok(buf)
    } else {
        Ok(std::fs::read_to_string(input)?)
    }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let cli = Cli::parse();

    match cli.command {
        Commands::Render {
            input,
            output,
            format,
            mode,
            color,
            width,
            title,
            service,
            min_duration,
            name_contains,
        } => {
            let json = read_input(&input)?;
            let (mut trace, parse_warnings) = otlp_json::parse_single_trace(&json)?;

            // Print parse warnings
            for w in &parse_warnings.warnings {
                eprintln!("warning: {}", w.message);
            }

            // Apply filters
            let mut filter = SpanFilter::new();
            if let Some(svc) = service {
                filter = filter.with_service(svc);
            }
            if let Some(dur) = min_duration {
                filter = filter.with_min_duration_ms(dur);
            }
            if let Some(name) = name_contains {
                filter = filter.with_name_contains(name);
            }
            trace = filter.apply(&trace);

            let transform_mode = match mode {
                ModeArg::Chart => TransformMode::FlameChart,
                ModeArg::Graph => TransformMode::FlameGraph,
            };

            let (flame_graph, transform_warnings) =
                FlameGraph::from_trace(&trace, transform_mode);
            for w in &transform_warnings.warnings {
                eprintln!("warning: {}", w.message);
            }

            let color_scheme = match color {
                ColorArg::Service => ColorScheme::ByService,
                ColorArg::Status => ColorScheme::ByStatus,
                ColorArg::Kind => ColorScheme::ByKind,
                ColorArg::Hot => ColorScheme::Hot,
            };

            let render_opts = RenderOptions {
                width,
                title,
                color_scheme,
                ..Default::default()
            };

            // Determine output format
            let output_format = if let Some(fmt) = format {
                match fmt {
                    FormatArg::Svg => OutputFormat::Svg,
                    FormatArg::Html => OutputFormat::Html,
                    FormatArg::Terminal => OutputFormat::Terminal,
                }
            } else if let Some(ref path) = output {
                path.extension()
                    .and_then(|e| e.to_str())
                    .and_then(OutputFormat::from_extension)
                    .unwrap_or(OutputFormat::Svg)
            } else {
                OutputFormat::Terminal
            };

            let rendered = match output_format {
                OutputFormat::Svg => SvgRenderer::new().render(&flame_graph, &render_opts)?,
                OutputFormat::Html => HtmlRenderer::new().render(&flame_graph, &render_opts)?,
                OutputFormat::Terminal => {
                    TerminalRenderer::new().render(&flame_graph, &render_opts)?
                }
                _ => SvgRenderer::new().render(&flame_graph, &render_opts)?,
            };

            if let Some(path) = output {
                std::fs::write(&path, &rendered)?;
                eprintln!(
                    "Wrote {} ({} frames, depth {}) to {}",
                    output_format.content_type(),
                    flame_graph.frame_count,
                    flame_graph.max_depth,
                    path.display()
                );
            } else {
                println!("{rendered}");
            }
        }

        Commands::Export {
            format,
            input,
            output,
        } => {
            let json = read_input(&input)?;
            let (trace, _) = otlp_json::parse_single_trace(&json)?;
            let (flame_graph, _) = FlameGraph::from_trace(&trace, TransformMode::FlameChart);
            let render_opts = RenderOptions::default();

            let exported = match format {
                ExportFormatArg::Folded => {
                    FoldedExporter::new().render(&flame_graph, &render_opts)?
                }
                ExportFormatArg::Speedscope => {
                    SpeedscopeExporter::new().render(&flame_graph, &render_opts)?
                }
            };

            if let Some(path) = output {
                std::fs::write(&path, &exported)?;
                eprintln!("Exported to {}", path.display());
            } else {
                println!("{exported}");
            }
        }
    }

    Ok(())
}

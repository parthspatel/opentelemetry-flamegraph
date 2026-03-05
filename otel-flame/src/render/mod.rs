pub mod svg;
pub mod html;
pub mod terminal;
pub mod folded;
pub mod speedscope;

use crate::transform::FlameGraph;

/// Output format for rendering.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OutputFormat {
    Svg,
    Html,
    Terminal,
    Folded,
    Speedscope,
}

impl OutputFormat {
    pub fn from_extension(ext: &str) -> Option<Self> {
        match ext {
            "svg" => Some(Self::Svg),
            "html" | "htm" => Some(Self::Html),
            "txt" | "folded" | "collapsed" => Some(Self::Folded),
            "json" | "speedscope" => Some(Self::Speedscope),
            _ => None,
        }
    }

    pub fn content_type(&self) -> &'static str {
        match self {
            Self::Svg => "image/svg+xml",
            Self::Html => "text/html",
            Self::Terminal => "text/plain",
            Self::Folded => "text/plain",
            Self::Speedscope => "application/json",
        }
    }

    pub fn file_extension(&self) -> &'static str {
        match self {
            Self::Svg => "svg",
            Self::Html => "html",
            Self::Terminal => "txt",
            Self::Folded => "folded",
            Self::Speedscope => "json",
        }
    }
}

/// Color scheme for rendering.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ColorScheme {
    /// Color by service name (consistent hash).
    ByService,
    /// Color by span status (green=ok, red=error, yellow=unset).
    ByStatus,
    /// Color by span kind.
    ByKind,
    /// Classic warm palette (Brendan Gregg style).
    Hot,
}

impl Default for ColorScheme {
    fn default() -> Self {
        Self::ByService
    }
}

/// Options for rendering a flame graph.
#[derive(Debug, Clone)]
pub struct RenderOptions {
    /// Width in pixels (SVG/HTML) or columns (terminal).
    pub width: u32,
    /// Height per frame in pixels.
    pub frame_height: u32,
    /// Font size in pixels.
    pub font_size: u32,
    /// Color scheme.
    pub color_scheme: ColorScheme,
    /// Title override (uses auto-generated if None).
    pub title: Option<String>,
    /// Minimum frame width as a fraction (frames narrower than this are hidden).
    pub min_width_fraction: f64,
}

impl Default for RenderOptions {
    fn default() -> Self {
        Self {
            width: 1200,
            frame_height: 18,
            font_size: 12,
            color_scheme: ColorScheme::default(),
            title: None,
            min_width_fraction: 0.001, // 0.1% of total width
        }
    }
}

/// Error type for rendering.
#[derive(Debug, thiserror::Error)]
pub enum RenderError {
    #[error("Empty flame graph — nothing to render")]
    EmptyGraph,
    #[error("Render error: {0}")]
    Other(String),
}

/// Trait for all renderers.
pub trait Renderer {
    fn render(&self, graph: &FlameGraph, opts: &RenderOptions) -> Result<String, RenderError>;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_output_format_from_extension() {
        assert_eq!(OutputFormat::from_extension("svg"), Some(OutputFormat::Svg));
        assert_eq!(OutputFormat::from_extension("html"), Some(OutputFormat::Html));
        assert_eq!(OutputFormat::from_extension("htm"), Some(OutputFormat::Html));
        assert_eq!(OutputFormat::from_extension("txt"), Some(OutputFormat::Folded));
        assert_eq!(OutputFormat::from_extension("folded"), Some(OutputFormat::Folded));
        assert_eq!(OutputFormat::from_extension("json"), Some(OutputFormat::Speedscope));
        assert_eq!(OutputFormat::from_extension("png"), None);
    }

    #[test]
    fn test_output_format_content_type() {
        assert_eq!(OutputFormat::Svg.content_type(), "image/svg+xml");
        assert_eq!(OutputFormat::Html.content_type(), "text/html");
        assert_eq!(OutputFormat::Speedscope.content_type(), "application/json");
    }

    #[test]
    fn test_output_format_file_extension() {
        assert_eq!(OutputFormat::Svg.file_extension(), "svg");
        assert_eq!(OutputFormat::Html.file_extension(), "html");
    }

    #[test]
    fn test_default_render_options() {
        let opts = RenderOptions::default();
        assert_eq!(opts.width, 1200);
        assert_eq!(opts.frame_height, 18);
        assert_eq!(opts.font_size, 12);
        assert_eq!(opts.color_scheme, ColorScheme::ByService);
        assert!(opts.title.is_none());
    }
}

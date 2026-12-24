//! The entry points: [`render`] to a [`Scene`], and [`render_svg`] to an SVG document.

use crate::data::DataSource;
use crate::label_math::LabelMath;
use crate::{codes, expand, interp, layout, lex, parse};
use alloc::string::String;
use alloc::vec::Vec;
use figure_base::{
    BuiltinMetrics, Diagnostic, Limits, Metrics, Origin, Outcome, Output, Scene, Span, SvgOptions,
    to_svg,
};

/// The base text size, in points, of [`Options::default`] and so of [`render_svg`].
pub const FONT_SIZE: f64 = 10.0;

/// The built-in metrics that [`Options::default`] measures with.
static BUILTIN: BuiltinMetrics = BuiltinMetrics;

/// How [`render`] lays a graph out.
pub struct Options<'a> {
    /// The base size of text, in points: the size of tick labels, and of any text that
    /// `size` does not change. It must be finite and above 0.
    pub font_size: f64,
    /// The text measures.
    pub metrics: &'a dyn Metrics,
    /// The hook that typesets `math "…"` strings (spec §3.5), or `None` to set each in
    /// its source text in the `MathItalic` role.
    pub label_math: Option<&'a dyn LabelMath>,
    /// The bounds on the work and the output.
    pub limits: Limits,
    /// Variables assigned before the program's first statement, as `grapsvg -D` gives
    /// them. Each name must be one grap can use and not a keyword, and each value finite.
    pub variables: &'a [(&'a str, f64)],
}

impl Default for Options<'static> {
    /// [`FONT_SIZE`], the built-in metrics (DejaVu), no label hook, the default
    /// [`Limits`] and no variables.
    fn default() -> Self {
        Options {
            font_size: FONT_SIZE,
            metrics: &BUILTIN,
            label_math: None,
            limits: Limits::default(),
            variables: &[],
        }
    }
}

/// A laid-out graph.
#[derive(Clone, Debug, PartialEq)]
pub struct Graph {
    /// The items, 2 units in from each edge of the scene.
    pub scene: Scene,
    /// The scene's width in units (1/96 in), as `scene.width`.
    pub width: f64,
    /// The scene's height in units, as `scene.height`.
    pub height: f64,
    /// Whether an unnamed `copy` read the default data source, so that a caller can
    /// warn of data it supplied that the graph never reads.
    pub used_default_data: bool,
}

/// Runs `source` over `data` and lays the graph out.
///
/// The steps are: the input limit, the font size, the macro expander, the parser, the
/// interpreter, and layout. A graph is drawn in a frame `wid` by `ht` inches, at 96
/// units an inch, with its ranges resolved axis by axis.
///
/// # Errors
///
/// `Err` holds at least one error, and the warnings and notes found before it. When
/// layout fails, its errors come first and the warnings it gave before failing follow,
/// in source order, after the interpreter's. The
/// codes are in [`codes`]. Those that come from the options rather than the source:
///
/// - `limit.input`, alone, for a source longer than `max_input_bytes`, located at
///   `max_input_bytes..len`, before anything else;
/// - `grap.bad-font-size`, for a `font_size` that is not finite and above 0, at 0..0;
/// - `grap.bad-variable`, for a bad name or value in `variables`, at 0..0;
/// - `limit.items`, for a scene of more than `max_items` leaf items, at 0..0, or at the
///   `math "…"` string whose hook's scene takes it over the limit;
/// - with a [`LabelMath`] hook, `grap.bad-math-box` for a box it returns that is not
///   finite or has a negative width or height, located at the `math "…"` string, and
///   the hook's own diagnostics, rebased onto the source.
///
/// Nothing panics on any input.
///
/// # Example
///
/// ```
/// use grap_svg::{NoData, Options, render};
///
/// let graph = render("frame ht 1 wid 2\n1 2\n3 4", &NoData, &Options::default())
///     .unwrap()
///     .value;
/// assert!(graph.width > 192.0 && graph.height > 96.0);
/// ```
pub fn render(source: &str, data: &dyn DataSource, opts: &Options) -> Outcome<Graph> {
    let limits = &opts.limits;
    if source.len() > limits.max_input_bytes as usize {
        return Err(alloc::vec![lex::input_too_large(source, limits)]);
    }
    if !(opts.font_size.is_finite() && opts.font_size > 0.0) {
        return Err(alloc::vec![Diagnostic::error(
            codes::BAD_FONT_SIZE,
            Origin(0),
            Span { start: 0, end: 0 },
            "the font size must be a finite number of points above 0",
        )]);
    }
    let (tokens, charged) = expand::expand_traced(source, limits)
        .0
        .map_err(|d| alloc::vec![d])?;
    let program = parse::parse(tokens, limits).map_err(|d| alloc::vec![d])?;
    let ctx = interp::RunCtx {
        limits: limits.clone(),
        font_size: opts.font_size,
        variables: opts.variables,
        tokens: charged,
    };
    let (model, mut warnings) = interp::run(&program, data, &ctx)?;
    let ctx = layout::Ctx {
        metrics: opts.metrics,
        font_size: opts.font_size,
        limits,
        label_math: opts.label_math,
        source,
    };
    match layout::layout(&model, &ctx) {
        Ok(laid) => {
            warnings.extend(laid.warnings);
            Ok(Output {
                value: Graph {
                    width: laid.scene.width,
                    height: laid.scene.height,
                    scene: laid.scene,
                    used_default_data: model.used_default_data,
                },
                warnings,
            })
        }
        Err(errors) => {
            warnings.extend(errors);
            Err(warnings)
        }
    }
}

/// Renders `source` over `data` under [`Options::default`], and writes it as a
/// standalone SVG document with `svg`'s colours, class, label, precision and fonts.
/// For other options, see [`render_svg_with`], which this calls.
///
/// # Errors
///
/// As [`render_svg_with`].
///
/// # Example
///
/// ```
/// use grap_svg::{NoData, SvgOptions, render_svg};
///
/// let svg = render_svg("frame ht 1 wid 1\n0 0\n1 1", &NoData, &SvgOptions::default())
///     .unwrap()
///     .value;
/// assert!(svg.starts_with("<svg"));
/// ```
pub fn render_svg(source: &str, data: &dyn DataSource, svg: &SvgOptions) -> Outcome<String> {
    render_svg_with(source, data, svg, &Options::default())
}

/// [`render_svg`] under the caller's [`Options`].
///
/// # Errors
///
/// As [`render`], and `limit.output` for a document longer than `max_output_bytes`,
/// located over the whole source, after the warnings.
///
/// # Example
///
/// ```
/// use grap_svg::{Limits, NoData, Options, SvgOptions, render_svg_with};
///
/// let opts = Options {
///     limits: Limits { max_output_bytes: 1, ..Limits::default() },
///     ..Options::default()
/// };
/// let errs = render_svg_with("frame", &NoData, &SvgOptions::default(), &opts).unwrap_err();
/// assert_eq!(errs.last().unwrap().code, grap_svg::codes::LIMIT_OUTPUT);
/// ```
pub fn render_svg_with(
    source: &str,
    data: &dyn DataSource,
    svg: &SvgOptions,
    opts: &Options,
) -> Outcome<String> {
    let out = render(source, data, opts)?;
    let mut warnings: Vec<Diagnostic> = out.warnings;
    let text = to_svg(&out.value.scene, svg);
    if text.len() as u64 > u64::from(opts.limits.max_output_bytes) {
        warnings.push(output_too_large(source));
        return Err(warnings);
    }
    Ok(Output {
        value: text,
        warnings,
    })
}

/// `limit.output`, over the whole of `source`.
fn output_too_large(source: &str) -> Diagnostic {
    Diagnostic::error(
        codes::LIMIT_OUTPUT,
        Origin(0),
        Span {
            start: 0,
            end: source.len().min(u32::MAX as usize) as u32,
        },
        "the output is larger than the output limit",
    )
}

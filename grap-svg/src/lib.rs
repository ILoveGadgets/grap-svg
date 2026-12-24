//! grap-svg: Bentley and Kernighan's grap language, written as SVG.
//!
//! grap draws graphs from data: `frame ht 2 wid 3`, `draw solid`, `next at 1, 2`. The
//! rules are in `docs/specs/grap-svg-spec.md`.
//!
//! [`render`] runs a program over its data and lays the graph out as a [`Scene`], and
//! [`render_svg`] writes that as a standalone SVG document. [`highlight`] classifies a
//! source for editors, the [`data`] types are what the language reads its rows
//! through, and [`codes`] lists the diagnostics.
//!
//! # Example
//!
//! ```
//! use grap_svg::{NoData, SvgOptions, render_svg};
//!
//! let source = "frame ht 1 wid 1.5\nlabel bot \"x\"\ndraw solid\n0 0\n1 1\n2 4\n";
//! let svg = render_svg(source, &NoData, &SvgOptions::default()).unwrap().value;
//! assert!(svg.starts_with("<svg"));
//! ```
//!
//! # Pipeline
//!
//! [`render`] checks `max_input_bytes`, then expands macros (`define`, `copy … thru
//! NAME`, raw data lines; ten standard markers such as `delta` and `box` are defined
//! first, and a `define` of the same name replaces them), parses, runs the program into a model of the frame,
//! coordinate systems, lines, texts and ticks, and lays the model out as a [`Scene`].
//! [`render_svg`] and [`render_svg_with`] write that scene with figure-base's SVG
//! writer.
//!
//! # API
//!
//! - [`Options`]: the base `font_size` in points, the `metrics` text is measured with,
//!   the `label_math` hook, the [`Limits`], and `variables` set before the program runs
//!   (`grapsvg -D`).
//! - [`LabelMath`] and [`MathBox`]: the caller's hook that typesets `math "…"` strings
//!   (spec §3.5). It is given the string's content and its size in points, and returns
//!   a sub-scene with its width, ascent and descent in scene units. The box takes the
//!   text's place: its baseline origin goes where the text would start for its anchor,
//!   and its items, moved there, go in a `Group { class: "math" }` in the group the text
//!   would be in (`labels` for a `label`). Items in the foreground role take the
//!   string's `color`. A box that is not finite or has a negative width or height is
//!   `grap.bad-math-box`, groups nested more than `max_depth` deep are `limit.depth`,
//!   every item of the scene (groups too) counts towards `max_items` (too many is
//!   `limit.items` at the string), and the
//!   hook's diagnostics are rebased from the content onto the grap source.
//! - `math::EqnLabels`, with the `math` feature (off by default): the hook backed by
//!   eqn-svg. `EqnLabels::compile` reads definition files as `grapsvg --defs` does, with
//!   the built-in metrics; `EqnLabels::new` takes compiled definitions, the limits and the
//!   caller's `Metrics`. Without the feature the crate depends on figure-base alone.
//! - [`Graph`]: the [`Scene`], its width and height, and whether an unnamed `copy`
//!   read the default data.
//! - [`DataSource`] and [`Rows`]: the data, as rows of text fields; [`TextRows`] reads
//!   grap's whitespace format and [`NoData`] is none.
//!
//! # Data
//!
//! A field is a value, never source (spec §5.2): substituted for `$n` in a `copy …
//! thru` template it becomes exactly one token, a number if it matches the number
//! grammar (with U+2212 as a minus), a name if it is a word that is not a keyword,
//! and a string otherwise. A data name is only ever a name: never a call, a keyword
//! or a coordinate system. Inside a string `$n` is the field's text, and inside
//! `math "…"` it is left as it is. A string or empty field where a number is needed
//! is an error at the field, [`Location::Data`] for a data source (its `name` `None`
//! for the default one) or the field's span for raw lines in the source.
//!
//! # Limits
//!
//! `max_input_bytes` is checked before lexing. `max_tokens` counts every token the
//! expander emits and every one a `copy` row substitutes. `max_depth` bounds macro,
//! block, expression and `copy` nesting, capped at `Limits::DEPTH_CEILING`, which a
//! 2 MiB stack holds. `max_steps` counts statements, loop iterations and data rows,
//! `max_items` the scene's leaf items (and every item of a [`LabelMath`] hook's scene,
//! its groups included) and `max_output_bytes` the SVG. A NaN or an
//! infinity from any operation is `grap.not-finite`.
//!
//! # Layout
//!
//! A frame `wid` by `ht` inches is `wid * 96` by `ht * 96` units. Each axis of each
//! coordinate system takes its range from `coord`, or else from its data with a 7%
//! margin. Ticks are 0.125 in long, out from the frame, with their labels 0.05 in
//! beyond them and a side's label 0.1 in beyond those. Strokes are 1 unit wide in the
//! foreground colour, and grid lines in the grid colour, unless a line description
//! gives a `color` (a role word such as `series2`, or a quoted CSS colour) or a
//! `thickness` in points; a string's `color` colours its text, and a circle's or a
//! bar's `fill` fills it. A line is clipped where it
//! leaves the frame, and a line's marker outside the frame is not drawn. Text is in the `Text` role,
//! or for `math "…"` the [`LabelMath`] hook's box; with no hook, it is in `MathItalic`,
//! its source text standing in for the mathematics.
//! The scene's box allows each string in the `Text` role 30% more width than measured,
//! away from its anchor (half each side when centred), since that role takes the page's
//! font, which may be wider; the text itself is not moved.
//! Left and right labels are set horizontally, since a [`Scene`] has no rotation, and
//! `aligned` is accepted and ignored. A text `at` a point outside the frame is dropped,
//! with the warning `grap.clipped-text`, unless it is `unclipped`.
//!
//! # Later stages
//!
//! The fuzz targets and the snapshot job are B5.
//!
//! # Untrusted input
//!
//! A source and its data are treated as hostile. No input panics: a failure is a
//! [`Diagnostic`] with a stable [`Code`], and the codes are in [`codes`].
//!
//! # Determinism
//!
//! Equal inputs give equal bytes. The crate uses `Vec` and `BTreeMap` only and no
//! transcendental functions. It is `no_std` with `alloc`, does no I/O and has no global
//! state, and its code is `forbid(unsafe_code)`.
//!
#![deny(missing_docs)]
#![deny(rustdoc::broken_intra_doc_links)]
#![cfg_attr(not(test), no_std)]
#![forbid(unsafe_code)]

extern crate alloc;

/// Makes `cargo test --doc` run the README's example, so that it cannot drift.
#[cfg(doctest)]
#[doc = include_str!("../README.md")]
struct ReadmeDoctests;

#[doc(hidden)]
pub mod ast;
pub mod codes;
mod colour;
pub mod data;
#[doc(hidden)]
pub mod expand;
mod highlight;
mod interp;
mod label_math;
mod layout;
#[doc(hidden)]
pub mod lex;
mod library;
#[cfg(feature = "math")]
pub mod math;
mod model;
#[doc(hidden)]
pub mod parse;
mod render;

/// The layout functions that the property tests reach. Not part of the API.
#[doc(hidden)]
pub mod layout_probe {
    use alloc::string::String;
    use alloc::vec::Vec;

    /// See `layout::ticks::linear_ticks`.
    pub fn linear_ticks(lo: f64, hi: f64) -> Vec<f64> {
        crate::layout::ticks::linear_ticks(lo, hi)
    }

    /// See `layout::ticks::log_ticks`.
    pub fn log_ticks(lo: f64, hi: f64) -> Vec<f64> {
        crate::layout::ticks::log_ticks(lo, hi)
    }

    /// See `layout::range::auto_range`.
    pub fn auto_range(min: f64, max: f64, log: bool) -> Option<(f64, f64)> {
        crate::layout::range::auto_range(min, max, log)
    }

    /// See `layout::ticks::tick_label`.
    pub fn tick_label(format: &str, v: f64) -> Result<String, figure_base::format::FormatError> {
        crate::layout::ticks::tick_label(format, v)
    }
}

pub use data::{DataSource, NoData, Rows, TextRows};
pub use highlight::{TokenClass, highlight};
pub use label_math::{LabelMath, MathBox};
pub use render::{FONT_SIZE, Graph, Options, render, render_svg, render_svg_with};

use alloc::string::String;
use alloc::vec::Vec;

/// figure-base's types that grap-svg's own signatures name, so a caller needs only this
/// crate.
pub use figure_base::{
    Anchor, BuiltinMetrics, Code, ColourMode, ColourRole, Diagnostic, FontMetrics, FontRole,
    FontStacks, Ink, Item, Limits, Location, MathConstants, Metrics, Origin, Outcome, Output,
    Overhang, Paint, Palette, PathOp, Point, Rgb, Scene, Severity, Span, Stroke, SvgOptions,
};

/// Every diagnostic that `source` gives.
///
/// A source longer than `max_input_bytes` gives `limit.input` alone, before anything is
/// lexed. Otherwise it gives every lexical error, reading raw data lines as data where
/// the expander read them (and, past the point where the expander stopped, where
/// [`highlight`] finds them). If there are none, it gives what [`render`] gives with
/// [`NoData`] and the default [`Options`]: its error and the warnings and notes before
/// it, or its warnings and notes.
#[doc(hidden)]
pub fn check(source: &str) -> Vec<Diagnostic> {
    let limits = Limits::default();
    if source.len() > limits.max_input_bytes as usize {
        return alloc::vec![lex::input_too_large(source, &limits)];
    }
    let (_, known) = expand::expand_traced(source, &limits);
    let mut out = Vec::new();
    lex::walk(source, Some(&known), |piece| {
        if let lex::Piece::Lexeme(lexeme, start, end) = piece
            && let Some((code, message)) = lex::lexeme_error(&lexeme)
        {
            out.push(Diagnostic::error(
                code,
                Origin(0),
                lex::span_of(start, end),
                message,
            ));
        }
    });
    if out.is_empty() {
        match render(source, &NoData, &Options::default()) {
            Ok(o) => out.extend(o.warnings),
            Err(all) => out.extend(all),
        }
    }
    out
}

fn run_ctx(limits: Limits, tokens: u32) -> interp::RunCtx<'static> {
    interp::RunCtx {
        limits,
        font_size: FONT_SIZE,
        variables: &[],
        tokens,
    }
}

/// The model that `source` builds over `data` under the default [`Limits`], one item a
/// line, followed by its warnings and notes, for the tests. The form is stable.
///
/// # Errors
///
/// The diagnostics of the first stage that fails: the input limit, the expander, the
/// parser or the run, with any warnings the run gave before its error.
#[doc(hidden)]
pub fn model_debug(source: &str, data: &dyn DataSource) -> Result<String, Vec<Diagnostic>> {
    use core::fmt::Write;
    let limits = Limits::default();
    if source.len() > limits.max_input_bytes as usize {
        return Err(alloc::vec![lex::input_too_large(source, &limits)]);
    }
    let (tokens, charged) = expand::expand_traced(source, &limits)
        .0
        .map_err(|d| alloc::vec![d])?;
    let program = parse::parse(tokens, &limits).map_err(|d| alloc::vec![d])?;
    let (model, warnings) = interp::run(&program, data, &run_ctx(limits, charged))?;
    let mut out = model::debug_form(&model);
    for d in &warnings {
        let severity = match d.severity {
            Severity::Error => "error",
            Severity::Warning => "warning",
            Severity::Note => "note",
        };
        let _ = write!(out, "{severity} {} ", d.code.0);
        match &d.location {
            Location::Source { span, .. } => {
                let _ = write!(out, "{}..{}", span.start, span.end);
            }
            Location::Data { name, row, field } => {
                let _ = write!(out, "data {name:?} {row} {field}");
            }
        }
        let _ = writeln!(out, ": {}", d.message);
    }
    Ok(out)
}

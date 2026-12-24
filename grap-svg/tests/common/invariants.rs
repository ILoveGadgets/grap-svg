//! The invariants every output of the pipeline must keep, shared by the property tests
//! (`tests/properties.rs`) and the fuzz targets, which include this file by `#[path]`.
//! So it names only `grap_svg`, `figure_base` and `std`, and nothing else in
//! `tests/common` (the XML checker is eqn-svg's, included from there by `#[path]`).
//! Each checker returns `Err` with what broke, and none panics on any input.
#![allow(dead_code)]

#[path = "xml.rs"]
mod xml;

pub use xml::check_xml_balanced;

use grap_svg::{
    DataSource, Diagnostic, Item, Location, NoData, Options, Origin, PathOp, Point, Rows, Scene,
    Span, Stroke, SvgOptions, TextRows, TokenClass, highlight, render, render_svg_with,
};
use std::string::{String, ToString};

/// The default data source, over the rows of the text given.
struct Default(TextRows);

impl DataSource for Default {
    fn default(&self) -> Option<&dyn Rows> {
        Some(&self.0)
    }
}

// ---------------------------------------------------------------------------------
// Locations

/// A diagnostic's location in `source`, a grap text at `Origin(0)`: a `Source` one is in
/// range and on char boundaries. A `Data` one names a row and a field that exist only in
/// rows, which this has none of, so it is refused; [`check_render`] checks those. The
/// message has no control character.
pub fn check_located(d: &Diagnostic, source: &str) -> Result<(), String> {
    located(d, source, None)
}

/// [`check_located`], with the default data's `rows` for a `Data` location to be in: its
/// row and field must exist, and it must name no source (`None` is the default one).
pub fn check_located_in(d: &Diagnostic, source: &str, rows: &TextRows) -> Result<(), String> {
    located(d, source, Some(rows))
}

fn located(d: &Diagnostic, source: &str, rows: Option<&TextRows>) -> Result<(), String> {
    if d.message.chars().any(char::is_control) {
        return Err(format!("a control character in the message of {d:?}"));
    }
    match &d.location {
        Location::Source { origin, span } => {
            if *origin != Origin(0) {
                return Err(format!("not in Origin(0): {d:?}"));
            }
            let (s, e) = (span.start as usize, span.end as usize);
            if s > e || e > source.len() {
                return Err(format!(
                    "span out of range of {} bytes: {d:?}",
                    source.len()
                ));
            }
            if !source.is_char_boundary(s) || !source.is_char_boundary(e) {
                return Err(format!("span off a char boundary: {d:?}"));
            }
            Ok(())
        }
        Location::Data { name, row, field } => {
            let Some(rows) = rows else {
                return Err(format!("a data location with no rows to check: {d:?}"));
            };
            if name.is_some() {
                return Err(format!(
                    "a named data source, which there is none of: {d:?}"
                ));
            }
            if *row >= rows.len() {
                return Err(format!("row {row} of {}: {d:?}", rows.len()));
            }
            if *field >= rows.width(*row) {
                return Err(format!("field {field} of {}: {d:?}", rows.width(*row)));
            }
            Ok(())
        }
    }
}

// ---------------------------------------------------------------------------------
// Highlight

/// The spans of `highlight(source)`: not empty, in order, not overlapping, in range and
/// on char boundaries.
pub fn check_highlight(source: &str) -> Result<(), String> {
    check_spans(source, &highlight(source))
}

/// `spans` as `highlight(source)` must give them: not empty, in order, not overlapping,
/// in range and on char boundaries.
pub fn check_spans(source: &str, spans: &[(Span, TokenClass)]) -> Result<(), String> {
    let mut last = 0usize;
    for (span, class) in spans {
        let (s, e) = (span.start as usize, span.end as usize);
        if s >= e || e > source.len() {
            return Err(format!(
                "span {s}..{e} ({class:?}) is empty or out of range"
            ));
        }
        if s < last {
            return Err(format!("span {s}..{e} ({class:?}) starts before {last}"));
        }
        if !source.is_char_boundary(s) || !source.is_char_boundary(e) {
            return Err(format!("span {s}..{e} ({class:?}) is off a char boundary"));
        }
        last = e;
    }
    Ok(())
}

// ---------------------------------------------------------------------------------
// Scenes

fn finite_point(p: &Point) -> bool {
    p.x.is_finite() && p.y.is_finite()
}

fn finite_stroke(s: &Stroke) -> bool {
    s.width.is_finite() && s.dash.iter().flatten().all(|d| d.is_finite())
}

/// The scene's size, and every coordinate, radius, size, stroke width and dash in it
/// (those of a `Group`'s members too, a hook's among them), must be finite.
pub fn check_scene(scene: &Scene) -> Result<(), String> {
    if !(scene.width.is_finite() && scene.height.is_finite() && scene.baseline.is_finite()) {
        return Err(format!("the scene's size is not finite: {scene:?}"));
    }
    if !finite_items(&scene.items) {
        return Err(format!(
            "a coordinate in the scene is not finite: {scene:?}"
        ));
    }
    Ok(())
}

fn finite_items(items: &[Item]) -> bool {
    items.iter().all(|item| match item {
        Item::Group { items, .. } => finite_items(items),
        Item::Line { a, b, stroke } => finite_point(a) && finite_point(b) && finite_stroke(stroke),
        Item::Path { ops, stroke, .. } => {
            stroke.iter().all(finite_stroke)
                && ops.iter().all(|op| match op {
                    PathOp::Move(p) | PathOp::Line(p) => finite_point(p),
                    PathOp::Quad(a, b) => finite_point(a) && finite_point(b),
                    PathOp::Cubic(a, b, c) => finite_point(a) && finite_point(b) && finite_point(c),
                    PathOp::Close => true,
                })
        }
        Item::Circle { c, r, stroke, .. } => {
            finite_point(c) && r.is_finite() && stroke.iter().all(finite_stroke)
        }
        Item::Text { at, size, .. } => finite_point(at) && size.is_finite(),
    })
}

// ---------------------------------------------------------------------------------
// The pipeline

/// Renders `source` over `rows` (grap's whitespace format, as the default data) under
/// `opts` and checks: it is deterministic; every diagnostic is well located, a data one
/// at a row and field of `rows`; the scene is finite; and an `Ok` SVG is balanced XML
/// no longer than `max_output_bytes`, and an `Err` of `render` is one of `render_svg_with`.
pub fn check_render(source: &str, rows: &str, opts: &Options) -> Result<(), String> {
    let data = Default(TextRows::from_whitespace(rows));
    check_render_over(source, &data, Some(&data.0), opts)
}

/// [`check_render`] with no data source at all ([`NoData`]), so that a diagnostic may not
/// be located in data.
pub fn check_render_no_data(source: &str, opts: &Options) -> Result<(), String> {
    check_render_over(source, &NoData, None, opts)
}

/// The checks of [`check_render`], rendering over `data`, with a `Data` location to be
/// in `rows`, or refused when `rows` is `None`, as [`check_render_no_data`] refuses
/// one.
pub fn check_render_over(
    source: &str,
    data: &dyn DataSource,
    rows: Option<&TextRows>,
    opts: &Options,
) -> Result<(), String> {
    let first = render(source, data, opts);
    let diagnostics = match &first {
        Ok(out) => {
            check_scene(&out.value.scene)?;
            &out.warnings
        }
        Err(errors) => {
            if errors.is_empty() {
                return Err("Err with no diagnostic".to_string());
            }
            errors
        }
    };
    for d in diagnostics {
        located(d, source, rows)?;
    }
    // After the scene's check: a NaN is not equal to itself, and is not to be reported as
    // a difference between two runs.
    if first != render(source, data, opts) {
        return Err("render is not deterministic".to_string());
    }

    let svg_opts = SvgOptions::default();
    let svg = render_svg_with(source, data, &svg_opts, opts);
    if svg != render_svg_with(source, data, &svg_opts, opts) {
        return Err("render_svg_with is not deterministic".to_string());
    }
    match (&first, &svg) {
        (Err(_), Ok(_)) => return Err("render failed but render_svg_with did not".to_string()),
        (_, Ok(out)) => {
            if out.value.len() as u64 > u64::from(opts.limits.max_output_bytes) {
                return Err(format!(
                    "the SVG is {} bytes, over its limit",
                    out.value.len()
                ));
            }
            check_xml_balanced(&out.value).map_err(|e| format!("the SVG is not XML: {e}"))?;
            for d in &out.warnings {
                located(d, source, rows)?;
            }
        }
        (_, Err(errors)) => {
            for d in errors {
                located(d, source, rows)?;
            }
        }
    }
    Ok(())
}

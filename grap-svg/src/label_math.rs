//! The hook that typesets `math "…"` strings (spec §3.5), and what layout does with
//! what it returns: checks it, rebases its diagnostics onto the grap source and moves
//! its scene into place.

use crate::codes;
use crate::model::MathAt;
use alloc::borrow::Cow;
use alloc::vec::Vec;
use figure_base::{
    ColourRole, Diagnostic, Item, Location, Origin, Outcome, Paint, PathOp, Point, Scene, Severity,
    Span, Stroke,
};

/// Typesets the content of a `math "…"` string, which is eqn-svg notation, for
/// [`Options::label_math`](crate::Options::label_math).
///
/// grap-svg never parses that content: it hands it to this hook and places the box that
/// comes back exactly where text of the box's extents would go.
pub trait LabelMath {
    /// Lays out `source`, the string's content with its escapes resolved, at `size`
    /// points (the text's size after any `size` modifier).
    ///
    /// The returned [`MathBox`] is in scene units (1/96 in), not points. Its diagnostics
    /// are located by byte spans in `source`, in [`Origin(0)`](Origin); grap-svg rebases
    /// each onto the grap source, widening a span that splits a character to the
    /// characters it touches. One with no span (a [`Location::Data`]), or located in
    /// another origin (a definitions file the hook was given, say), is located at the
    /// whole string. A message should have no control character; grap pictures any it
    /// has, as `figure_base::terminal::field` does (U+2400 to U+2421, U+FFFD for one
    /// from U+0080 to U+009F), one character for one.
    ///
    /// # Errors
    ///
    /// Diagnostics located in `source`, at least one of them an error.
    fn layout(&self, source: &str, size: f64) -> Outcome<MathBox>;
}

/// What a [`LabelMath`] hook returns: a sub-scene and its extents, in scene units.
///
/// The box's origin is the left end of its baseline. The scene's items are drawn
/// relative to it, x to the right and y down, so the box covers x from 0 to `width`
/// and y from `-ascent` to `descent`. Only `scene.items` is used; the scene's own
/// width, height and baseline are not read.
#[derive(Clone, Debug, PartialEq)]
pub struct MathBox {
    /// The items, relative to the box's baseline origin.
    pub scene: Scene,
    /// The advance width, at least 0.
    pub width: f64,
    /// The height above the baseline.
    pub ascent: f64,
    /// The depth below the baseline. `ascent + descent` is at least 0.
    pub descent: f64,
}

/// `grap.bad-math-box` at the whole string.
pub(crate) fn bad_box(at: &MathAt, message: &str) -> Diagnostic {
    Diagnostic::error(codes::BAD_MATH_BOX, Origin(0), at.whole, message)
}

/// Why a hook's box is refused.
#[derive(Debug, PartialEq)]
pub(crate) enum Fault {
    /// A number is not finite, or a width, height, radius, stroke width, dash or text
    /// size is negative, or a dash is empty: `grap.bad-math-box`.
    Bad,
    /// Groups nest more than `max_depth` deep: `limit.depth`.
    TooDeep,
}

/// Checks `b`, and gives the number of items in its scene, every group counted, so that
/// they can be charged before anything is copied.
///
/// The width, ascent and descent must be finite, the width and `ascent + descent` at
/// least 0. Every coordinate in the scene must be finite, and every radius, stroke width,
/// dash entry and text size finite and at least 0, and a dash not empty (it would be an
/// empty `stroke-dasharray`; one of zeros is valid SVG and draws a solid line). Groups
/// may nest at most `max_depth` deep: no group may be inside `max_depth` others.
///
/// The walk keeps its own stack rather than recursing, since the nesting is the
/// hook's to choose. Once a box has passed, its depth is at most `max_depth`, itself at
/// most `Limits::DEPTH_CEILING`, so the recursive helpers that later copy, move,
/// recolour, measure and drop it ([`placed`], `layout::translate`, `layout::extent`)
/// recurse no deeper than that.
pub(crate) fn check_box(b: &MathBox, max_depth: u32) -> Result<u64, Fault> {
    let finite = [b.width, b.ascent, b.descent].iter().all(|v| v.is_finite());
    if !(finite && b.width >= 0.0 && b.ascent + b.descent >= 0.0) {
        return Err(Fault::Bad);
    }
    let size = |v: f64| v.is_finite() && v >= 0.0;
    let pt = |p: &Point| p.x.is_finite() && p.y.is_finite();
    let stroke = |s: &Stroke| {
        size(s.width)
            && s.dash
                .as_ref()
                .is_none_or(|d| !d.is_empty() && d.iter().all(|&v| size(v)))
    };
    let mut count: u64 = 0;
    let mut stack: Vec<(&Item, u32)> = b.scene.items.iter().map(|i| (i, 0)).collect();
    while let Some((item, depth)) = stack.pop() {
        count += 1;
        let ok = match item {
            Item::Group { items, .. } => {
                if depth >= max_depth {
                    return Err(Fault::TooDeep);
                }
                stack.extend(items.iter().map(|i| (i, depth + 1)));
                true
            }
            Item::Line { a, b, stroke: s } => pt(a) && pt(b) && stroke(s),
            Item::Path { ops, stroke: s, .. } => {
                s.as_ref().is_none_or(stroke)
                    && ops.iter().all(|op| match op {
                        PathOp::Move(p) | PathOp::Line(p) => pt(p),
                        PathOp::Quad(a, b) => pt(a) && pt(b),
                        PathOp::Cubic(a, b, c) => pt(a) && pt(b) && pt(c),
                        PathOp::Close => true,
                    })
            }
            Item::Circle {
                c, r, stroke: s, ..
            } => pt(c) && size(*r) && s.as_ref().is_none_or(stroke),
            Item::Text { at, size: sz, .. } => pt(at) && size(*sz),
        };
        if !ok {
            return Err(Fault::Bad);
        }
    }
    Ok(count)
}

/// Drops `items` without recursing, however deep their groups nest: each group is
/// emptied onto a stack of its own before it is dropped.
pub(crate) fn dismantle(items: Vec<Item>) {
    let mut stack = items;
    while let Some(mut item) = stack.pop() {
        if let Item::Group { items, .. } = &mut item {
            stack.append(items);
        }
    }
}

/// `items` moved by `(dx, dy)`, every other field unchanged, except that a paint of the
/// `Foreground` role (of text, a stroke or a fill) becomes `paint`, the string's colour.
pub(crate) fn placed(items: &[Item], dx: f64, dy: f64, paint: Paint) -> Vec<Item> {
    let fg = |p: &mut Paint| {
        if *p == Paint::Role(ColourRole::Foreground) {
            *p = paint;
        }
    };
    let mut out = items.to_vec();
    for item in &mut out {
        crate::layout::translate(item, dx, dy);
        recolour(item, &fg);
    }
    out
}

fn recolour(item: &mut Item, fg: &impl Fn(&mut Paint)) {
    let stroke = |s: &mut Option<Stroke>| {
        if let Some(s) = s {
            fg(&mut s.paint);
        }
    };
    match item {
        Item::Group { items, .. } => items.iter_mut().for_each(|i| recolour(i, fg)),
        Item::Line { stroke: s, .. } => fg(&mut s.paint),
        Item::Path {
            stroke: s, fill, ..
        }
        | Item::Circle {
            stroke: s, fill, ..
        } => {
            stroke(s);
            if let Some(f) = fill {
                fg(f);
            }
        }
        Item::Text { paint, .. } => fg(paint),
    }
}

/// `d`, a diagnostic the hook gave for `text`, located in the grap source instead.
///
/// A span in `text` (one in `Origin(0)`) maps through the escape map of the string
/// literal at `at.literal`: each content byte maps to its source bytes, an escape's one
/// byte to the escape's two, and the result is widened to char boundaries of `source`.
/// A span in another origin (an eqn definitions file, say), a span past the end of
/// `text`, a diagnostic with no span, and a literal whose source is not what `text`
/// decodes from (a `math` format filled in by a tick value, say) are located at the
/// whole string. The code and severity are kept, and the message too, with each control
/// character replaced by its picture as `figure_base::terminal::field` does (U+2400 to
/// U+2421, and U+FFFD for one from U+0080 to U+009F), since a message has none.
pub(crate) fn rebase(mut d: Diagnostic, source: &str, text: &str, at: &MathAt) -> Diagnostic {
    if let Cow::Owned(clean) = figure_base::terminal::field(&d.message) {
        d.message = clean;
    }
    let span = match &d.location {
        Location::Source {
            origin: Origin(0),
            span,
        } => map_span(*span, source, text, at.literal),
        Location::Source { .. } | Location::Data { .. } => None,
    };
    d.location = Location::Source {
        origin: Origin(0),
        span: span.unwrap_or(at.whole),
    };
    d
}

fn map_span(span: Span, source: &str, text: &str, literal: Span) -> Option<Span> {
    let (s, e) = (span.start as usize, span.end as usize);
    if s > e || e > text.len() {
        return None;
    }
    let raw = source.get(literal.start as usize..literal.end as usize)?;
    let inner = raw.strip_prefix('"')?.strip_suffix('"')?;
    let (decoded, map) = escape_map(inner);
    if decoded != text.as_bytes() {
        return None;
    }
    let base = literal.start as usize + 1;
    // A hook may split a character: widen to the boundaries around it. `inner` is a
    // `str`, so its ends are boundaries and both loops stop inside it.
    let mut start = map.get(s).map_or(inner.len(), |m| m.0);
    while !inner.is_char_boundary(start) {
        start -= 1;
    }
    let mut end = if e == s { start } else { map[e - 1].1 };
    while !inner.is_char_boundary(end) {
        end += 1;
    }
    Some(Span {
        start: u32::try_from(base + start).ok()?,
        end: u32::try_from(base + end).ok()?,
    })
}

/// The content of a string literal's inside, as `lex` decodes it, and for each content
/// byte the range of `inner` it came from.
fn escape_map(inner: &str) -> (Vec<u8>, Vec<(usize, usize)>) {
    let b = inner.as_bytes();
    let (mut out, mut map) = (Vec::with_capacity(b.len()), Vec::with_capacity(b.len()));
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'\\' && matches!(b.get(i + 1), Some(b'"' | b'\\')) {
            out.push(b[i + 1]);
            map.push((i, i + 2));
            i += 2;
        } else {
            out.push(b[i]);
            map.push((i, i + 1));
            i += 1;
        }
    }
    (out, map)
}

/// The hook's errors and warnings for `text`, rebased, with a `grap.bad-math-box` added
/// if it gave none of severity error, so that an `Err` always holds one.
pub(crate) fn rebase_all(
    diags: Vec<Diagnostic>,
    source: &str,
    text: &str,
    at: &MathAt,
) -> Vec<Diagnostic> {
    let mut out: Vec<Diagnostic> = diags
        .into_iter()
        .map(|d| rebase(d, source, text, at))
        .collect();
    if !out.iter().any(|d| d.severity == Severity::Error) {
        out.push(bad_box(at, "the label hook failed without giving an error"));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spans_map_through_escapes() {
        let src = r#"math "a\"b\\c""#;
        let text = "a\"b\\c";
        let lit = Span { start: 5, end: 14 };
        let m = |s, e| map_span(Span { start: s, end: e }, src, text, lit);
        assert_eq!(m(0, 1), Some(Span { start: 6, end: 7 }));
        assert_eq!(m(1, 2), Some(Span { start: 7, end: 9 }));
        assert_eq!(m(2, 3), Some(Span { start: 9, end: 10 }));
        assert_eq!(m(3, 5), Some(Span { start: 10, end: 13 }));
        assert_eq!(m(5, 5), Some(Span { start: 13, end: 13 }));
        assert_eq!(m(4, 6), None);
        assert_eq!(map_span(Span { start: 0, end: 1 }, src, "zz", lit), None);
    }

    #[test]
    fn spans_widen_to_char_boundaries() {
        // θ is bytes 6..8 and é 8..10 of the source.
        let src = "math \"θé\"";
        let lit = Span { start: 5, end: 11 };
        let m = |s, e| map_span(Span { start: s, end: e }, src, "θé", lit);
        assert_eq!(m(1, 1), Some(Span { start: 6, end: 6 }));
        assert_eq!(m(1, 3), Some(Span { start: 6, end: 10 }));
        assert_eq!(m(0, 2), Some(Span { start: 6, end: 8 }));
        assert_eq!(m(3, 3), Some(Span { start: 8, end: 8 }));
    }

    #[test]
    fn a_lone_backslash_is_one_byte() {
        let (d, m) = escape_map(r"a\b");
        assert_eq!(d, b"a\\b");
        assert_eq!(m, [(0, 1), (1, 2), (2, 3)]);
    }
}

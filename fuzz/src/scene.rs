//! `Scene` items built from bytes by `arbitrary`, by hand, since figure-base has no
//! `arbitrary` feature: any `f64` (NaN and the infinities too), any text, and groups
//! nested up to a depth and named from a list of classes. `figure_svg` builds its
//! scenes with this, and `grap_hook` its fake hook's.

use arbitrary::{Result, Unstructured};
use figure_base::{Anchor, ColourRole, FontRole, Item, Paint, PathOp, Point, Stroke};

/// A point of any two `f64`s.
pub fn point(u: &mut Unstructured) -> Result<Point> {
    Ok(Point {
        x: u.arbitrary()?,
        y: u.arbitrary()?,
    })
}

/// A role, a series of any number, or any RGB.
pub fn paint(u: &mut Unstructured) -> Result<Paint> {
    Ok(match u.int_in_range(0..=5)? {
        0 => Paint::Role(ColourRole::Foreground),
        1 => Paint::Role(ColourRole::Background),
        2 => Paint::Role(ColourRole::Grid),
        3 => Paint::Role(ColourRole::Muted),
        4 => Paint::Role(ColourRole::Series(u.arbitrary()?)),
        _ => Paint::Rgb(u.arbitrary()?, u.arbitrary()?, u.arbitrary()?),
    })
}

/// A stroke of any width and dash.
pub fn stroke(u: &mut Unstructured) -> Result<Stroke> {
    Ok(Stroke {
        paint: paint(u)?,
        width: u.arbitrary()?,
        dash: u.arbitrary()?,
    })
}

/// `Some` of what `f` builds, or `None`, by a `bool`.
pub fn option<T>(
    u: &mut Unstructured,
    f: impl FnOnce(&mut Unstructured) -> Result<T>,
) -> Result<Option<T>> {
    Ok(if u.arbitrary()? { Some(f(u)?) } else { None })
}

/// Any path operation.
pub fn path_op(u: &mut Unstructured) -> Result<PathOp> {
    Ok(match u.int_in_range(0..=4)? {
        0 => PathOp::Move(point(u)?),
        1 => PathOp::Line(point(u)?),
        2 => PathOp::Quad(point(u)?, point(u)?),
        3 => PathOp::Cubic(point(u)?, point(u)?, point(u)?),
        _ => PathOp::Close,
    })
}

/// How items are built: the classes a group may have, and how deep groups may nest.
pub struct Gen {
    /// A group's class is one of these.
    pub classes: &'static [&'static str],
    /// No group is built inside this many others.
    pub max_depth: u32,
}

impl Gen {
    /// One item, `depth` groups deep: a line, a path, a circle, a text, or, while
    /// `depth` is under `max_depth`, a group.
    pub fn item(&self, u: &mut Unstructured, depth: u32) -> Result<Item> {
        let kinds = if depth < self.max_depth { 4 } else { 3 };
        Ok(match u.int_in_range(0..=kinds)? {
            0 => Item::Line {
                a: point(u)?,
                b: point(u)?,
                stroke: stroke(u)?,
            },
            1 => Item::Path {
                ops: {
                    let n = u.int_in_range(0..=16)?;
                    (0..n).map(|_| path_op(u)).collect::<Result<_>>()?
                },
                stroke: option(u, stroke)?,
                fill: option(u, paint)?,
            },
            2 => Item::Circle {
                c: point(u)?,
                r: u.arbitrary()?,
                stroke: option(u, stroke)?,
                fill: option(u, paint)?,
            },
            3 => Item::Text {
                at: point(u)?,
                text: u.arbitrary()?,
                role: *u.choose(&[
                    FontRole::MathItalic,
                    FontRole::MathUpright,
                    FontRole::MathSymbol,
                    FontRole::MathBold,
                    FontRole::Mono,
                    FontRole::Text,
                ])?,
                size: u.arbitrary()?,
                anchor: *u.choose(&[Anchor::Start, Anchor::Middle, Anchor::End])?,
                paint: paint(u)?,
            },
            _ => Item::Group {
                class: u.choose(self.classes)?,
                items: self.items(u, depth + 1)?,
            },
        })
    }

    /// Up to eight items, `depth` groups deep.
    pub fn items(&self, u: &mut Unstructured, depth: u32) -> Result<Vec<Item>> {
        let n = u.int_in_range(0..=8)?;
        (0..n).map(|_| self.item(u, depth)).collect()
    }
}

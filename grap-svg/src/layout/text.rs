//! Text: where the lines of a string go, and how much room they take.
//!
//! A text is set in role `Text`, or `MathItalic` for `math "…"`, which is the
//! source-text fallback of spec §3.5. Its size in units is its size in points times
//! 96/72. Its width is `advance * size` and its height `(ascent + descent) * size`,
//! from the metrics of its role.
//!
//! A `math "…"` string that a [`LabelMath`](crate::LabelMath) hook typeset is its
//! [`MathBox`] instead: a `Group { class: "math" }` of the box's items, its width the
//! box's and its height the box's ascent and descent, placed where the text would start
//! for its anchor.

use crate::ast::Just;
use crate::label_math::{self, MathBox};
use crate::model::TextSpec;
use alloc::rc::Rc;
use alloc::vec::Vec;
use figure_base::{Anchor, FontRole, Item, Metrics, Point};

/// Scene units per point.
const UNITS_PER_PT: f64 = 96.0 / 72.0;

/// Where a block of lines sits vertically.
#[derive(Clone, Copy, Debug)]
pub(crate) enum VAlign {
    /// The block is centred on this y.
    Centre(f64),
    /// The block's bottom, the last line's descent, is at this y.
    BottomAt(f64),
    /// The block's top, the first line's ascent, is at this y.
    TopAt(f64),
}

/// The box that some items cover: left, top, right, bottom.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Extent {
    pub(crate) min_x: f64,
    pub(crate) min_y: f64,
    pub(crate) max_x: f64,
    pub(crate) max_y: f64,
}

impl Extent {
    pub(crate) fn union(self, o: Extent) -> Extent {
        Extent {
            min_x: self.min_x.min(o.min_x),
            min_y: self.min_y.min(o.min_y),
            max_x: self.max_x.max(o.max_x),
            max_y: self.max_y.max(o.max_y),
        }
    }
}

/// A text block's items and the box they cover, if any line has characters.
pub(crate) struct Block {
    pub(crate) items: Vec<Item>,
    /// The box of each item, as `items`: a text's by [`text_extent`], a math group's
    /// its [`MathBox`]'s.
    pub(crate) boxes: Vec<Extent>,
    /// Layout measures each item with its slack instead; the unit tests read this.
    #[cfg(test)]
    pub(crate) extent: Option<Extent>,
}

pub(crate) fn role(t: &TextSpec) -> FontRole {
    if t.math {
        FontRole::MathItalic
    } else {
        FontRole::Text
    }
}

/// The size of `t` in scene units.
pub(crate) fn size(t: &TextSpec) -> f64 {
    t.size_pt * UNITS_PER_PT
}

/// The anchor that a line's own justification gives.
pub(crate) fn own_anchor(t: &TextSpec) -> Anchor {
    match t.just {
        Some(Just::Ljust) => Anchor::Start,
        Some(Just::Rjust) => Anchor::End,
        _ => Anchor::Middle,
    }
}

/// Lays out `lines` stacked, each `(ascent + descent) * size` below the one before,
/// the block placed by `valign`, every line anchored at `x` by `anchor` or else by its
/// own justification. A line with a box in `math` (as `lines`, `None` for text) takes
/// the box's ascent and descent instead. A line whose `keep` is false takes its room
/// but is not drawn, nor is a line with no characters or a box with no items.
pub(crate) fn block(
    metrics: &dyn Metrics,
    lines: &[TextSpec],
    math: &[Option<Rc<MathBox>>],
    x: f64,
    valign: VAlign,
    anchor: Option<Anchor>,
    keep: impl Fn(&TextSpec) -> bool,
) -> Block {
    let math_of = |i: usize| math.get(i).and_then(|b| b.as_deref());
    let pitch = |i: usize, t: &TextSpec| match math_of(i) {
        Some(b) => b.ascent + b.descent,
        None => {
            let f = metrics.font(role(t));
            (f.ascent + f.descent) * size(t)
        }
    };
    let total: f64 = lines.iter().enumerate().map(|(i, t)| pitch(i, t)).sum();
    let mut top = match valign {
        VAlign::Centre(y) => y - total / 2.0,
        VAlign::BottomAt(y) => y - total,
        VAlign::TopAt(y) => y,
    };
    let mut items = Vec::new();
    let mut boxes = Vec::new();
    let mut extent: Option<Extent> = None;
    for (i, t) in lines.iter().enumerate() {
        let anchor = anchor.unwrap_or_else(|| own_anchor(t));
        if let Some(b) = math_of(i) {
            let baseline = top + b.ascent;
            top += pitch(i, t);
            if !keep(t) || b.scene.items.is_empty() {
                continue;
            }
            let x0 = match anchor {
                Anchor::Start => x,
                Anchor::Middle => x - b.width / 2.0,
                Anchor::End => x - b.width,
            };
            let e = Extent {
                min_x: x0,
                min_y: baseline - b.ascent,
                max_x: x0 + b.width,
                max_y: baseline + b.descent,
            };
            extent = Some(extent.map_or(e, |x| x.union(e)));
            items.push(Item::Group {
                class: "math",
                items: label_math::placed(&b.scene.items, x0, baseline, t.paint),
            });
            boxes.push(e);
            continue;
        }
        let f = metrics.font(role(t));
        let s = size(t);
        let baseline = top + f.ascent * s;
        top += pitch(i, t);
        if !keep(t) || t.text.is_empty() {
            continue;
        }
        let item = Item::Text {
            at: Point { x, y: baseline },
            text: t.text.clone(),
            role: role(t),
            size: s,
            anchor,
            paint: t.paint,
        };
        if let Some(e) = text_extent(metrics, &item) {
            extent = Some(extent.map_or(e, |x| x.union(e)));
            boxes.push(e);
        }
        items.push(item);
    }
    Block {
        items,
        boxes,
        #[cfg(test)]
        extent,
    }
}

/// The box a `Text` item covers: its advance along the baseline from its anchor, and
/// its role's ascent and descent. `None` for an item that is not text.
pub(crate) fn text_extent(metrics: &dyn Metrics, item: &Item) -> Option<Extent> {
    let Item::Text {
        at,
        text,
        role,
        size,
        anchor,
        ..
    } = item
    else {
        return None;
    };
    let w = metrics.advance(*role, text) * size;
    let f = metrics.font(*role);
    let (min_x, max_x) = match anchor {
        Anchor::Start => (at.x, at.x + w),
        Anchor::Middle => (at.x - w / 2.0, at.x + w / 2.0),
        Anchor::End => (at.x - w, at.x),
    };
    Some(Extent {
        min_x,
        min_y: at.y - f.ascent * size,
        max_x,
        max_y: at.y + f.descent * size,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::string::String;
    use figure_base::BuiltinMetrics;

    fn spec(text: &str, just: Option<Just>) -> TextSpec {
        TextSpec {
            text: String::from(text),
            math: false,
            just,
            size_pt: 10.0,
            clipped: true,
            paint: figure_base::Paint::Role(figure_base::ColourRole::Foreground),
            math_at: None,
        }
    }

    fn baselines(b: &Block) -> Vec<f64> {
        b.items
            .iter()
            .map(|i| match i {
                Item::Text { at, .. } => at.y,
                _ => unreachable!(),
            })
            .collect()
    }

    #[test]
    fn centred_baseline() {
        let m = BuiltinMetrics;
        let f = m.font(FontRole::Text);
        let s = 10.0 * UNITS_PER_PT;
        let b = block(
            &m,
            &[spec("a", None)],
            &[],
            0.0,
            VAlign::Centre(50.0),
            None,
            |_| true,
        );
        let want = 50.0 + (f.ascent - f.descent) / 2.0 * s;
        assert!((baselines(&b)[0] - want).abs() < 1e-9);
    }

    #[test]
    fn lines_stack_and_centre() {
        let m = BuiltinMetrics;
        let f = m.font(FontRole::Text);
        let s = 10.0 * UNITS_PER_PT;
        let two = [spec("a", None), spec("b", None)];
        let b = block(&m, &two, &[], 0.0, VAlign::Centre(0.0), None, |_| true);
        let y = baselines(&b);
        assert!((y[1] - y[0] - (f.ascent + f.descent) * s).abs() < 1e-9);
        let e = b.extent.unwrap();
        assert!((e.min_y + e.max_y).abs() < 1e-9, "centred: {e:?}");
    }

    #[test]
    fn anchors_from_just() {
        let m = BuiltinMetrics;
        let lines = [spec("a", Some(Just::Ljust)), spec("b", Some(Just::Rjust))];
        let b = block(&m, &lines, &[], 0.0, VAlign::TopAt(0.0), None, |_| true);
        let anchors: Vec<Anchor> = b
            .items
            .iter()
            .map(|i| match i {
                Item::Text { anchor, .. } => *anchor,
                _ => unreachable!(),
            })
            .collect();
        assert_eq!(anchors, [Anchor::Start, Anchor::End]);
        assert!((b.extent.unwrap().min_y).abs() < 1e-9);
    }

    #[test]
    fn dropped_and_empty_lines_keep_their_room() {
        let m = BuiltinMetrics;
        let lines = [spec("", None), spec("b", None)];
        let all = block(
            &m,
            &[spec("a", None), spec("b", None)],
            &[],
            0.0,
            VAlign::Centre(0.0),
            None,
            |_| true,
        );
        let b = block(&m, &lines, &[], 0.0, VAlign::Centre(0.0), None, |_| true);
        assert_eq!(b.items.len(), 1);
        assert_eq!(baselines(&b)[0], baselines(&all)[1]);
        let none = block(&m, &lines, &[], 0.0, VAlign::Centre(0.0), None, |_| false);
        assert!(none.items.is_empty() && none.extent.is_none());
    }
}

//! Layout: resolves each axis's range, maps the model into the frame and emits the
//! scene.
//!
//! The frame's top-left corner is at (0, 0) and it is `wid * 96` by `ht * 96` units.
//! A data x maps to `(x - lo) / (hi - lo) * W`, or on a log axis to
//! `(log10 x - log10 lo) / (log10 hi - log10 lo) * W`; a y likewise against `H`,
//! upwards from the bottom. Once everything is placed, the scene is translated so that
//! the box of all its items starts 2 units from the top-left corner, and it is 2 units
//! larger than that box on every side. In that box a `Text`-role string counts 30% wider
//! than measured, on its far side from its anchor, since the page's font may be wider.
//!
//! The groups are, in drawing order, `grid`, `frame`, `ticks`, `tick-labels`,
//! `labels`, one `series` for all the bars, in program order, beneath every line and mark
//! (a bar is an area, so a box can be a band behind a line), one `series` per line in order of first use, then one
//! `series` for the other marks in program order. An empty group is left out.
//!
//! A `math "…"` string that a [`LabelMath`](crate::LabelMath) hook typeset is a
//! `Group { class: "math" }` in the group its text would be in; its box takes the
//! text's place, and the scene's box covers both the box and the group's items.

pub(crate) mod range;
pub(crate) mod text;
pub(crate) mod ticks;

use crate::ast::{LineKind, Side};
use crate::codes;
use crate::label_math::{self, LabelMath, MathBox};
use crate::model::{LineStyle, Located, Mark, Marker, Model, PointRef, SIDES, TextSpec};
use alloc::collections::{BTreeMap, BTreeSet};
use alloc::rc::Rc;
use alloc::string::String;
use alloc::vec::Vec;
use figure_base::{
    Anchor, ColourRole, Diagnostic, FontRole, Item, Limits, Location, Metrics, Origin, Paint,
    PathOp, Point, Scene, Severity, Span, Stroke, math,
};
use text::{Extent, VAlign};

type Res<T> = Result<T, Diagnostic>;

/// Scene units per inch.
const UNITS: f64 = 96.0;
/// The spacing of `dashed` and `dotted` when none is given, in inches.
const DASH: f64 = 0.05;
/// From a tick's outer end, or the frame for an `in` tick, to its label, in inches.
const TICK_LABEL_GAP: f64 = 0.05;
/// From the widest tick label on a side to that side's label, in inches.
const LABEL_GAP: f64 = 0.1;
/// The radius of a bullet, in inches.
const BULLET: f64 = 0.025;
/// An arrowhead's length and width, in inches (pic's `arrowht` and `arrowwid`).
const ARROW_LEN: f64 = 0.1;
const ARROW_WID: f64 = 0.05;
/// From a point to text set `above` or `below` it, in inches.
const TEXT_GAP: f64 = 0.02;
/// The margin round the box of the items, in units.
const MARGIN: f64 = 2.0;
/// How much wider than its measured width a `Text`-role string may be drawn: the role
/// has no font of its own in the SVG and takes the page's, which may be a serif up to
/// about 30% wider than the width table (DejaVu Serif measured 27% wider on "1e+06").
/// The scene's box takes this slack on the string's far side (half on each side for a
/// centred one); the text does not move.
const TEXT_SLACK: f64 = 0.3;
/// How far outside the frame, in units, a point still counts as on its edge, so that
/// rounding in the map from data does not clip a point that lies on the edge. `in_frame`
/// and the clip tests (`clip`, and the cull of a segment wholly outside) all use it.
const CLIP_SLACK: f64 = 1e-6;
/// The furthest any coordinate or length may be from the frame, in units. Beyond it a
/// graph is too large to lay out, which keeps every sum in the layout finite.
const MAX_UNITS: f64 = 1e15;

/// The scene, with the warnings that layout gives.
pub(crate) struct Laid {
    pub(crate) scene: Scene,
    pub(crate) warnings: Vec<Diagnostic>,
}

/// What layout works with besides the model.
pub(crate) struct Ctx<'a> {
    /// The text measures.
    pub(crate) metrics: &'a dyn Metrics,
    /// The base size of text, in points, for automatic labels.
    pub(crate) font_size: f64,
    pub(crate) limits: &'a Limits,
    /// The hook for `math "…"` strings, if any.
    pub(crate) label_math: Option<&'a dyn LabelMath>,
    /// The grap source, which the hook's diagnostics are rebased onto.
    pub(crate) source: &'a str,
}

/// Lays out `model` under `ctx`.
///
/// # Errors
///
/// `grap.log-nonpositive` and `grap.range-overflow` for an axis or value that cannot
/// be mapped, `limit.items` when the scene would hold more than `max_items` leaf
/// items, `grap.bad-math-box` for a box the hook should not have returned, or the
/// hook's own diagnostics, rebased.
pub(crate) fn layout(model: &Model, ctx: &Ctx) -> Result<Laid, Vec<Diagnostic>> {
    let axes = resolve(model).map_err(|d| alloc::vec![d])?;
    let mut l = Layout {
        model,
        metrics: ctx.metrics,
        font_size: ctx.font_size,
        label_math: ctx.label_math,
        source: ctx.source,
        math: BTreeMap::new(),
        max_depth: ctx.limits.max_depth.min(Limits::DEPTH_CEILING),
        failed: Vec::new(),
        tick_label_boxes: Vec::new(),
        math_boxes: Vec::new(),
        max_items: u64::from(ctx.limits.max_items),
        w: model.frame.wid * UNITS,
        h: model.frame.ht * UNITS,
        axes,
        count: 0,
        grid: Vec::new(),
        frame: Vec::new(),
        ticks: Vec::new(),
        tick_labels: Vec::new(),
        labels: Vec::new(),
        lines: BTreeMap::new(),
        bars: Vec::new(),
        others: Vec::new(),
        outer: [0.0; 4],
        written: Default::default(),
        warnings: Vec::new(),
        warned: BTreeSet::new(),
    };
    let run = (|| {
        l.frame()?;
        l.ticks()?;
        l.grids()?;
        l.labels()?;
        l.marks()
    })();
    if let Err(d) = run {
        let mut all = if l.failed.is_empty() {
            alloc::vec![d]
        } else {
            l.failed
        };
        all.extend(l.warnings);
        return Err(all);
    }
    // `finish` fails with its error and gives the warnings back, so none is cloned.
    let warnings = core::mem::take(&mut l.warnings);
    l.finish(warnings).map_err(|(d, warnings)| {
        let mut all = alloc::vec![d];
        all.extend(warnings);
        all
    })
}

/// What a `math "…"` string is cached by: its literal's place, its text and the bits of
/// its size.
type MathKey = (u32, u32, String, u64);

fn source_loc(start: u32, end: u32) -> Location {
    Location::Source {
        origin: Origin(0),
        span: Span { start, end },
    }
}

fn error(code: figure_base::Code, loc: Location, message: &str) -> Diagnostic {
    let mut d = Diagnostic::error(code, Origin(0), Span { start: 0, end: 0 }, message);
    d.location = loc;
    d
}

/// One axis of a coordinate system, with its range resolved.
#[derive(Clone, Debug)]
struct Axis {
    lo: f64,
    hi: f64,
    log: bool,
    /// `lo`, or `log10 lo` on a log axis.
    base: f64,
    /// `hi - lo`, or `log10 hi - log10 lo`: finite and not zero.
    span: f64,
    /// Where an error about the range is reported: the `coord`, the first data value,
    /// or 0..0.
    loc: Location,
}

impl Axis {
    /// How far along the range `v` is, 0 at `lo` and 1 at `hi`.
    fn fraction(&self, v: f64) -> f64 {
        let l = if self.log { math::log10(v) } else { v };
        (l - self.base) / self.span
    }

    /// Whether `v` lies in the range, ends included.
    fn contains(&self, v: f64) -> bool {
        v >= self.lo.min(self.hi) && v <= self.lo.max(self.hi)
    }

    /// The automatic ticks of the range.
    fn auto_ticks(&self) -> Vec<f64> {
        let (a, b) = (self.lo.min(self.hi), self.lo.max(self.hi));
        if self.log {
            ticks::log_ticks(a, b)
        } else {
            ticks::linear_ticks(a, b)
        }
    }
}

/// Every point of the marks: mark points, text anchors, segment ends and circle centres and bar corners.
fn points(model: &Model) -> impl Iterator<Item = &PointRef> {
    model.marks.iter().flat_map(|m| {
        let (one, two, many): (Option<&PointRef>, Option<&PointRef>, &[PointRef]) = match m {
            Mark::Polyline { points, .. } => (None, None, points),
            Mark::Text { at, .. } | Mark::Circle { at, .. } => (Some(at), None, &[]),
            Mark::Segment { from, to, .. } | Mark::Bar { from, to, .. } => {
                (Some(from), Some(to), &[])
            }
        };
        one.into_iter().chain(two).chain(many)
    })
}

/// The range of every axis of every coordinate system: `[x, y]` for each.
fn resolve(model: &Model) -> Res<Vec<[Axis; 2]>> {
    let mut out = Vec::with_capacity(model.coords.len());
    for (ci, c) in model.coords.iter().enumerate() {
        let x = resolve_axis(model, ci, 0, &c.x)?;
        let y = resolve_axis(model, ci, 1, &c.y)?;
        out.push([x, y]);
    }
    Ok(out)
}

fn resolve_axis(model: &Model, ci: usize, k: usize, spec: &crate::model::AxisSpec) -> Res<Axis> {
    let value = |p: &'_ PointRef| -> (u64, Located) {
        (p.seq, if k == 0 { p.x.clone() } else { p.y.clone() })
    };
    let mut first: Option<(u64, Location)> = None;
    let mut bad: Option<(u64, Location)> = None;
    let mut range: Option<(f64, f64)> = None;
    for p in points(model).filter(|p| p.coord == ci) {
        let (seq, v) = value(p);
        if first.as_ref().is_none_or(|f| seq < f.0) {
            first = Some((seq, v.loc.clone()));
        }
        if spec.log && v.value <= 0.0 && bad.as_ref().is_none_or(|b| seq < b.0) {
            bad = Some((seq, v.loc.clone()));
        }
        range = Some(range.map_or((v.value, v.value), |(a, b)| {
            (a.min(v.value), b.max(v.value))
        }));
    }
    if let Some((_, loc)) = bad {
        return Err(error(
            codes::LOG_NONPOSITIVE,
            loc,
            "a value on a logarithmic axis must be above 0",
        ));
    }
    let overflow = |loc: Location| {
        error(
            codes::RANGE_OVERFLOW,
            loc,
            "the range of an axis is too large to lay out",
        )
    };
    let (lo, hi, loc) = match (spec.explicit, range) {
        (Some((a, b)), _) => (a, b, spec.loc.clone().unwrap_or(source_loc(0, 0))),
        (None, Some((min, max))) => {
            let loc = first.map_or(source_loc(0, 0), |f| f.1);
            match range::auto_range(min, max, spec.log) {
                Some((a, b)) => (a, b, loc),
                None => return Err(overflow(loc)),
            }
        }
        (None, None) if spec.log => (1.0, 10.0, source_loc(0, 0)),
        (None, None) => (0.0, 1.0, source_loc(0, 0)),
    };
    let (base, top) = if spec.log {
        (math::log10(lo), math::log10(hi))
    } else {
        (lo, hi)
    };
    let span = top - base;
    if !(base.is_finite() && span.is_finite() && span != 0.0) {
        return Err(overflow(loc));
    }
    Ok(Axis {
        lo,
        hi,
        log: spec.log,
        base,
        span,
        loc,
    })
}

/// Whether ticks on `side` mark x (top and bottom) or y (left and right).
fn axis_of(side: Side) -> usize {
    match side {
        Side::Top | Side::Bottom => 0,
        Side::Left | Side::Right => 1,
    }
}

fn ink() -> Paint {
    Paint::Role(ColourRole::Foreground)
}

/// The stroke of `style`, in its colour or else `paint`, and its width or else 1 unit,
/// or `None` for `invis`.
fn stroke(style: &LineStyle, paint: Paint) -> Option<Stroke> {
    let s = style.spacing.unwrap_or(DASH) * UNITS;
    let width = style.width.unwrap_or(1.0);
    // A dot is as long as the line is wide, so that a thick dotted line has square
    // dots rather than slivers across it.
    let dash = match style.kind {
        LineKind::Invis => return None,
        LineKind::Solid => None,
        LineKind::Dashed => Some(alloc::vec![s, s]),
        LineKind::Dotted => Some(alloc::vec![width.max(1.0), s]),
    };
    Some(Stroke {
        dash,
        width,
        ..solid(style.paint.unwrap_or(paint))
    })
}

/// A solid stroke in `paint`, 1 unit wide.
fn solid(paint: Paint) -> Stroke {
    Stroke {
        paint,
        width: 1.0,
        dash: None,
    }
}

struct Layout<'a> {
    model: &'a Model,
    metrics: &'a dyn Metrics,
    /// The base size of text, in points, for automatic labels.
    font_size: f64,
    label_math: Option<&'a dyn LabelMath>,
    source: &'a str,
    /// The box the hook gave for each `math "…"` string, so that a string placed at many
    /// points is typeset once.
    math: BTreeMap<MathKey, (Rc<MathBox>, u64)>,
    /// The deepest a hook's groups may nest: `max_depth`, capped at the ceiling.
    max_depth: u32,
    /// The hook's diagnostics, rebased, when it failed; layout's error is then these.
    failed: Vec<Diagnostic>,
    /// The box of each tick label.
    tick_label_boxes: Vec<Extent>,
    /// The box of each math group placed, before the final move to the margin.
    math_boxes: Vec<Extent>,
    max_items: u64,
    w: f64,
    h: f64,
    axes: Vec<[Axis; 2]>,
    /// The leaf items made so far.
    count: u64,
    grid: Vec<Item>,
    frame: Vec<Item>,
    ticks: Vec<Item>,
    tick_labels: Vec<Item>,
    labels: Vec<Item>,
    /// The items of each line, by its number.
    lines: BTreeMap<usize, Vec<Item>>,
    /// Every bar, in program order; drawn before the lines and the other marks.
    bars: Vec<Item>,
    others: Vec<Item>,
    /// How far out from the frame the ticks and labels of each side reach, in units.
    outer: [f64; 4],
    /// The tick labels written on each side, by value and text.
    written: [BTreeSet<(u64, String)>; 4],
    warnings: Vec<Diagnostic>,
    /// The locations warned of, each once.
    warned: BTreeSet<(Option<String>, u32, u32, bool)>,
}

impl Layout<'_> {
    /// Counts one leaf item against `max_items`.
    fn count(&mut self, n: usize) -> Res<()> {
        self.count = self.count.saturating_add(n as u64);
        if self.count > self.max_items {
            return Err(error(
                codes::LIMIT_ITEMS,
                source_loc(0, 0),
                "the graph has more items than the limit allows",
            ));
        }
        Ok(())
    }

    fn push(&mut self, to: Group, item: Item) -> Res<()> {
        self.count(1)?;
        self.store(to, item);
        Ok(())
    }

    /// Adds `item` to `to`, already counted.
    fn store(&mut self, to: Group, item: Item) {
        match to {
            Group::Grid => self.grid.push(item),
            Group::Frame => self.frame.push(item),
            Group::Ticks => self.ticks.push(item),
            Group::TickLabels => self.tick_labels.push(item),
            Group::Labels => self.labels.push(item),
            Group::Line(i) => self.lines.entry(i).or_default().push(item),
            Group::Bars => self.bars.push(item),
            Group::Others => self.others.push(item),
        }
    }

    /// Pushes a text block's items to `to`: a math group's box is kept for the scene's
    /// box (its items were charged by [`Self::math_boxes`]).
    fn push_block(&mut self, to: Group, block: text::Block) -> Res<()> {
        for (item, e) in block.items.into_iter().zip(block.boxes) {
            if matches!(to, Group::TickLabels) {
                self.tick_label_boxes.push(e);
            }
            if let Item::Group { .. } = &item {
                // Charged when its box was taken, before it was copied.
                self.math_boxes.push(e);
                self.store(to, item);
            } else {
                self.push(to, item)?;
            }
        }
        Ok(())
    }

    /// The hook's box for each of `lines` that is a `math "…"` string with characters,
    /// as `lines`, or no boxes at all without a hook. Each box is checked, and its
    /// warnings kept, the first time its string is typeset. Each box that will be drawn
    /// (its line kept by `keep`, its scene not empty) is charged to `max_items` here,
    /// before it is copied: every item of its scene, groups included, and 1 for the
    /// `math` group.
    fn math_boxes(
        &mut self,
        lines: &[TextSpec],
        keep: &dyn Fn(&TextSpec) -> bool,
    ) -> Res<Vec<Option<Rc<MathBox>>>> {
        let Some(hook) = self.label_math else {
            return Ok(Vec::new());
        };
        let mut out = Vec::with_capacity(lines.len());
        for t in lines {
            let Some(at) = t.math_at.filter(|_| t.math && !t.text.is_empty()) else {
                out.push(None);
                continue;
            };
            let key = (
                at.literal.start,
                at.literal.end,
                t.text.clone(),
                t.size_pt.to_bits(),
            );
            if let Some((b, n)) = self.math.get(&key) {
                let (b, n) = (Rc::clone(b), *n);
                self.charge_math(t, &b, n, keep)?;
                out.push(Some(b));
                continue;
            }
            let made = match hook.layout(&t.text, t.size_pt) {
                Ok(o) => o,
                Err(diags) => {
                    self.failed = label_math::rebase_all(diags, self.source, &t.text, &at);
                    return Err(self.failed[0].clone());
                }
            };
            let n = match label_math::check_box(&made.value, self.max_depth) {
                Ok(n) => n,
                Err(fault) => {
                    label_math::dismantle(made.value.scene.items);
                    return Err(match fault {
                        label_math::Fault::Bad => label_math::bad_box(
                            &at,
                            "the label hook returned a box that is not finite, or has a \
                             negative width, height, radius, stroke, dash or size",
                        ),
                        label_math::Fault::TooDeep => error(
                            codes::LIMIT_DEPTH,
                            Location::Source {
                                origin: Origin(0),
                                span: at.whole,
                            },
                            "the label hook's scene nests groups deeper than the depth limit",
                        ),
                    });
                }
            };
            for w in made.warnings {
                let w = label_math::rebase(w, self.source, &t.text, &at);
                self.warnings.push(w);
            }
            let b = Rc::new(made.value);
            self.math.insert(key, (Rc::clone(&b), n));
            self.charge_math(t, &b, n, keep)?;
            out.push(Some(b));
        }
        Ok(out)
    }

    /// Charges the `n` items of `b`'s scene and its `math` group, if `t` will be drawn;
    /// too many is `limit.items` at the string, `math` to the closing quote.
    fn charge_math(
        &mut self,
        t: &TextSpec,
        b: &MathBox,
        n: u64,
        keep: &dyn Fn(&TextSpec) -> bool,
    ) -> Res<()> {
        if keep(t) && !b.scene.items.is_empty() {
            let n = usize::try_from(n.saturating_add(1)).unwrap_or(usize::MAX);
            if let Err(mut e) = self.count(n) {
                // At the string whose box is too big, not at 0..0.
                if let Some(at) = t.math_at {
                    e.location = Location::Source {
                        origin: Origin(0),
                        span: at.whole,
                    };
                }
                return Err(e);
            }
        }
        Ok(())
    }

    /// `v` if it is within reach of the frame, or else `grap.range-overflow` at `loc`.
    fn bounded(v: f64, loc: &Location) -> Res<f64> {
        if v.is_finite() && v.abs() <= MAX_UNITS {
            Ok(v)
        } else {
            Err(error(
                codes::RANGE_OVERFLOW,
                loc.clone(),
                "a value is too far outside its axis's range to lay out",
            ))
        }
    }

    /// The x of data `v` in system `c`, errors located at `loc`.
    fn map_x(&self, c: usize, v: f64, loc: &Location) -> Res<f64> {
        Self::bounded(self.axes[c][0].fraction(v) * self.w, loc)
    }

    /// The y of data `v` in system `c`, errors located at `loc`.
    fn map_y(&self, c: usize, v: f64, loc: &Location) -> Res<f64> {
        Self::bounded(self.h - self.axes[c][1].fraction(v) * self.h, loc)
    }

    fn map_point(&self, p: &PointRef) -> Res<Point> {
        Ok(Point {
            x: self.map_x(p.coord, p.x.value, &p.x.loc)?,
            y: self.map_y(p.coord, p.y.value, &p.y.loc)?,
        })
    }

    /// Whether the scene point `p` is in the frame, its edges included.
    fn in_frame(&self, p: Point) -> bool {
        let e = CLIP_SLACK;
        p.x >= -e && p.x <= self.w + e && p.y >= -e && p.y <= self.h + e
    }

    /// The part of the segment from `a` to `b` that lies in the frame, with whether
    /// each end was cut (Liang and Barsky's method), or `None` if no part does. A
    /// segment wholly in the frame comes back unchanged.
    fn clip(&self, a: Point, b: Point) -> Option<(Point, Point, bool, bool)> {
        if self.in_frame(a) && self.in_frame(b) {
            return Some((a, b, false, false));
        }
        let (dx, dy) = (b.x - a.x, b.y - a.y);
        let (mut t0, mut t1) = (0.0_f64, 1.0_f64);
        for (p, q) in [
            (-dx, a.x),
            (dx, self.w - a.x),
            (-dy, a.y),
            (dy, self.h - a.y),
        ] {
            if p == 0.0 {
                if q < 0.0 {
                    return None;
                }
                continue;
            }
            let r = q / p;
            if p < 0.0 {
                t0 = t0.max(r);
            } else {
                t1 = t1.min(r);
            }
            if t0 > t1 {
                return None;
            }
        }
        if t0 == t1 {
            return None; // it touches the frame at one point
        }
        let at = |t: f64| Point {
            x: a.x + t * dx,
            y: a.y + t * dy,
        };
        let (cut_a, cut_b) = (t0 > 0.0, t1 < 1.0);
        Some((
            if cut_a { at(t0) } else { a },
            if cut_b { at(t1) } else { b },
            cut_a,
            cut_b,
        ))
    }

    /// Where a tick or grid line at `v` on `side`'s axis of system `c` goes: an x for
    /// the top and bottom, a y for the left and right. Errors are located at the
    /// axis's range.
    fn map_side(&self, side: Side, c: usize, v: f64) -> Res<f64> {
        let k = axis_of(side);
        let axis = &self.axes[c][k];
        if axis.log && v <= 0.0 {
            return Err(error(
                codes::LOG_NONPOSITIVE,
                axis.loc.clone(),
                "a tick or grid line on a logarithmic axis must be above 0",
            ));
        }
        if k == 0 {
            self.map_x(c, v, &axis.loc)
        } else {
            self.map_y(c, v, &axis.loc)
        }
    }

    fn frame(&mut self) -> Res<()> {
        let (w, h) = (self.w, self.h);
        let ends = |side: Side| match side {
            Side::Left => ((0.0, 0.0), (0.0, h)),
            Side::Right => ((w, 0.0), (w, h)),
            Side::Top => ((0.0, 0.0), (w, 0.0)),
            Side::Bottom => ((0.0, h), (w, h)),
        };
        for (i, side) in SIDES.iter().enumerate() {
            if let Some(stroke) = stroke(&self.model.frame.sides[i], ink()) {
                let ((ax, ay), (bx, by)) = ends(*side);
                let item = Item::Line {
                    a: Point { x: ax, y: ay },
                    b: Point { x: bx, y: by },
                    stroke,
                };
                self.push(Group::Frame, item)?;
            }
        }
        Ok(())
    }

    /// The automatic ticks of axis `k` of system `c`. Along x, a linear axis takes
    /// fewer intervals than its usual at most 6 when its centred labels would come
    /// nearer each other than [`TICK_LABEL_GAP`] in a face [`TEXT_SLACK`] wider than
    /// measured.
    fn auto_ticks(&self, c: usize, k: usize) -> Vec<f64> {
        let axis = &self.axes[c][k];
        let usual = axis.auto_ticks();
        if k != 0 || axis.log {
            return usual;
        }
        let (a, b) = (axis.lo.min(axis.hi), axis.lo.max(axis.hi));
        let size = self.font_size * UNITS / 72.0;
        let fits = |ticks: &[f64]| {
            let placed: Vec<(f64, f64)> = ticks
                .iter()
                .map(|&v| {
                    let text = ticks::tick_label("%g", v).unwrap_or_default();
                    let w = self.metrics.advance(FontRole::Text, &text) * size;
                    (axis.fraction(v) * self.w, w * (1.0 + TEXT_SLACK) / 2.0)
                })
                .collect();
            placed
                .windows(2)
                .all(|p| (p[1].0 - p[0].0).abs() - p[0].1 - p[1].1 >= TICK_LABEL_GAP * UNITS)
        };
        if fits(&usual) {
            return usual;
        }
        for max in [5.0, 4.0, 3.0, 2.0] {
            let t = ticks::linear_ticks_within(a, b, max);
            if t.len() >= 2 && fits(&t) {
                return t;
            }
        }
        ticks::linear_ticks_within(a, b, 1.0)
    }

    /// A label of the base size, `%g` of `v`, for an automatic tick or grid line.
    fn auto_label(&self, v: f64) -> TextSpec {
        TextSpec {
            text: ticks::tick_label("%g", v).unwrap_or_default(),
            math: false,
            just: None,
            size_pt: self.font_size,
            clipped: true,
            paint: ink(),
            math_at: None,
        }
    }

    fn ticks(&mut self) -> Res<()> {
        let model = self.model;
        for (si, &side) in SIDES.iter().enumerate() {
            let t = &model.ticks[si];
            if let Some(c) = t.auto {
                for v in self.auto_ticks(c, axis_of(side)) {
                    let label = self.auto_label(v);
                    self.tick(side, c, v, t.len, t.shift, Some(&label))?;
                }
            }
            for m in &t.explicit {
                self.tick(side, m.coord, m.value, m.len, m.shift, m.label.as_ref())?;
            }
        }
        Ok(())
    }

    /// A tick of length `len` inches (negative for in) at `v`, and its label.
    fn tick(
        &mut self,
        side: Side,
        c: usize,
        v: f64,
        len: f64,
        shift: (f64, f64),
        label: Option<&TextSpec>,
    ) -> Res<()> {
        let pos = self.map_side(side, c, v)?;
        let len_u = len * UNITS;
        if len_u != 0.0 {
            let (a, b) = self.outward(side, pos, 0.0, len_u);
            let item = Item::Line {
                a,
                b,
                stroke: solid(ink()),
            };
            self.push(Group::Ticks, item)?;
        }
        let si = side as usize;
        self.outer[si] = self.outer[si].max(len_u);
        if let Some(label) = label {
            self.written[si].insert(((v + 0.0).to_bits(), label.text.clone()));
            self.side_label(side, pos, len, shift, label)?;
        }
        Ok(())
    }

    /// The points `from` and `to` units out from the frame on `side`, at `pos` along it.
    fn outward(&self, side: Side, pos: f64, from: f64, to: f64) -> (Point, Point) {
        let at = |d: f64| match side {
            Side::Left => Point { x: -d, y: pos },
            Side::Right => Point {
                x: self.w + d,
                y: pos,
            },
            Side::Top => Point { x: pos, y: -d },
            Side::Bottom => Point {
                x: pos,
                y: self.h + d,
            },
        };
        (at(from), at(to))
    }

    /// The label of a tick or grid line at `pos`, beyond a tick `len` inches long.
    fn side_label(
        &mut self,
        side: Side,
        pos: f64,
        len: f64,
        shift: (f64, f64),
        label: &TextSpec,
    ) -> Res<()> {
        let dist = (len.max(0.0) + TICK_LABEL_GAP) * UNITS;
        let block = self.place_on_side(side, pos, dist, shift, core::slice::from_ref(label))?;
        self.reach(side, &block);
        self.push_block(Group::TickLabels, block)
    }

    /// `lines` on `side`, `dist` units out from the frame at `pos` along it, then
    /// moved by `shift` inches (x to the right, y up). Left labels end at their point
    /// and right ones start there, centred on it; top and bottom ones are centred, with
    /// their bottom or top at it.
    fn place_on_side(
        &mut self,
        side: Side,
        pos: f64,
        dist: f64,
        shift: (f64, f64),
        lines: &[TextSpec],
    ) -> Res<text::Block> {
        let math = self.math_boxes(lines, &|_| true)?;
        let (dx, dy) = (shift.0 * UNITS, -shift.1 * UNITS);
        let (x, valign, anchor) = match side {
            Side::Left => (-dist, VAlign::Centre(pos + dy), figure_base::Anchor::End),
            Side::Right => (
                self.w + dist,
                VAlign::Centre(pos + dy),
                figure_base::Anchor::Start,
            ),
            Side::Top => (
                pos,
                VAlign::BottomAt(-dist + dy),
                figure_base::Anchor::Middle,
            ),
            Side::Bottom => (
                pos,
                VAlign::TopAt(self.h + dist + dy),
                figure_base::Anchor::Middle,
            ),
        };
        Ok(text::block(
            self.metrics,
            lines,
            &math,
            x + dx,
            valign,
            Some(anchor),
            |_| true,
        ))
    }

    /// Records how far out from the frame on `side` the text `block` reaches, each
    /// string with its [`TEXT_SLACK`], so that the next label out keeps its gap in a
    /// wider face. A math group reaches as far as its box.
    fn reach(&mut self, side: Side, block: &text::Block) {
        let mut e: Option<Extent> = None;
        for (item, x) in block.items.iter().zip(&block.boxes) {
            let x = text_slack(item, *x);
            e = Some(e.map_or(x, |e| e.union(x)));
        }
        let Some(e) = e else { return };
        let d = match side {
            Side::Left => -e.min_x,
            Side::Right => e.max_x - self.w,
            Side::Top => -e.min_y,
            Side::Bottom => e.max_y - self.h,
        };
        let si = side as usize;
        if d.is_finite() {
            self.outer[si] = self.outer[si].max(d);
        }
    }

    fn grids(&mut self) -> Res<()> {
        let model = self.model;
        for (si, &side) in SIDES.iter().enumerate() {
            let g = &model.grids[si];
            if let Some(a) = &g.auto {
                for v in self.auto_ticks(a.coord, axis_of(side)) {
                    let label = a.labels.then(|| self.auto_label(v));
                    self.grid_line(side, a.coord, v, &a.style, label.as_ref(), a.shift)?;
                }
            }
            for l in &g.lines {
                self.grid_line(side, l.coord, l.value, &l.style, l.label.as_ref(), l.shift)?;
            }
        }
        Ok(())
    }

    /// A grid line across the frame at `v`, and its label, placed as a tick's on the
    /// same side would be unless a tick there already wrote the same text.
    fn grid_line(
        &mut self,
        side: Side,
        c: usize,
        v: f64,
        style: &LineStyle,
        label: Option<&TextSpec>,
        shift: (f64, f64),
    ) -> Res<()> {
        let pos = self.map_side(side, c, v)?;
        if let Some(stroke) = stroke(style, Paint::Role(ColourRole::Grid)) {
            let (a, b) = match side {
                Side::Top | Side::Bottom => (Point { x: pos, y: 0.0 }, Point { x: pos, y: self.h }),
                Side::Left | Side::Right => (Point { x: 0.0, y: pos }, Point { x: self.w, y: pos }),
            };
            self.push(Group::Grid, Item::Line { a, b, stroke })?;
        }
        let si = side as usize;
        if let Some(label) = label {
            if !self.written[si].insert(((v + 0.0).to_bits(), label.text.clone())) {
                return Ok(());
            }
            let len = self.model.ticks[si].len;
            self.side_label(side, pos, len, shift, label)?;
        }
        Ok(())
    }

    /// The labels of each side, centred on it, beyond its ticks and their labels; a
    /// side's later labels go beyond its earlier ones.
    fn labels(&mut self) -> Res<()> {
        let model = self.model;
        for (si, &side) in SIDES.iter().enumerate() {
            for l in &model.labels[si] {
                let pos = match side {
                    Side::Top | Side::Bottom => self.w / 2.0,
                    Side::Left | Side::Right => self.h / 2.0,
                };
                let dist = self.outer[si] + LABEL_GAP * UNITS;
                let block = self.place_on_side(side, pos, dist, l.shift, &l.lines)?;
                self.reach(side, &block);
                self.push_block(Group::Labels, block)?;
            }
        }
        Ok(())
    }

    fn marks(&mut self) -> Res<()> {
        let model = self.model;
        for mark in &model.marks {
            match mark {
                Mark::Polyline {
                    line,
                    points,
                    style,
                    marker,
                } => {
                    self.polyline(*line, points, style, marker.as_ref())?;
                }
                Mark::Text { at, lines } => self.text_mark(at, lines)?,
                Mark::Segment {
                    arrow,
                    from,
                    to,
                    style,
                } => self.segment(*arrow, from, to, style)?,
                Mark::Circle {
                    at,
                    radius,
                    style,
                    fill,
                } => self.circle(at, *radius, style, *fill)?,
                Mark::Bar {
                    from,
                    to,
                    style,
                    fill,
                } => self.bar(from, to, style, *fill)?,
            }
        }
        Ok(())
    }

    fn circle(
        &mut self,
        at: &PointRef,
        radius: f64,
        style: &LineStyle,
        fill: Option<Paint>,
    ) -> Res<()> {
        // A circle is clipped as a point is: one whose centre is outside the frame is
        // dropped, with no warning.
        let c = self.map_point(at)?;
        if !self.in_frame(c) {
            return Ok(());
        }
        let stroke = stroke(style, ink());
        if stroke.is_some() || fill.is_some() {
            let item = Item::Circle {
                c,
                r: radius * UNITS,
                stroke,
                fill,
            };
            self.push(Group::Others, item)?;
        }
        Ok(())
    }

    /// A bar, clipped to the frame as a box: the part of it inside, or nothing if none
    /// is. A bar with no height or width is the path of its line.
    fn bar(
        &mut self,
        from: &PointRef,
        to: &PointRef,
        style: &LineStyle,
        fill: Option<Paint>,
    ) -> Res<()> {
        let stroke = stroke(style, ink());
        if stroke.is_none() && fill.is_none() {
            return Ok(());
        }
        let (a, b) = (self.map_point(from)?, self.map_point(to)?);
        let e = CLIP_SLACK;
        if a.x.max(b.x) < -e
            || a.x.min(b.x) > self.w + e
            || a.y.max(b.y) < -e
            || a.y.min(b.y) > self.h + e
        {
            return Ok(());
        }
        let cx = |x: f64| x.clamp(0.0, self.w);
        let cy = |y: f64| y.clamp(0.0, self.h);
        let (x0, x1, y0, y1) = (cx(a.x), cx(b.x), cy(a.y), cy(b.y));
        let ops = alloc::vec![
            PathOp::Move(Point { x: x0, y: y0 }),
            PathOp::Line(Point { x: x1, y: y0 }),
            PathOp::Line(Point { x: x1, y: y1 }),
            PathOp::Line(Point { x: x0, y: y1 }),
            PathOp::Close,
        ];
        self.push(Group::Bars, Item::Path { ops, stroke, fill })
    }

    fn polyline(
        &mut self,
        line: usize,
        points: &[PointRef],
        style: &LineStyle,
        marker: Option<&Marker>,
    ) -> Res<()> {
        let stroke = stroke(style, ink());
        if stroke.is_none() && marker.is_none() {
            return Ok(());
        }
        let mapped = points
            .iter()
            .map(|p| self.map_point(p))
            .collect::<Res<Vec<Point>>>()?;
        if let Some(stroke) = stroke {
            // Each segment is clipped at the frame; a line that leaves the frame and
            // comes back is drawn as one path of several pieces.
            let mut ops = Vec::new();
            let mut open = false;
            for pair in mapped.windows(2) {
                let Some((a, b, cut_a, cut_b)) = self.clip(pair[0], pair[1]) else {
                    open = false;
                    continue;
                };
                if !open || cut_a {
                    ops.push(PathOp::Move(a));
                }
                ops.push(PathOp::Line(b));
                open = !cut_b;
            }
            if !ops.is_empty() {
                let item = Item::Path {
                    ops,
                    stroke: Some(stroke),
                    fill: None,
                };
                self.push(Group::Line(line), item)?;
            }
        }
        for p in mapped {
            if !self.in_frame(p) {
                continue;
            }
            match marker {
                None => {}
                Some(Marker::Bullet) => {
                    let item = Item::Circle {
                        c: p,
                        r: BULLET * UNITS,
                        stroke: None,
                        fill: Some(style.paint.unwrap_or(ink())),
                    };
                    self.push(Group::Line(line), item)?;
                }
                Some(Marker::Text(t)) => {
                    let block = self.text_at(core::slice::from_ref(t), p, |_| true)?;
                    self.push_block(Group::Line(line), block)?;
                }
            }
        }
        Ok(())
    }

    /// `lines` at `p`, placed by their own justification: centred on it, or with their
    /// bottom or top a small gap above or below it.
    fn text_at(
        &mut self,
        lines: &[TextSpec],
        p: Point,
        keep: impl Fn(&TextSpec) -> bool,
    ) -> Res<text::Block> {
        use crate::ast::Just;
        let gap = TEXT_GAP * UNITS;
        let valign = if lines.iter().any(|t| t.just == Some(Just::Above)) {
            VAlign::BottomAt(p.y - gap)
        } else if lines.iter().any(|t| t.just == Some(Just::Below)) {
            VAlign::TopAt(p.y + gap)
        } else {
            VAlign::Centre(p.y)
        };
        let math = self.math_boxes(lines, &keep)?;
        Ok(text::block(
            self.metrics,
            lines,
            &math,
            p.x,
            valign,
            None,
            keep,
        ))
    }

    /// A text mark. Outside the frame, its clipped lines are dropped with a warning.
    fn text_mark(&mut self, at: &PointRef, lines: &[TextSpec]) -> Res<()> {
        let axes = &self.axes[at.coord];
        let inside = axes[0].contains(at.x.value) && axes[1].contains(at.y.value);
        if !inside && lines.iter().any(|t| t.clipped) {
            self.warn_clipped(&at.x.loc);
        }
        if !inside && lines.iter().all(|t| t.clipped) {
            return Ok(());
        }
        let p = self.map_point(at)?;
        let mut block = self.text_at(lines, p, |t| inside || !t.clipped)?;
        self.clear_tick_labels(lines, &mut block);
        self.push_block(Group::Others, block)
    }

    /// Moves `below` text down, or `above` text up, until a tick-label gap separates it
    /// from every tick label it would overlap.
    fn clear_tick_labels(&self, lines: &[TextSpec], placed: &mut text::Block) {
        use crate::ast::Just;
        let below = !lines.iter().any(|t| t.just == Some(Just::Above))
            && lines.iter().any(|t| t.just == Some(Just::Below));
        let above = lines.iter().any(|t| t.just == Some(Just::Above));
        if !below && !above {
            return;
        }
        let mut block: Option<Extent> = None;
        for e in &placed.boxes {
            block = Some(block.map_or(*e, |b| b.union(*e)));
        }
        let Some(b) = block else { return };
        let gap = TICK_LABEL_GAP * UNITS;
        let mut dy = 0.0_f64;
        // `tick_label_boxes` holds every tick label of all four sides, so the left and
        // right ones near the corners are considered too. That is harmless: such a label
        // lies outside the frame's x range (or at its edge), where a mark's text is
        // clipped or kept inside, and the horizontal test above skips any box that does
        // not share the text's x extent; one that does is one the text would overlap.
        for e in &self.tick_label_boxes {
            let apart = if below {
                e.max_y + gap <= b.min_y || e.min_y >= b.max_y + gap
            } else {
                e.min_y - gap >= b.max_y || e.max_y <= b.min_y - gap
            };
            if e.max_x <= b.min_x || e.min_x >= b.max_x || apart {
                continue;
            }
            dy = if below {
                dy.max(e.max_y + gap - b.min_y)
            } else {
                dy.min(e.min_y - gap - b.max_y)
            };
        }
        if dy != 0.0 && dy.is_finite() {
            for item in &mut placed.items {
                translate(item, 0.0, dy);
            }
            for e in &mut placed.boxes {
                e.min_y += dy;
                e.max_y += dy;
            }
        }
    }

    fn warn_clipped(&mut self, loc: &Location) {
        let key = match loc {
            Location::Source { span, .. } => (None, span.start, span.end, false),
            Location::Data { name, row, field } => (name.clone(), *row, *field, true),
        };
        if self.warned.insert(key) {
            let mut d = error(
                codes::CLIPPED_TEXT,
                loc.clone(),
                "the text is outside the frame, so it is clipped; unclipped draws it",
            );
            d.severity = Severity::Warning;
            self.warnings.push(d);
        }
    }

    fn segment(
        &mut self,
        arrow: bool,
        from: &PointRef,
        to: &PointRef,
        style: &LineStyle,
    ) -> Res<()> {
        let Some(stroke) = stroke(style, ink()) else {
            return Ok(());
        };
        let a = self.map_point(from)?;
        let b = self.map_point(to)?;
        let Some((a, b, _, cut_tip)) = self.clip(a, b) else {
            return Ok(());
        };
        self.push(Group::Others, Item::Line { a, b, stroke })?;
        if arrow && !cut_tip {
            let (dx, dy) = (b.x - a.x, b.y - a.y);
            let d = math::sqrt(dx * dx + dy * dy);
            if d > 0.0 && d.is_finite() {
                let (ux, uy) = (dx / d, dy / d);
                let (len, half) = (ARROW_LEN * UNITS, ARROW_WID * UNITS / 2.0);
                let base = Point {
                    x: b.x - ux * len,
                    y: b.y - uy * len,
                };
                let ops = alloc::vec![
                    PathOp::Move(b),
                    PathOp::Line(Point {
                        x: base.x - uy * half,
                        y: base.y + ux * half,
                    }),
                    PathOp::Line(Point {
                        x: base.x + uy * half,
                        y: base.y - ux * half,
                    }),
                    PathOp::Close,
                ];
                let item = Item::Path {
                    ops,
                    stroke: None,
                    fill: Some(style.paint.unwrap_or(ink())),
                };
                self.push(Group::Others, item)?;
            }
        }
        Ok(())
    }

    /// Gathers the groups, measures them and moves them to the margin.
    fn finish(self, warnings: Vec<Diagnostic>) -> Result<Laid, (Diagnostic, Vec<Diagnostic>)> {
        match self.assemble() {
            Ok(scene) => Ok(Laid { scene, warnings }),
            Err(d) => Err((d, warnings)),
        }
    }

    /// The scene of everything laid out.
    fn assemble(self) -> Res<Scene> {
        let metrics = self.metrics;
        let mut groups: Vec<(&'static str, Vec<Item>)> = alloc::vec![
            ("grid", self.grid),
            ("frame", self.frame),
            ("ticks", self.ticks),
            ("tick-labels", self.tick_labels),
            ("labels", self.labels),
            ("series", self.bars),
        ];
        groups.extend(self.lines.into_values().map(|items| ("series", items)));
        groups.push(("series", self.others));
        groups.retain(|g| !g.1.is_empty());

        let mut bbox: Option<Extent> = None;
        for item in groups.iter().flat_map(|g| &g.1) {
            if let Some(e) = extent(metrics, item)? {
                bbox = Some(bbox.map_or(e, |b| b.union(e)));
            }
        }
        for e in &self.math_boxes {
            if ![e.min_x, e.min_y, e.max_x, e.max_y]
                .iter()
                .all(|v| v.abs() <= MAX_UNITS)
            {
                return Err(error(
                    codes::RANGE_OVERFLOW,
                    source_loc(0, 0),
                    "the graph is too large to lay out",
                ));
            }
            bbox = Some(bbox.map_or(*e, |b| b.union(*e)));
        }
        let b = bbox.unwrap_or(Extent {
            min_x: 0.0,
            min_y: 0.0,
            max_x: 0.0,
            max_y: 0.0,
        });
        let (dx, dy) = (MARGIN - b.min_x, MARGIN - b.min_y);
        let width = b.max_x - b.min_x + 2.0 * MARGIN;
        let height = b.max_y - b.min_y + 2.0 * MARGIN;
        let items = groups
            .into_iter()
            .map(|(class, mut items)| {
                for item in &mut items {
                    translate(item, dx, dy);
                }
                Item::Group { class, items }
            })
            .collect();
        Ok(Scene {
            width,
            height,
            baseline: height,
            items,
        })
    }
}

/// Which group an item goes in.
#[derive(Clone, Copy)]
enum Group {
    Grid,
    Frame,
    Ticks,
    TickLabels,
    Labels,
    Line(usize),
    Bars,
    Others,
}

/// The box an item covers, a stroke by half its width, and a group the box of its
/// members, or `None` for a group with none. A graph whose box, a text size, a radius or
/// a dash reaches beyond [`MAX_UNITS`] is `grap.range-overflow`.
fn extent(metrics: &dyn Metrics, item: &Item) -> Res<Option<Extent>> {
    let too_large = || {
        error(
            codes::RANGE_OVERFLOW,
            source_loc(0, 0),
            "the graph is too large to lay out",
        )
    };
    let ok = |v: f64| v.is_finite() && v.abs() <= MAX_UNITS;
    let around = |ps: &mut dyn Iterator<Item = Point>, pad: f64| -> Option<Extent> {
        let mut e: Option<Extent> = None;
        for p in ps {
            let one = Extent {
                min_x: p.x - pad,
                min_y: p.y - pad,
                max_x: p.x + pad,
                max_y: p.y + pad,
            };
            e = Some(e.map_or(one, |e| e.union(one)));
        }
        e
    };
    let half = |s: &Option<Stroke>| s.as_ref().map_or(0.0, |s| s.width / 2.0);
    let dashes_ok = |s: &Option<Stroke>| {
        s.as_ref()
            .is_none_or(|s| ok(s.width) && s.dash.as_ref().is_none_or(|d| d.iter().all(|&v| ok(v))))
    };
    let e = match item {
        Item::Line { a, b, stroke } => {
            let s = Some(stroke.clone());
            if !dashes_ok(&s) {
                return Err(too_large());
            }
            around(&mut [*a, *b].into_iter(), half(&s))
        }
        Item::Path { ops, stroke, .. } => {
            if !dashes_ok(stroke) {
                return Err(too_large());
            }
            let mut ps = ops.iter().flat_map(|op| match *op {
                PathOp::Move(p) | PathOp::Line(p) => alloc::vec![p],
                PathOp::Quad(a, b) => alloc::vec![a, b],
                PathOp::Cubic(a, b, c) => alloc::vec![a, b, c],
                PathOp::Close => Vec::new(),
            });
            around(&mut ps, half(stroke))
        }
        Item::Circle { c, r, stroke, .. } => {
            if !ok(*r) || !dashes_ok(stroke) {
                return Err(too_large());
            }
            around(&mut core::iter::once(*c), r + half(stroke))
        }
        Item::Text { size, .. } => {
            if !ok(*size) {
                return Err(too_large());
            }
            text::text_extent(metrics, item).map(|e| text_slack(item, e))
        }
        Item::Group { items, .. } => {
            let mut e: Option<Extent> = None;
            for i in items {
                if let Some(x) = extent(metrics, i)? {
                    e = Some(e.map_or(x, |e| e.union(x)));
                }
            }
            return Ok(e);
        }
    };
    match e {
        Some(e) if [e.min_x, e.min_y, e.max_x, e.max_y].iter().all(|&v| ok(v)) => Ok(Some(e)),
        _ => Err(too_large()),
    }
}

/// The box `e` of the text `item`, widened by [`TEXT_SLACK`] of its width away from its
/// anchor if it is in the `Text` role. Its height is the font's, which a wider face
/// does not change.
fn text_slack(item: &Item, e: Extent) -> Extent {
    let Item::Text {
        role: FontRole::Text,
        anchor,
        ..
    } = item
    else {
        return e;
    };
    let extra = (e.max_x - e.min_x) * TEXT_SLACK;
    let (left, right) = match anchor {
        Anchor::Start => (0.0, extra),
        Anchor::Middle => (extra / 2.0, extra / 2.0),
        Anchor::End => (extra, 0.0),
    };
    Extent {
        min_x: e.min_x - left,
        max_x: e.max_x + right,
        ..e
    }
}

/// Moves `item`, and every member of a group, by `(dx, dy)`.
pub(crate) fn translate(item: &mut Item, dx: f64, dy: f64) {
    let mv = |p: &mut Point| {
        p.x += dx;
        p.y += dy;
    };
    match item {
        Item::Line { a, b, .. } => {
            mv(a);
            mv(b);
        }
        Item::Path { ops, .. } => {
            for op in ops {
                match op {
                    PathOp::Move(p) | PathOp::Line(p) => mv(p),
                    PathOp::Quad(a, b) => {
                        mv(a);
                        mv(b);
                    }
                    PathOp::Cubic(a, b, c) => {
                        mv(a);
                        mv(b);
                        mv(c);
                    }
                    PathOp::Close => {}
                }
            }
        }
        Item::Circle { c, .. } => mv(c),
        Item::Text { at, .. } => mv(at),
        Item::Group { items, .. } => {
            for i in items {
                translate(i, dx, dy);
            }
        }
    }
}

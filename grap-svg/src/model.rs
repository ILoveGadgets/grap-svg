//! The graph that the interpreter builds and layout draws: the frame, the coordinate
//! systems, the marks, and the labels, ticks and grids of each side.
//!
//! Lengths are in inches and data values are raw, not yet mapped through any range.
//! The arrays of four are indexed by `Side as usize`: left 0, right 1, top 2, bottom 3.

use crate::ast::{Just, LineKind, Side};
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use core::fmt::Write;
use figure_base::{ColourRole, Location, Paint, Span};

/// The sides in the order of the arrays of four.
pub(crate) const SIDES: [Side; 4] = [Side::Left, Side::Right, Side::Top, Side::Bottom];

// Layout indexes these arrays by `side as usize`, so each side must sit at its own
// discriminant.
const _: () = {
    let mut i = 0;
    while i < SIDES.len() {
        assert!(SIDES[i] as usize == i);
        i += 1;
    }
};

/// The default tick length, in inches, out from the frame (Faber).
pub(crate) const TICK_LEN: f64 = 0.125;

/// The default radius of a circle, in inches (Faber).
pub(crate) const CIRCLE_RADIUS: f64 = 0.025;

/// Everything a program describes.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Model {
    pub(crate) frame: Frame,
    /// Index 0 is the unnamed default system, which always exists.
    pub(crate) coords: Vec<CoordSys>,
    pub(crate) marks: Vec<Mark>,
    pub(crate) labels: [Vec<LabelSpec>; 4],
    pub(crate) ticks: [SideTicks; 4],
    pub(crate) grids: [SideGrid; 4],
    /// Whether a `copy` read the default data source.
    pub(crate) used_default_data: bool,
}

/// The plotting area.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Frame {
    pub(crate) ht: f64,
    pub(crate) wid: f64,
    pub(crate) sides: [LineStyle; 4],
}

/// A line style, with its spacing for `dotted` and `dashed`, and its colour and
/// width when the program gave them; `None` is the default of what is drawn.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct LineStyle {
    pub(crate) kind: LineKind,
    pub(crate) spacing: Option<f64>,
    pub(crate) paint: Option<Paint>,
    /// The stroke width in scene units, from a `thickness` in points.
    pub(crate) width: Option<f64>,
}

impl LineStyle {
    const fn of(kind: LineKind) -> LineStyle {
        LineStyle {
            kind,
            spacing: None,
            paint: None,
            width: None,
        }
    }
    pub(crate) const SOLID: LineStyle = LineStyle::of(LineKind::Solid);
    pub(crate) const INVIS: LineStyle = LineStyle::of(LineKind::Invis);
    pub(crate) const DOTTED: LineStyle = LineStyle::of(LineKind::Dotted);
}

/// A coordinate system.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct CoordSys {
    pub(crate) name: Option<String>,
    pub(crate) x: AxisSpec,
    pub(crate) y: AxisSpec,
}

/// One axis of a coordinate system.
#[derive(Debug, Clone, PartialEq, Default)]
pub(crate) struct AxisSpec {
    /// The range a `coord` gave, used exactly.
    pub(crate) explicit: Option<(f64, f64)>,
    pub(crate) log: bool,
    /// The `coord` statement that gave the explicit range.
    pub(crate) loc: Option<Location>,
}

/// A value, with where it came from: a data field, or else the source.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Located {
    pub(crate) value: f64,
    pub(crate) loc: Location,
}

/// A point in a coordinate system.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct PointRef {
    pub(crate) coord: usize,
    pub(crate) x: Located,
    pub(crate) y: Located,
    /// Its place in the order the program made points, which layout reports by.
    pub(crate) seq: u64,
}

/// One line of text.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct TextSpec {
    pub(crate) text: String,
    /// `math "…"`: the text is eqn notation.
    pub(crate) math: bool,
    pub(crate) just: Option<Just>,
    /// The size in points: the base size, adjusted by `size`.
    pub(crate) size_pt: f64,
    pub(crate) clipped: bool,
    /// Its colour: `Foreground` unless the string had a `color`.
    pub(crate) paint: Paint,
    /// For `math "…"`: where the string is in the source.
    pub(crate) math_at: Option<MathAt>,
}

/// Where a `math "…"` string is in the source, for rebasing what its hook reports.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct MathAt {
    /// From `math` to the closing quote.
    pub(crate) whole: Span,
    /// The quoted literal, quotes included.
    pub(crate) literal: Span,
}

/// What is drawn at each point of a line.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Marker {
    Bullet,
    Text(TextSpec),
}

/// Something drawn in a coordinate system.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Mark {
    /// One piece of a line: its points, joined in its style.
    Polyline {
        /// The line, numbered in order of first use.
        line: usize,
        points: Vec<PointRef>,
        style: LineStyle,
        marker: Option<Marker>,
    },
    /// Text at a point, one line each.
    Text { at: PointRef, lines: Vec<TextSpec> },
    /// `line` or `arrow`.
    Segment {
        arrow: bool,
        from: PointRef,
        to: PointRef,
        style: LineStyle,
    },
    /// A circle, with its radius in inches, and its fill if it has one.
    Circle {
        at: PointRef,
        radius: f64,
        style: LineStyle,
        fill: Option<Paint>,
    },
    /// A bar: a box with two opposite corners, and its fill if it has one.
    Bar {
        from: PointRef,
        to: PointRef,
        style: LineStyle,
        fill: Option<Paint>,
    },
}

/// A label on a side.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct LabelSpec {
    pub(crate) lines: Vec<TextSpec>,
    /// In inches, x to the right and y up.
    pub(crate) shift: (f64, f64),
}

/// The ticks of a side.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct SideTicks {
    /// The coordinate system of the automatic ticks, if there are any.
    pub(crate) auto: Option<usize>,
    /// In inches: positive is out, negative in.
    pub(crate) len: f64,
    pub(crate) shift: (f64, f64),
    pub(crate) explicit: Vec<TickMark>,
}

/// One tick that the program placed.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct TickMark {
    pub(crate) coord: usize,
    pub(crate) value: f64,
    pub(crate) label: Option<TextSpec>,
    pub(crate) len: f64,
    pub(crate) shift: (f64, f64),
}

/// The grid lines of a side.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct SideGrid {
    pub(crate) lines: Vec<GridLine>,
    /// Automatic lines, if there are any.
    pub(crate) auto: Option<AutoGrid>,
}

/// Grid lines placed automatically.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct AutoGrid {
    pub(crate) coord: usize,
    pub(crate) style: LineStyle,
    /// Whether the lines are labelled.
    pub(crate) labels: bool,
    /// The shift of the labels, in inches.
    pub(crate) shift: (f64, f64),
}

/// One grid line that the program placed.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct GridLine {
    pub(crate) coord: usize,
    pub(crate) value: f64,
    pub(crate) style: LineStyle,
    pub(crate) label: Option<TextSpec>,
    /// The shift of its label, in inches, as for a tick.
    pub(crate) shift: (f64, f64),
}

impl Default for Model {
    fn default() -> Self {
        let ticks = |on: bool| SideTicks {
            auto: on.then_some(0),
            len: TICK_LEN,
            shift: (0.0, 0.0),
            explicit: Vec::new(),
        };
        let grid = || SideGrid {
            lines: Vec::new(),
            auto: None,
        };
        Model {
            frame: Frame {
                ht: 2.0,
                wid: 3.0,
                sides: [LineStyle::SOLID; 4],
            },
            coords: alloc::vec![CoordSys {
                name: None,
                x: AxisSpec::default(),
                y: AxisSpec::default(),
            }],
            marks: Vec::new(),
            labels: Default::default(),
            ticks: [ticks(true), ticks(false), ticks(false), ticks(true)],
            grids: [grid(), grid(), grid(), grid()],
            used_default_data: false,
        }
    }
}

// ---- The compact form that the tests compare against ----

/// The model as text, one line per item, for the tests. The form is stable: a number
/// is Rust's shortest form without a trailing `.0`, a string is quoted as Rust quotes
/// it, and a point in a system other than 0 is written `#n:x,y`.
pub(crate) fn debug_form(m: &Model) -> String {
    let mut out = String::new();
    let f = &m.frame;
    let _ = write!(out, "frame ht {} wid {}", num(f.ht), num(f.wid));
    for (side, style) in SIDES.iter().zip(&f.sides) {
        let _ = write!(out, " {} {}", side_name(*side), style_form(style));
    }
    out.push('\n');
    for (i, c) in m.coords.iter().enumerate() {
        let _ = write!(out, "coord {i}");
        if let Some(name) = &c.name {
            let _ = write!(out, " {name:?}");
        }
        let _ = writeln!(out, " x {} y {}", axis_form(&c.x), axis_form(&c.y));
    }
    for mark in &m.marks {
        out.push_str(&mark_form(mark));
        out.push('\n');
    }
    for (side, labels) in SIDES.iter().zip(&m.labels) {
        for l in labels {
            let _ = writeln!(
                out,
                "label {} shift {}: {}",
                side_name(*side),
                pair(l.shift),
                texts_form(&l.lines)
            );
        }
    }
    for (side, t) in SIDES.iter().zip(&m.ticks) {
        let _ = write!(
            out,
            "ticks {} {} len {} shift {}",
            side_name(*side),
            auto_form(t.auto),
            num(t.len),
            pair(t.shift)
        );
        let marks: Vec<String> = t
            .explicit
            .iter()
            .map(|k| {
                let mut s = format!("{}{}", coord_prefix(k.coord), num(k.value));
                if let Some(label) = &k.label {
                    let _ = write!(s, " {}", text_form(label));
                }
                let _ = write!(s, " len {}", num(k.len));
                if k.shift != (0.0, 0.0) {
                    let _ = write!(s, " shift {}", pair(k.shift));
                }
                s
            })
            .collect();
        if !marks.is_empty() {
            let _ = write!(out, ": {}", marks.join(", "));
        }
        out.push('\n');
    }
    for (side, g) in SIDES.iter().zip(&m.grids) {
        if g.lines.is_empty() && g.auto.is_none() {
            continue;
        }
        let _ = write!(out, "grid {}", side_name(*side));
        match &g.auto {
            None => out.push_str(" off"),
            Some(a) => {
                let _ = write!(out, " auto {} {}", a.coord, style_form(&a.style));
                if !a.labels {
                    out.push_str(" unlabelled");
                }
                if a.shift != (0.0, 0.0) {
                    let _ = write!(out, " shift {}", pair(a.shift));
                }
            }
        }
        let lines: Vec<String> = g
            .lines
            .iter()
            .map(|l| {
                let mut s = format!(
                    "{}{} {}",
                    coord_prefix(l.coord),
                    num(l.value),
                    style_form(&l.style)
                );
                if let Some(label) = &l.label {
                    let _ = write!(s, " {}", text_form(label));
                }
                if l.shift != (0.0, 0.0) {
                    let _ = write!(s, " shift {}", pair(l.shift));
                }
                s
            })
            .collect();
        if !lines.is_empty() {
            let _ = write!(out, ": {}", lines.join(", "));
        }
        out.push('\n');
    }
    if m.used_default_data {
        out.push_str("used default data\n");
    }
    out
}

fn mark_form(mark: &Mark) -> String {
    match mark {
        Mark::Polyline {
            line,
            points,
            style,
            marker,
        } => {
            let marker = match marker {
                None => String::from("nomarker"),
                Some(Marker::Bullet) => String::from("bullet"),
                Some(Marker::Text(t)) => format!("marker {}", text_form(t)),
            };
            let points: Vec<String> = points.iter().map(point_form).collect();
            format!(
                "line {line} {} {marker}: {}",
                style_form(style),
                points.join(" ")
            )
        }
        Mark::Text { at, lines } => format!("text {}: {}", point_form(at), texts_form(lines)),
        Mark::Segment {
            arrow,
            from,
            to,
            style,
        } => format!(
            "{} {} -> {} {}",
            if *arrow { "arrow" } else { "segment" },
            point_form(from),
            point_form(to),
            style_form(style)
        ),
        Mark::Circle {
            at,
            radius,
            style,
            fill,
        } => {
            let mut s = format!(
                "circle {} r {} {}",
                point_form(at),
                num(*radius),
                style_form(style)
            );
            if let Some(f) = fill {
                let _ = write!(s, " fill {}", paint_form(*f));
            }
            s
        }
        Mark::Bar {
            from,
            to,
            style,
            fill,
        } => {
            let mut s = format!(
                "bar {} {} {}",
                point_form(from),
                point_form(to),
                style_form(style)
            );
            if let Some(f) = fill {
                let _ = write!(s, " fill {}", paint_form(*f));
            }
            s
        }
    }
}

fn texts_form(lines: &[TextSpec]) -> String {
    let all: Vec<String> = lines.iter().map(text_form).collect();
    all.join(", ")
}

fn text_form(t: &TextSpec) -> String {
    let mut s = format!("{:?}", t.text);
    if t.math {
        s.push_str(" math");
    }
    if let Some(just) = t.just {
        s.push_str(match just {
            Just::Ljust => " ljust",
            Just::Rjust => " rjust",
            Just::Above => " above",
            Just::Below => " below",
        });
    }
    let _ = write!(s, " {}pt", num(t.size_pt));
    if !t.clipped {
        s.push_str(" unclipped");
    }
    if t.paint != Paint::Role(ColourRole::Foreground) {
        let _ = write!(s, " color {}", paint_form(t.paint));
    }
    s
}

/// A paint as the source writes it: a role word, or `#rrggbb`.
pub(crate) fn paint_form(p: Paint) -> String {
    match p {
        Paint::Rgb(r, g, b) => format!("#{r:02x}{g:02x}{b:02x}"),
        Paint::Role(ColourRole::Foreground) => String::from("fg"),
        Paint::Role(ColourRole::Background) => String::from("bg"),
        Paint::Role(ColourRole::Grid) => String::from("grid"),
        Paint::Role(ColourRole::Muted) => String::from("muted"),
        Paint::Role(ColourRole::Series(n)) => format!("series{}", n % 8 + 1),
    }
}

fn point_form(p: &PointRef) -> String {
    format!(
        "{}{},{}",
        coord_prefix(p.coord),
        num(p.x.value),
        num(p.y.value)
    )
}

fn coord_prefix(coord: usize) -> String {
    if coord == 0 {
        String::new()
    } else {
        format!("#{coord}:")
    }
}

fn auto_form(auto: Option<usize>) -> String {
    match auto {
        None => String::from("off"),
        Some(c) => format!("auto {c}"),
    }
}

fn axis_form(a: &AxisSpec) -> String {
    let mut s = match a.explicit {
        None => String::from("auto"),
        Some((lo, hi)) => format!("{}..{}", num(lo), num(hi)),
    };
    if a.log {
        s.push_str(" log");
    }
    s
}

fn style_form(style: &LineStyle) -> String {
    let kind = match style.kind {
        LineKind::Solid => "solid",
        LineKind::Invis => "invis",
        LineKind::Dotted => "dotted",
        LineKind::Dashed => "dashed",
    };
    let mut out = match style.spacing {
        None => String::from(kind),
        Some(s) => format!("{kind} {}", num(s)),
    };
    if let Some(p) = style.paint {
        let _ = write!(out, " color {}", paint_form(p));
    }
    if let Some(w) = style.width {
        let _ = write!(out, " width {}", num(w));
    }
    out
}

pub(crate) fn side_name(side: Side) -> &'static str {
    match side {
        Side::Left => "left",
        Side::Right => "right",
        Side::Top => "top",
        Side::Bottom => "bot",
    }
}

fn pair((x, y): (f64, f64)) -> String {
    format!("{},{}", num(x), num(y))
}

/// Rust's shortest round-trip form, without a trailing `.0`.
fn num(v: f64) -> String {
    let s = format!("{v:?}");
    match s.strip_suffix(".0") {
        Some(t) => String::from(t),
        None => s,
    }
}

//! The syntax tree that [`parse`](crate::parse::parse) builds from the expanded tokens.
//!
//! Every statement and expression keeps a span of the source. A token that came from a
//! data field has no span of its own, so the span used for it is the `$n` it replaced,
//! and an expression that is just such a token also keeps the field's location in
//! [`Expr::data`]. This module is public for the sake of the tests and the later stages
//! of this crate, and is not part of the API.

use crate::lex::{RawRow, Token};
use alloc::boxed::Box;
use alloc::rc::Rc;
use alloc::string::String;
use alloc::vec::Vec;
use figure_base::{Location, Paint, Span};

/// A whole program: its statements in order.
#[derive(Debug, Clone, PartialEq)]
pub struct Program {
    /// The statements.
    pub stmts: Vec<Stmt>,
}

/// One statement, with the span from its first token to its last.
#[derive(Debug, Clone, PartialEq)]
pub struct Stmt {
    /// What it is.
    pub kind: StmtKind,
    /// Where it is.
    pub span: Span,
}

/// A side of the frame. `bot` and `bottom` are both `Bottom`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
    /// `left`.
    Left,
    /// `right`.
    Right,
    /// `top`.
    Top,
    /// `bot` or `bottom`.
    Bottom,
}

/// The style of a line.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LineKind {
    /// `solid`.
    Solid,
    /// `invis` or `invisible`.
    Invis,
    /// `dotted`.
    Dotted,
    /// `dashed`.
    Dashed,
}

/// A line description: a style, with the spacing that may follow `dotted` or
/// `dashed`, a `color`, a `thickness` and, on `circle` (and `bar`), a `fill`, in any
/// order. Each part not given is `None` and keeps the statement's default; a part
/// given twice takes the later.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct LineDesc {
    /// The style.
    pub kind: Option<LineKind>,
    /// The spacing, in inches.
    pub spacing: Option<Expr>,
    /// `color C` or `colour C`.
    pub colour: Option<Paint>,
    /// `thickness e`, in points.
    pub thickness: Option<Expr>,
    /// `fill F` or `fillcolor F`.
    pub fill: Option<Fill>,
}

impl LineDesc {
    /// `self` with each part that `later` gives replaced by `later`'s.
    pub fn then(self, later: LineDesc) -> LineDesc {
        let restyled = later.kind.is_some();
        LineDesc {
            kind: later.kind.or(self.kind),
            spacing: if restyled {
                later.spacing
            } else {
                self.spacing
            },
            colour: later.colour.or(self.colour),
            thickness: later.thickness.or(self.thickness),
            fill: later.fill.or(self.fill),
        }
    }
}

/// The way a `bar` gives its place.
#[derive(Debug, Clone, PartialEq)]
pub enum BarForm {
    /// `up|right [coord] offset ht h [wid w] [base b]`.
    Offset {
        /// `right` rather than `up`.
        right: bool,
        /// The coordinate system.
        coord: Option<String>,
        /// The position across the bar's width.
        offset: Expr,
        /// The extent along the bar, from its base.
        ht: Expr,
        /// The width, in data units of the offset axis; 1 if none.
        wid: Option<Expr>,
        /// The base; 0 if none.
        base: Option<Expr>,
    },
    /// `point, point`: two opposite corners.
    Corners(Point, Point),
}

/// What a `fill` gives.
#[derive(Debug, Clone, PartialEq)]
pub enum Fill {
    /// A role word or a colour string, checked when parsed.
    Paint(Paint),
    /// A number from 0 (white) to 1 (black), a grey as pic shades.
    Shade(Expr),
}

/// How a string is placed against its point.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Just {
    /// `ljust`.
    Ljust,
    /// `rjust`.
    Rjust,
    /// `above`.
    Above,
    /// `below`.
    Below,
}

/// How a `size` is given.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SizeRel {
    /// `size e`: the size itself.
    Abs,
    /// `size +e`: larger than the base by `e`.
    Plus,
    /// `size -e`: smaller than the base by `e`.
    Minus,
}

/// The modifiers after a string. `aligned` and `unaligned` are accepted and dropped.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct StrMod {
    /// `ljust`, `rjust`, `above` or `below`; the last one given.
    pub just: Option<Just>,
    /// `size`, in points.
    pub size: Option<(SizeRel, Expr)>,
    /// `clipped` is `Some(true)` and `unclipped` `Some(false)`.
    pub clipped: Option<bool>,
    /// `color C` or `colour C`: the colour of the text.
    pub colour: Option<Paint>,
}

/// A string in a place that takes one, with its modifiers.
#[derive(Debug, Clone, PartialEq)]
pub struct StrExpr {
    /// What it is.
    pub kind: StrKind,
    /// Its modifiers.
    pub mods: StrMod,
    /// From its first token to its last modifier.
    pub span: Span,
}

/// What a string is.
#[derive(Debug, Clone, PartialEq)]
pub enum StrKind {
    /// `"…"`.
    Lit(String),
    /// `math "…"`, whose content is eqn notation, and the span of the quoted literal.
    Math(String, Span),
    /// `sprintf(format, args…)`.
    Sprintf(Expr, Vec<Expr>),
}

/// A point: an optional coordinate system, and `x, y` or `(x, y)`.
#[derive(Debug, Clone, PartialEq)]
pub struct Point {
    /// The coordinate system, named by an earlier `coord`.
    pub coord: Option<String>,
    /// The x value.
    pub x: Expr,
    /// The y value.
    pub y: Expr,
}

/// The direction of a [`Shift`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShiftDir {
    /// `left`.
    Left,
    /// `right`.
    Right,
    /// `up`.
    Up,
    /// `down`.
    Down,
}

/// `up`, `down`, `left` or `right`, and a distance in inches.
#[derive(Debug, Clone, PartialEq)]
pub struct Shift {
    /// The direction.
    pub dir: ShiftDir,
    /// The distance.
    pub amount: Expr,
}

/// How a `by` steps.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StepOp {
    /// `by e` or `by + e`.
    Add,
    /// `by - e`.
    Sub,
    /// `by * e`.
    Mul,
    /// `by / e`.
    Div,
}

/// Where ticks or grid lines go.
#[derive(Debug, Clone, PartialEq)]
// One is built per `ticks` or `grid` statement, which is itself as large, so boxing
// the range would save nothing.
#[allow(clippy::large_enum_variant)]
pub enum TickSpec {
    /// `on [coord]` or `auto [coord]`: chosen automatically.
    Auto {
        /// The coordinate system.
        coord: Option<String>,
    },
    /// `at [coord] e [str], …`: at the values given, each with an optional label.
    At {
        /// The coordinate system.
        coord: Option<String>,
        /// The values and their labels.
        list: Vec<(Expr, Option<StrExpr>)>,
    },
    /// `from [coord] e to e [by [op] e] [str]`: a range, with a format for the labels.
    Range {
        /// The coordinate system.
        coord: Option<String>,
        /// The first value.
        from: Expr,
        /// The bound.
        to: Expr,
        /// The step; `None` is `+ 1`.
        by: Option<(StepOp, Expr)>,
        /// The format of the labels.
        format: Option<StrExpr>,
    },
}

/// What a `print` prints.
#[derive(Debug, Clone, PartialEq)]
pub enum PrintArg {
    /// A number.
    Expr(Expr),
    /// A string: a literal or a `sprintf`.
    Str(StrExpr),
}

/// What a statement is. The grammar of each is in the plan of stage B2, Task 3.
#[derive(Debug, Clone, PartialEq)]
pub enum StmtKind {
    /// `frame [desc] [ht e] [wid e] [side desc]…`, in any order.
    Frame {
        /// The style of all four sides.
        desc: Option<LineDesc>,
        /// The height, in inches.
        ht: Option<Expr>,
        /// The width, in inches.
        wid: Option<Expr>,
        /// The style of a side, in order.
        sides: Vec<(Side, LineDesc)>,
    },
    /// `coord [name] [x e, e] [y e, e] [log x | log y | log log]`.
    Coord {
        /// The name, or `None` for the default system.
        name: Option<String>,
        /// The x range.
        x: Option<(Expr, Expr)>,
        /// The y range.
        y: Option<(Expr, Expr)>,
        /// `log x` or `log log`.
        log_x: bool,
        /// `log y` or `log log`.
        log_y: bool,
    },
    /// `draw [name] [desc] [str]`, or `new`.
    Draw {
        /// The line's name, or `None` for the unnamed line.
        name: Option<String>,
        /// Its style.
        desc: Option<LineDesc>,
        /// The marker at each point.
        marker: Option<StrExpr>,
    },
    /// `next [name] at point [desc]`.
    Next {
        /// The line's name.
        name: Option<String>,
        /// The point.
        at: Point,
        /// The style of the piece up to the point.
        desc: Option<LineDesc>,
    },
    /// `str [, str]… at point`. The commas are optional.
    PlotStrings {
        /// The strings, one line each.
        strings: Vec<StrExpr>,
        /// The point.
        at: Point,
    },
    /// `plot e [str] at point`.
    PlotValue {
        /// The value.
        value: Expr,
        /// Its format.
        format: Option<StrExpr>,
        /// The point.
        at: Point,
    },
    /// `label side str [, str]… [shift]`. The commas are optional.
    Label {
        /// The side.
        side: Side,
        /// The strings, one line each.
        strings: Vec<StrExpr>,
        /// The shift.
        shift: Option<Shift>,
    },
    /// `ticks [side] [in | out [e]] [shift] [off | on … | auto … | at … | from …]`.
    Ticks {
        /// The side.
        side: Option<Side>,
        /// `in` or `out` (`true`), with a length in inches.
        dir: Option<(bool, Option<Expr>)>,
        /// The shift.
        shift: Option<Shift>,
        /// Where the ticks go.
        spec: Option<TickSpec>,
        /// `off`.
        off: bool,
    },
    /// `grid side [ticks off] [desc] [shift] [on … | auto … | at … | from …]`.
    Grid {
        /// The side.
        side: Side,
        /// `ticks off`: no tick labels.
        ticks_off: bool,
        /// The style of the lines.
        desc: Option<LineDesc>,
        /// The shift.
        shift: Option<Shift>,
        /// Where the lines go.
        spec: Option<TickSpec>,
    },
    /// `line [desc] from point to point [desc]`, or `arrow`. The later desc wins.
    Line {
        /// `arrow`.
        arrow: bool,
        /// The start.
        from: Point,
        /// The end.
        to: Point,
        /// The style.
        desc: Option<LineDesc>,
    },
    /// `circle at point [radius e] [desc]`.
    Circle {
        /// The centre.
        at: Point,
        /// The radius, in inches.
        radius: Option<Expr>,
        /// The style.
        desc: Option<LineDesc>,
    },
    /// `bar up|right [coord] e ht e [wid e] [base e] [desc]`, or `bar point, point [desc]`.
    Bar {
        /// Where the bar is.
        form: BarForm,
        /// The style and the fill.
        desc: Option<LineDesc>,
    },
    /// `copy [str] [until str] [thru { tokens }]`, with the raw lines that follow it.
    Copy {
        /// The data source, with the span of its quoted name.
        name: Option<(String, Span)>,
        /// The field that ends the rows.
        until: Option<String>,
        /// The template, without its braces.
        thru: Option<Vec<Token>>,
        /// The raw lines after a `copy until`, shared with each run of the statement.
        rows: Option<Rc<[RawRow]>>,
    },
    /// `data "name"`, with its raw lines.
    Data {
        /// The block's name.
        name: String,
        /// Its rows, shared with each `copy` that reads them.
        rows: Rc<[RawRow]>,
    },
    /// `for name from e to e [by [op] e] [do] { stmts }`, with `=` for `from` allowed.
    For {
        /// The variable.
        var: String,
        /// The first value.
        from: Expr,
        /// The bound.
        to: Expr,
        /// The step; `None` is `+ 1`.
        by: Option<(StepOp, Expr)>,
        /// The body.
        body: Vec<Stmt>,
    },
    /// `if e then { stmts } [else { stmts }]`.
    If {
        /// The condition.
        cond: Expr,
        /// The statements run when it holds.
        then: Vec<Stmt>,
        /// The statements run when it does not.
        els: Option<Vec<Stmt>>,
    },
    /// `a = b = e`.
    Assign {
        /// The variables, in order.
        names: Vec<String>,
        /// The value.
        value: Expr,
    },
    /// `print e` or `print str`.
    Print(PrintArg),
    /// `srand(e)`.
    Srand(Expr),
    /// A line of numbers, each with its span: `1 -2, 3`.
    Numbers(Vec<(f64, Span)>),
}

/// An expression.
#[derive(Debug, Clone, PartialEq)]
pub struct Expr {
    /// What it is.
    pub kind: ExprKind,
    /// From its first token to its last.
    pub span: Span,
    /// The data field, when the expression is exactly one token from one, perhaps in
    /// parentheses: `Location::Data` for a data source, or the field's span for a raw
    /// row of the source.
    pub data: Option<Location>,
}

/// What an expression is.
#[derive(Debug, Clone, PartialEq)]
pub enum ExprKind {
    /// A number.
    Num(f64),
    /// A variable.
    Var(String),
    /// A string, allowed only as an operand of `==` or `!=`, as the argument of
    /// `strlen` or as an argument of `sprintf` (or anywhere when it is a data field,
    /// which the interpreter then refuses where a number is needed). It is boxed, since
    /// a string holds expressions.
    Str(Box<StrExpr>),
    /// `-e`.
    Neg(Box<Expr>),
    /// `!e`.
    Not(Box<Expr>),
    /// `a op b`, with the span of the operator.
    Bin(BinOp, Span, Box<Expr>, Box<Expr>),
    /// A call of a built-in function.
    Call(Func, Vec<Expr>),
    /// `sprintf(format, args…)`, a string value.
    Sprintf(Box<Expr>, Vec<Expr>),
}

/// A binary operator.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BinOp {
    /// `||`.
    Or,
    /// `&&`.
    And,
    /// `==`.
    Eq,
    /// `!=`.
    Ne,
    /// `<`.
    Lt,
    /// `<=`.
    Le,
    /// `>`.
    Gt,
    /// `>=`.
    Ge,
    /// `+`.
    Add,
    /// `-`.
    Sub,
    /// `*`.
    Mul,
    /// `/`.
    Div,
    /// `%`, the remainder with the sign of the dividend, as C's `fmod`.
    Rem,
    /// `^`.
    Pow,
}

/// A built-in function, other than `sprintf`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Func {
    /// `log`, base 10.
    Log,
    /// `exp`, 10 to the power.
    Exp,
    /// `int`, towards zero.
    Int,
    /// `sin`.
    Sin,
    /// `cos`.
    Cos,
    /// `sqrt`.
    Sqrt,
    /// `rand()`.
    Rand,
    /// `floor`.
    Floor,
    /// `ceil`.
    Ceil,
    /// `ln`.
    Ln,
    /// `eexp`, e to the power.
    Eexp,
    /// `atan2(y, x)`.
    Atan2,
    /// `min(a, b)`.
    Min,
    /// `max(a, b)`.
    Max,
    /// `strlen(s)`.
    Strlen,
}

impl Func {
    /// The function a name calls, if any.
    pub fn from_name(name: &str) -> Option<Func> {
        Some(match name {
            "log" => Func::Log,
            "exp" => Func::Exp,
            "int" => Func::Int,
            "sin" => Func::Sin,
            "cos" => Func::Cos,
            "sqrt" => Func::Sqrt,
            "rand" => Func::Rand,
            "floor" => Func::Floor,
            "ceil" => Func::Ceil,
            "ln" => Func::Ln,
            "eexp" => Func::Eexp,
            "atan2" => Func::Atan2,
            "min" => Func::Min,
            "max" => Func::Max,
            "strlen" => Func::Strlen,
            _ => return None,
        })
    }

    /// The number of arguments it takes.
    pub fn arity(self) -> usize {
        match self {
            Func::Rand => 0,
            Func::Atan2 | Func::Min | Func::Max => 2,
            _ => 1,
        }
    }
}

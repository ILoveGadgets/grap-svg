//! The interpreter: runs a [`Program`] and collects the [`Model`] that layout draws.
//!
//! Every statement executed, every iteration of a `for` and every row that `copy`
//! reads counts one step against `max_steps`. Every point of a mark, line of text, tick
//! and grid line, every `bar` (one item, though its path has four points), and every
//! `print`, counts one item against `max_items`. Either limit
//! is reported at the statement running, or at the outermost `for` or `copy` around
//! it, so that a runaway loop is reported at the loop.

mod axes;
mod copy;
mod expr;

use crate::ast::{
    BarForm, Expr, Fill, LineDesc, Point, PrintArg, Program, Shift, ShiftDir, Side, StepOp, Stmt,
    StmtKind, StrExpr,
};
use crate::codes;
use crate::data::DataSource;
use crate::lex::{KEYWORDS, RawRow};
use crate::model::{
    AxisSpec, CIRCLE_RADIUS, CoordSys, LabelSpec, LineStyle, Located, Mark, Marker, Model,
    PointRef, TextSpec,
};
use alloc::collections::{BTreeMap, BTreeSet};
use alloc::format;
use alloc::rc::Rc;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;
use expr::{Value, g, loc_of};
use figure_base::rand::SplitMix64;
use figure_base::{Code, Diagnostic, Limits, Location, Origin, Paint, Severity, Span, math};

pub(crate) type Res<T> = Result<T, Diagnostic>;

/// What a run needs besides the program and its data.
pub(crate) struct RunCtx<'a> {
    pub(crate) limits: Limits,
    /// The base size of text, in points.
    pub(crate) font_size: f64,
    /// Variables assigned before the first statement.
    pub(crate) variables: &'a [(&'a str, f64)],
    /// The tokens the expander charged against `max_tokens`, which the rows that `copy`
    /// substitutes go on charging.
    pub(crate) tokens: u32,
}

/// Runs `program`, giving the model and the warnings and notes, or the error and the
/// warnings and notes before it.
pub(crate) fn run(
    program: &Program,
    data: &dyn DataSource,
    ctx: &RunCtx<'_>,
) -> Result<(Model, Vec<Diagnostic>), Vec<Diagnostic>> {
    let mut interp = Interp::new(data, ctx);
    let result = interp
        .preset(ctx.variables)
        .and_then(|()| interp.run_stmts(&program.stmts));
    match result {
        Ok(()) => Ok((interp.model, interp.warnings)),
        Err(d) => {
            let mut all = interp.warnings;
            all.push(d);
            Err(all)
        }
    }
}

/// A diagnostic of severity `Error` at `loc`.
pub(crate) fn at(code: Code, loc: Location, message: impl Into<String>) -> Diagnostic {
    let mut d = Diagnostic::error(code, Origin(0), Span { start: 0, end: 0 }, message);
    d.location = loc;
    d
}

fn source(span: Span) -> Location {
    Location::Source {
        origin: Origin(0),
        span,
    }
}

/// `base` with each part that `d` gives replaced, `spacing` and `width` being what
/// `d`'s expressions evaluated to.
fn merge_style(
    d: &LineDesc,
    (spacing, width): (Option<f64>, Option<f64>),
    base: LineStyle,
) -> LineStyle {
    LineStyle {
        kind: d.kind.unwrap_or(base.kind),
        spacing: if d.kind.is_some() {
            spacing
        } else {
            base.spacing
        },
        paint: d.colour.or(base.paint),
        width: width.or(base.width),
    }
}

/// What the interpreter knows of a line.
struct LineState {
    style: LineStyle,
    marker: Option<Marker>,
    /// Whether a `draw` has named it.
    drawn: bool,
    /// The mark of the piece that the next point joins, if it is open.
    piece: Option<usize>,
    /// The last point, which starts a piece that follows one a `next` styled.
    last: Option<PointRef>,
}

/// The state of one run.
pub(crate) struct Interp<'a> {
    /// The data, for `copy`.
    pub(crate) data: &'a dyn DataSource,
    pub(crate) limits: Limits,
    font_size: f64,
    pub(crate) model: Model,
    vars: BTreeMap<String, f64>,
    rng: SplitMix64,
    lines: Vec<LineState>,
    /// Each line's place in `lines`, by name, so that a name is found in log time.
    line_index: BTreeMap<Option<String>, usize>,
    steps: u64,
    items: u64,
    /// The statement running.
    stmt: Span,
    /// The outermost `for` or `copy` running, if any.
    outer_loop: Option<Span>,
    /// The tokens charged against `max_tokens`, by the expander and by `copy`.
    tokens: u32,
    /// The points made so far, which numbers each point in program order.
    points: u64,
    /// The number lines read so far, from the source or a `copy` without `thru`: the x
    /// of a line of one number.
    pub(crate) number_lines: f64,
    /// The inline `data` blocks that have run, by name.
    blocks: BTreeMap<String, Rc<[RawRow]>>,
    /// The `copy` statements running, one inside another's `thru`.
    copy_depth: u32,
    pub(crate) warnings: Vec<Diagnostic>,
    /// The warnings given, by code and span, each of which is given once.
    warned: BTreeSet<(&'static str, u32, u32)>,
}

impl<'a> Interp<'a> {
    pub(crate) fn new(data: &'a dyn DataSource, ctx: &RunCtx<'_>) -> Interp<'a> {
        Interp {
            data,
            limits: ctx.limits.clone(),
            font_size: ctx.font_size,
            model: Model::default(),
            vars: BTreeMap::new(),
            rng: SplitMix64::new(0),
            lines: Vec::new(),
            line_index: BTreeMap::new(),
            steps: 0,
            items: 0,
            stmt: Span { start: 0, end: 0 },
            outer_loop: None,
            tokens: ctx.tokens,
            points: 0,
            number_lines: 0.0,
            blocks: BTreeMap::new(),
            copy_depth: 0,
            warnings: Vec::new(),
            warned: BTreeSet::new(),
        }
    }

    /// Assigns the caller's variables.
    fn preset(&mut self, variables: &[(&str, f64)]) -> Res<()> {
        for &(name, value) in variables {
            let identifier = name
                .chars()
                .next()
                .is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
                && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_');
            let message = if !identifier {
                format!("the variable name {name:?} is not a name grap can use")
            } else if KEYWORDS.contains(&name) {
                format!("the variable {name} is named by a keyword")
            } else if !value.is_finite() {
                format!("the value of the variable {name} is not a finite number")
            } else {
                self.vars.insert(String::from(name), value);
                continue;
            };
            return Err(at(
                codes::BAD_VARIABLE,
                source(Span { start: 0, end: 0 }),
                message,
            ));
        }
        Ok(())
    }

    /// The names of the coordinate systems declared so far, as `parse_with` takes them.
    pub(crate) fn coord_names(&self) -> Vec<&str> {
        self.model
            .coords
            .iter()
            .filter_map(|c| c.name.as_deref())
            .collect()
    }

    /// Runs `stmts` in the current scope.
    ///
    /// The blocks of `for` and `if` are kept on a stack of their own rather than run by
    /// recursion, so that blocks nested to `max_depth` cannot overflow the stack.
    pub(crate) fn run_stmts(&mut self, stmts: &[Stmt]) -> Res<()> {
        let outer_loop = self.outer_loop;
        let result = self.run_blocks(stmts);
        self.outer_loop = outer_loop;
        result
    }

    /// A `copy` in a `copy … thru` row runs by recursion through here, so this frame
    /// is kept small: [`Interp::advance`] runs every statement other than `copy`.
    fn run_blocks(&mut self, stmts: &[Stmt]) -> Res<()> {
        let mut open = alloc::vec![Block::List(stmts.iter())];
        while let Some(s) = self.advance(&mut open)? {
            if let StmtKind::Copy {
                name,
                until,
                thru,
                rows,
            } = &s.kind
            {
                self.copy(name, until, thru, rows, s.span)?;
            }
        }
        Ok(())
    }

    /// Runs the blocks in `open` up to the next `copy`, which it gives, or to their end.
    #[inline(never)]
    fn advance<'p>(&mut self, open: &mut Vec<Block<'p>>) -> Res<Option<&'p Stmt>> {
        while let Some(top) = open.last_mut() {
            match top {
                Block::List(rest) => {
                    let Some(s) = rest.next() else {
                        open.pop();
                        continue;
                    };
                    if let StmtKind::Copy { .. } = s.kind {
                        return Ok(Some(s));
                    }
                    if let Some(block) = self.begin(s)? {
                        open.push(block);
                    }
                }
                Block::Loop {
                    var,
                    steps,
                    body,
                    outermost,
                } => {
                    let Some(v) = steps.next() else {
                        if *outermost {
                            self.outer_loop = None;
                        }
                        open.pop();
                        continue;
                    };
                    let body: &'p [Stmt] = body;
                    self.vars.insert(String::from(*var), v);
                    self.step()?;
                    open.push(Block::List(body.iter()));
                }
            }
        }
        Ok(None)
    }

    /// Counts the step of `s`, a statement other than `copy`, and runs it, or gives the
    /// block it opens.
    #[inline(never)]
    fn begin<'p>(&mut self, s: &'p Stmt) -> Res<Option<Block<'p>>> {
        self.stmt = s.span;
        self.step()?;
        Ok(match &s.kind {
            StmtKind::For {
                var,
                from,
                to,
                by,
                body,
            } => {
                let steps = self.stepper(from, to, by.as_ref())?;
                let outermost = self.outer_loop.is_none();
                if outermost {
                    self.outer_loop = Some(s.span);
                }
                Some(Block::Loop {
                    var,
                    steps,
                    body,
                    outermost,
                })
            }
            StmtKind::If { cond, then, els } => {
                if self.holds(cond)? {
                    Some(Block::List(then.iter()))
                } else {
                    els.as_ref().map(|els| Block::List(els.iter()))
                }
            }
            _ => {
                self.run_simple(s)?;
                None
            }
        })
    }

    /// Whether the condition of an `if` holds.
    fn holds(&mut self, cond: &Expr) -> Res<bool> {
        match self.eval(cond)? {
            Value::Num(v) => Ok(v != 0.0),
            s if cond.data.is_some() => self.number(s, cond).map(|v| v != 0.0),
            Value::Str(_) => Err(at(
                codes::TYPE,
                loc_of(cond),
                "a condition must be a number, not a string",
            )),
        }
    }

    /// Where a limit is reported: the outermost `for` or `copy`, or else the statement.
    fn limit_at(&self) -> Location {
        source(self.outer_loop.unwrap_or(self.stmt))
    }

    fn step(&mut self) -> Res<()> {
        self.steps += 1;
        if self.steps > self.limits.max_steps {
            return Err(at(
                codes::LIMIT_STEPS,
                self.limit_at(),
                "the program runs more steps than the limit allows",
            ));
        }
        Ok(())
    }

    fn item(&mut self) -> Res<()> {
        self.items += 1;
        if self.items > u64::from(self.limits.max_items) {
            return Err(at(
                codes::LIMIT_ITEMS,
                self.limit_at(),
                "the graph has more items than the limit allows",
            ));
        }
        Ok(())
    }

    /// The next point's number in program order.
    pub(crate) fn next_seq(&mut self) -> u64 {
        self.points += 1;
        self.points
    }

    /// A warning at `span`, unless the same one was given there already.
    pub(crate) fn warn_once(&mut self, code: Code, span: Span, message: &str) {
        if self.warned.insert((code.0, span.start, span.end)) {
            let mut d = Diagnostic::error(code, Origin(0), span, message);
            d.severity = Severity::Warning;
            self.warnings.push(d);
        }
    }

    /// Runs a statement other than `for` and `if`.
    fn run_simple(&mut self, s: &Stmt) -> Res<()> {
        match &s.kind {
            StmtKind::Frame {
                desc,
                ht,
                wid,
                sides,
            } => self.frame(desc.as_ref(), ht.as_ref(), wid.as_ref(), sides),
            StmtKind::Coord {
                name,
                x,
                y,
                log_x,
                log_y,
            } => self.coord(name.as_deref(), x.as_ref(), y.as_ref(), *log_x, *log_y),
            StmtKind::Draw { name, desc, marker } => {
                self.draw(name.as_deref(), desc.as_ref(), marker.as_ref())
            }
            StmtKind::Next { name, at, desc } => {
                let p = self.point(at)?;
                let line = self.line(name.as_deref());
                // A described piece is drawn: in the line's style, or solid where that
                // is invisible, so that `next at p color "red"` draws a red step.
                let mut base = self.lines[line].style;
                if base.kind == crate::ast::LineKind::Invis {
                    base.kind = crate::ast::LineKind::Solid;
                    base.spacing = None;
                }
                let style = desc.as_ref().map(|d| self.style(d, base)).transpose()?;
                self.add_point(line, p, style)
            }
            StmtKind::PlotStrings { strings, at } => {
                let lines = self.texts(strings)?;
                let at = self.point(at)?;
                self.model.marks.push(Mark::Text { at, lines });
                Ok(())
            }
            StmtKind::PlotValue { value, format, at } => {
                let v = self.num(value)?;
                let text = self.formatted(format.as_ref(), v)?;
                self.item()?;
                let at = self.point(at)?;
                self.model.marks.push(Mark::Text {
                    at,
                    lines: vec![text],
                });
                Ok(())
            }
            StmtKind::Label {
                side,
                strings,
                shift,
            } => {
                let lines = self.texts(strings)?;
                let shift = self.shift(shift.as_ref())?;
                self.model.labels[*side as usize].push(LabelSpec { lines, shift });
                Ok(())
            }
            StmtKind::Ticks {
                side,
                dir,
                shift,
                spec,
                off,
            } => self.ticks(*side, dir.as_ref(), shift.as_ref(), spec.as_ref(), *off),
            StmtKind::Grid {
                side,
                ticks_off,
                desc,
                shift,
                spec,
            } => self.grid(
                *side,
                *ticks_off,
                desc.as_ref(),
                shift.as_ref(),
                spec.as_ref(),
            ),
            StmtKind::Line {
                arrow,
                from,
                to,
                desc,
            } => {
                let from = self.point(from)?;
                let to = self.point(to)?;
                let style = self.style_or(desc.as_ref(), LineStyle::SOLID)?;
                self.item()?;
                self.model.marks.push(Mark::Segment {
                    arrow: *arrow,
                    from,
                    to,
                    style,
                });
                Ok(())
            }
            StmtKind::Circle { at, radius, desc } => {
                let at = self.point(at)?;
                let radius = match radius {
                    Some(e) => self.size(e, true, "a circle's radius")?,
                    None => CIRCLE_RADIUS,
                };
                let style = self.style_or(desc.as_ref(), LineStyle::SOLID)?;
                let fill = match desc.as_ref().and_then(|d| d.fill.as_ref()) {
                    Some(f) => Some(self.fill(f)?),
                    None => None,
                };
                self.item()?;
                self.model.marks.push(Mark::Circle {
                    at,
                    radius,
                    style,
                    fill,
                });
                Ok(())
            }
            StmtKind::Bar { form, desc } => {
                let (from, to) = self.bar_corners(form)?;
                let style = self.style_or(desc.as_ref(), LineStyle::SOLID)?;
                let fill = match desc.as_ref().and_then(|d| d.fill.as_ref()) {
                    Some(f) => Some(self.fill(f)?),
                    None => None,
                };
                self.item()?;
                self.model.marks.push(Mark::Bar {
                    from,
                    to,
                    style,
                    fill,
                });
                Ok(())
            }
            StmtKind::Data { name, rows } => {
                self.data_block(name, rows);
                Ok(())
            }
            StmtKind::For { .. } | StmtKind::If { .. } | StmtKind::Copy { .. } => Ok(()),
            StmtKind::Assign { names, value } => {
                let v = self.num(value)?;
                for n in names {
                    self.vars.insert(n.clone(), v);
                }
                Ok(())
            }
            StmtKind::Print(arg) => self.print(arg, s.span),
            StmtKind::Srand(e) => {
                let t = math::trunc(self.num(e)?);
                // 2^63; an f64 within [-2^63, 2^63) converts to an i64 exactly.
                let limit = 9_223_372_036_854_775_808.0;
                if !(-limit..limit).contains(&t) {
                    return Err(at(
                        codes::BAD_SEED,
                        loc_of(e),
                        "srand needs a value from -2^63 up to but not including 2^63",
                    ));
                }
                self.rng = SplitMix64::new(t as i64 as u64);
                Ok(())
            }
            StmtKind::Numbers(nums) => {
                let nums: Vec<(f64, Location)> =
                    nums.iter().map(|&(v, span)| (v, source(span))).collect();
                self.numbers(&nums)
            }
        }
    }

    // ---- Values in statements ----

    /// The value of `e`, a size, which must be above 0, or at least 0 when `zero` is
    /// allowed.
    fn size(&mut self, e: &Expr, zero: bool, what: &str) -> Res<f64> {
        let v = self.num(e)?;
        if v > 0.0 || (zero && v == 0.0) {
            return Ok(v);
        }
        let bound = if zero { "at least 0" } else { "above 0" };
        Err(at(
            codes::BAD_SIZE,
            loc_of(e),
            format!("{what} must be {bound}"),
        ))
    }

    /// The style `d` describes, each part it does not give taken from `base`. A new
    /// style word brings its own spacing.
    fn style(&mut self, d: &LineDesc, base: LineStyle) -> Res<LineStyle> {
        let values = self.style_values(d)?;
        Ok(merge_style(d, values, base))
    }

    /// The spacing and width that `d`'s expressions give, evaluated once, to be merged
    /// into one base or several by [`merge_style`].
    fn style_values(&mut self, d: &LineDesc) -> Res<(Option<f64>, Option<f64>)> {
        let spacing = d
            .spacing
            .as_ref()
            .map(|e| self.size(e, false, "the spacing of a line style"))
            .transpose()?;
        let width = d
            .thickness
            .as_ref()
            .map(|e| {
                self.size(e, false, "a line's thickness")
                    .map(|t| t * 96.0 / 72.0)
            })
            .transpose()?;
        Ok((spacing, width))
    }

    /// The two opposite corners of a bar. A corner made of the offset, width, base
    /// and height is located at the expression that gave it its value.
    fn bar_corners(&mut self, form: &BarForm) -> Res<(PointRef, PointRef)> {
        let (right, coord, offset, ht, wid, base) = match form {
            BarForm::Corners(a, b) => return Ok((self.point(a)?, self.point(b)?)),
            BarForm::Offset {
                right,
                coord,
                offset,
                ht,
                wid,
                base,
            } => (*right, coord, offset, ht, wid, base),
        };
        let coord = self.coord_index(coord.as_deref())?;
        let off = self.located(offset)?;
        let high = self.located(ht)?;
        let w = match wid {
            Some(e) => self.size(e, false, "a bar's width")?,
            None => 1.0,
        };
        let base = match base {
            Some(e) => self.located(e)?,
            None => Located {
                value: 0.0,
                loc: source(self.stmt),
            },
        };
        let sum = |a: f64, b: f64, loc: &Location| -> Res<Located> {
            let value = a + b;
            if value.is_finite() {
                Ok(Located {
                    value,
                    loc: loc.clone(),
                })
            } else {
                Err(at(
                    codes::NOT_FINITE,
                    loc.clone(),
                    "a corner of the bar is not a finite number",
                ))
            }
        };
        let half = w / 2.0;
        let across = (
            sum(off.value, -half, &off.loc)?,
            sum(off.value, half, &off.loc)?,
        );
        let along = (base.clone(), sum(base.value, high.value, &high.loc)?);
        let (seq_a, seq_b) = (self.next_seq(), self.next_seq());
        let corner = |across: Located, along: Located, seq: u64| {
            let (x, y) = if right {
                (along, across)
            } else {
                (across, along)
            };
            PointRef { coord, x, y, seq }
        };
        Ok((
            corner(across.0, along.0, seq_a),
            corner(across.1, along.1, seq_b),
        ))
    }

    fn style_or(&mut self, d: Option<&LineDesc>, default: LineStyle) -> Res<LineStyle> {
        d.map_or(Ok(default), |d| self.style(d, default))
    }

    /// The fill a `fill` gives: its colour, or the grey of its shade, which must be
    /// in [0, 1].
    fn fill(&mut self, f: &Fill) -> Res<Paint> {
        match f {
            Fill::Paint(p) => Ok(*p),
            Fill::Shade(e) => {
                let v = self.num(e)?;
                crate::colour::shade(v).ok_or_else(|| {
                    at(
                        codes::BAD_COLOUR,
                        loc_of(e),
                        "a fill shade must be from 0 (white) to 1 (black)",
                    )
                })
            }
        }
    }

    /// A coordinate, located at its data field or else at the statement.
    fn located(&mut self, e: &Expr) -> Res<Located> {
        let value = self.num(e)?;
        let loc = e.data.clone().unwrap_or(source(self.stmt));
        Ok(Located { value, loc })
    }

    fn coord_index(&self, name: Option<&str>) -> Res<usize> {
        let Some(name) = name else { return Ok(0) };
        self.model
            .coords
            .iter()
            .position(|c| c.name.as_deref() == Some(name))
            .ok_or_else(|| {
                at(
                    codes::UNDEFINED_COORD,
                    source(self.stmt),
                    format!("no coord statement that has run declares {name}"),
                )
            })
    }

    fn point(&mut self, p: &Point) -> Res<PointRef> {
        let coord = self.coord_index(p.coord.as_deref())?;
        let x = self.located(&p.x)?;
        let y = self.located(&p.y)?;
        let seq = self.next_seq();
        Ok(PointRef { coord, x, y, seq })
    }

    fn texts(&mut self, strings: &[StrExpr]) -> Res<Vec<TextSpec>> {
        let mut out = Vec::with_capacity(strings.len());
        for s in strings {
            self.item()?;
            out.push(self.text(s)?);
        }
        Ok(out)
    }

    /// A label: `None` for an empty one.
    fn label(&mut self, s: &StrExpr) -> Res<Option<TextSpec>> {
        let t = self.text(s)?;
        Ok((!t.text.is_empty()).then_some(t))
    }

    fn shift(&mut self, s: Option<&Shift>) -> Res<(f64, f64)> {
        let Some(s) = s else { return Ok((0.0, 0.0)) };
        let a = self.num(&s.amount)?;
        Ok(match s.dir {
            ShiftDir::Left => (-a, 0.0),
            ShiftDir::Right => (a, 0.0),
            ShiftDir::Up => (0.0, a),
            ShiftDir::Down => (0.0, -a),
        })
    }

    // ---- Statements ----

    fn frame(
        &mut self,
        desc: Option<&LineDesc>,
        ht: Option<&Expr>,
        wid: Option<&Expr>,
        sides: &[(Side, LineDesc)],
    ) -> Res<()> {
        if let Some(d) = desc {
            // Evaluated once, so that `rand()` in it gives every side the same value.
            let values = self.style_values(d)?;
            for side in &mut self.model.frame.sides {
                *side = merge_style(d, values, *side);
            }
        }
        if let Some(e) = ht {
            self.model.frame.ht = self.size(e, false, "the frame's height")?;
        }
        if let Some(e) = wid {
            self.model.frame.wid = self.size(e, false, "the frame's width")?;
        }
        for (side, d) in sides {
            let base = self.model.frame.sides[*side as usize];
            self.model.frame.sides[*side as usize] = self.style(d, base)?;
        }
        Ok(())
    }

    fn coord(
        &mut self,
        name: Option<&str>,
        x: Option<&(Expr, Expr)>,
        y: Option<&(Expr, Expr)>,
        log_x: bool,
        log_y: bool,
    ) -> Res<()> {
        let range = |me: &mut Self, r: Option<&(Expr, Expr)>| {
            r.map(|(a, b)| Ok::<_, Diagnostic>((me.num(a)?, me.num(b)?)))
                .transpose()
        };
        let x = range(self, x)?;
        let y = range(self, y)?;
        let here = source(self.stmt);
        let index = match name {
            None => 0,
            Some(n) => match self.coord_index(Some(n)) {
                Ok(i) => i,
                Err(_) => {
                    self.model.coords.push(CoordSys {
                        name: Some(String::from(n)),
                        x: AxisSpec::default(),
                        y: AxisSpec::default(),
                    });
                    self.model.coords.len() - 1
                }
            },
        };
        let sys = &mut self.model.coords[index];
        for (axis, range, log) in [(&mut sys.x, x, log_x), (&mut sys.y, y, log_y)] {
            if let Some((a, b)) = range {
                if a == b {
                    return Err(at(
                        codes::EMPTY_RANGE,
                        here,
                        "the two ends of a coord range are equal",
                    ));
                }
                axis.explicit = Some((a, b));
                axis.loc = Some(here.clone());
            }
            axis.log |= log;
            if (range.is_some() || log)
                && axis.log
                && let Some((a, b)) = axis.explicit
                && (a <= 0.0 || b <= 0.0)
            {
                return Err(at(
                    codes::LOG_NONPOSITIVE,
                    here,
                    "a logarithmic axis needs a range above 0",
                ));
            }
        }
        Ok(())
    }

    /// The line called `name`, made with the defaults if it is new.
    fn line(&mut self, name: Option<&str>) -> usize {
        if let Some(&i) = self.line_index.get(&name.map(String::from)) {
            return i;
        }
        self.line_index
            .insert(name.map(String::from), self.lines.len());
        self.lines.push(LineState {
            style: LineStyle::INVIS,
            marker: Some(Marker::Bullet),
            drawn: false,
            piece: None,
            last: None,
        });
        self.lines.len() - 1
    }

    fn draw(
        &mut self,
        name: Option<&str>,
        desc: Option<&LineDesc>,
        marker: Option<&StrExpr>,
    ) -> Res<()> {
        let i = self.line(name);
        let mut base = if self.lines[i].drawn {
            self.lines[i].style
        } else {
            LineStyle::INVIS
        };
        // A colour or thickness with no style word asks for a visible line, so over an
        // invisible one it is solid, as for `next`.
        if let Some(d) = desc
            && d.kind.is_none()
            && (d.colour.is_some() || d.thickness.is_some())
            && base.kind == crate::ast::LineKind::Invis
        {
            base.kind = crate::ast::LineKind::Solid;
            base.spacing = None;
        }
        let style = desc.map(|d| self.style(d, base)).transpose()?;
        let marker = marker
            .map(|m| self.label(m).map(|t| t.map(Marker::Text)))
            .transpose()?;
        let line = &mut self.lines[i];
        if !line.drawn {
            line.drawn = true;
            line.style = style.unwrap_or(LineStyle::INVIS);
            line.marker = marker.flatten();
        } else {
            if let Some(style) = style {
                line.style = style;
            }
            if let Some(marker) = marker {
                line.marker = marker;
            }
        }
        line.piece = None;
        line.last = None;
        Ok(())
    }

    /// Adds `p` to line `i`. With a style, the step from the last point to `p` is a
    /// piece of its own in that style, with no marker, and a new piece in the line's
    /// style starts at `p`, so that each point's marker is drawn once.
    fn add_point(&mut self, i: usize, p: PointRef, style: Option<LineStyle>) -> Res<()> {
        self.item()?;
        if let Some(style) = style {
            let mut points = Vec::new();
            if let Some(last) = self.lines[i].last.clone() {
                self.item()?;
                points.push(last);
            }
            points.push(p.clone());
            self.model.marks.push(Mark::Polyline {
                line: i,
                points,
                style,
                marker: None,
            });
            self.item()?;
            self.lines[i].piece = None;
        }
        let open = self.lines[i].piece;
        if let Some(m) = open
            && let Some(Mark::Polyline { points, .. }) = self.model.marks.get_mut(m)
        {
            points.push(p.clone());
        } else {
            let line = &self.lines[i];
            self.model.marks.push(Mark::Polyline {
                line: i,
                points: vec![p.clone()],
                style: line.style,
                marker: line.marker.clone(),
            });
            self.lines[i].piece = Some(self.model.marks.len() - 1);
        }
        self.lines[i].last = Some(p);
        Ok(())
    }

    /// A number line, each number with its location: the first is x, and each other
    /// is a y plotted against it. A line of one number is a y, at x = the count of the
    /// number lines before it in the graph, from 0, as in Faber's grap; that x is
    /// located at the y.
    fn numbers(&mut self, nums: &[(f64, Location)]) -> Res<()> {
        let Some(first) = nums.first() else {
            return Ok(());
        };
        let index = self.number_lines;
        self.number_lines += 1.0;
        let (x, x_at, ys) = if nums.len() < 2 {
            (&index, &first.1, nums)
        } else {
            (&first.0, &first.1, &nums[1..])
        };
        let line = self.line(None);
        for (y, y_at) in ys {
            let p = PointRef {
                coord: 0,
                x: Located {
                    value: *x,
                    loc: x_at.clone(),
                },
                y: Located {
                    value: *y,
                    loc: y_at.clone(),
                },
                seq: self.next_seq(),
            };
            self.add_point(line, p, None)?;
        }
        Ok(())
    }

    fn print(&mut self, arg: &PrintArg, span: Span) -> Res<()> {
        let message = match arg {
            PrintArg::Expr(e) => match self.eval(e)? {
                Value::Num(v) => g(v),
                Value::Str(s) => s,
            },
            PrintArg::Str(s) => self.str_value(s)?,
        };
        self.item()?;
        let mut d = Diagnostic::error(codes::PRINT, Origin(0), span, message);
        d.severity = Severity::Note;
        self.warnings.push(d);
        Ok(())
    }

    /// The values from `from` to `to` by `by`, checked.
    fn stepper(&mut self, from: &Expr, to: &Expr, by: Option<&(StepOp, Expr)>) -> Res<Steps> {
        let from = self.num(from)?;
        let to = self.num(to)?;
        let (op, by) = match by {
            None => (StepOp::Add, 1.0),
            Some((op, e)) => {
                let v = self.num(e)?;
                let ok = match op {
                    StepOp::Add | StepOp::Sub => v > 0.0,
                    StepOp::Mul => v > 1.0 && from > 0.0,
                    // Halving towards a bound at or below 0 would never end.
                    StepOp::Div => v > 1.0 && from > 0.0 && to > 0.0,
                };
                if !ok {
                    let message = match op {
                        StepOp::Add | StepOp::Sub => "a step by + or - must be greater than 0",
                        StepOp::Mul => "a step by * must be greater than 1, from a start above 0",
                        StepOp::Div => {
                            "a step by / must be greater than 1, between a start and a bound above 0"
                        }
                    };
                    return Err(at(codes::BAD_STEP, loc_of(e), message));
                }
                (*op, v)
            }
        };
        Ok(Steps {
            op,
            from,
            to,
            by,
            k: 0.0,
            v: from,
        })
    }
}

/// A block that is running: the statements still to run, or a `for` loop.
enum Block<'p> {
    List(core::slice::Iter<'p, Stmt>),
    Loop {
        var: &'p str,
        steps: Steps,
        body: &'p [Stmt],
        /// Whether this is the outermost `for`, at which limits are reported.
        outermost: bool,
    },
}

/// The values of a `for` or a tick range.
struct Steps {
    op: StepOp,
    from: f64,
    to: f64,
    by: f64,
    /// The number of values given so far.
    k: f64,
    /// The next value, for `*` and `/`.
    v: f64,
}

impl Iterator for Steps {
    type Item = f64;

    fn next(&mut self) -> Option<f64> {
        let v = match self.op {
            StepOp::Add => self.from + self.k * self.by,
            StepOp::Sub => self.from - self.k * self.by,
            StepOp::Mul | StepOp::Div => self.v,
        };
        let more = match self.op {
            StepOp::Add | StepOp::Mul => v <= self.to,
            StepOp::Sub | StepOp::Div => v >= self.to,
        };
        if !more {
            return None;
        }
        self.k += 1.0;
        match self.op {
            StepOp::Mul => self.v *= self.by,
            StepOp::Div => self.v /= self.by,
            _ => {}
        }
        Some(v)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::NoData;

    fn run_with(source: &str, variables: &[(&str, f64)]) -> Result<Model, Vec<Diagnostic>> {
        let limits = Limits::default();
        let tokens = crate::expand::expand(source, &limits).map_err(|d| vec![d])?;
        let program = crate::parse::parse(tokens, &limits).map_err(|d| vec![d])?;
        let ctx = RunCtx {
            limits,
            font_size: 10.0,
            variables,
            tokens: 0,
        };
        run(&program, &NoData, &ctx).map(|(m, _)| m)
    }

    #[test]
    fn preset_variables() {
        let m = run_with("frame ht h", &[("h", 4.0)]).unwrap();
        assert_eq!(m.frame.ht, 4.0);
        let empty = Location::Source {
            origin: Origin(0),
            span: Span { start: 0, end: 0 },
        };
        assert_eq!(
            run_with("frame ht _h2", &[("_h2", 3.0)]).unwrap().frame.ht,
            3.0
        );
        for bad in [
            ("frame", 1.0),
            ("h", f64::NAN),
            ("h", f64::INFINITY),
            ("", 1.0),
            ("a b", 1.0),
            ("1x", 1.0),
            ("x-y", 1.0),
            ("é", 1.0),
        ] {
            let d = run_with("", &[bad]).unwrap_err();
            assert_eq!(d[0].code, codes::BAD_VARIABLE, "{bad:?}");
            assert_eq!(d[0].location, empty);
        }
    }

    #[test]
    fn located_from_data_or_statement() {
        let m = run_with("x = 1\nnext at x, 2", &[]).unwrap();
        let Mark::Polyline { points, .. } = &m.marks[0] else {
            panic!()
        };
        assert_eq!(points[0].x.loc, source(Span { start: 6, end: 18 }));
        let m = run_with("1 2", &[]).unwrap();
        let Mark::Polyline { points, .. } = &m.marks[0] else {
            panic!()
        };
        assert_eq!(points[0].y.loc, source(Span { start: 2, end: 3 }));
    }

    #[test]
    fn coord_records_its_statement() {
        let m = run_with("coord c x 0, 1", &[]).unwrap();
        assert_eq!(m.coords[1].x.loc, Some(source(Span { start: 0, end: 14 })));
        assert_eq!(m.coords[1].y.loc, None);
    }

    #[test]
    fn steps_limit_at_the_statement() {
        let limits = Limits {
            max_steps: 2,
            ..Limits::default()
        };
        let tokens = crate::expand::expand("x = 1\nx = 2\nx = 3", &limits).unwrap();
        let program = crate::parse::parse(tokens, &limits).unwrap();
        let ctx = RunCtx {
            limits,
            font_size: 10.0,
            variables: &[],
            tokens: 0,
        };
        let d = run(&program, &NoData, &ctx).unwrap_err();
        assert_eq!(d[0].code, codes::LIMIT_STEPS);
        assert_eq!(d[0].location, source(Span { start: 12, end: 17 }));
    }
}

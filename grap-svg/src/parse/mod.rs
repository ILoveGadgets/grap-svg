//! The parser: the expanded tokens as a [`Program`], by recursive descent.
//!
//! Expressions are parsed by precedence, on an operator stack and a value stack. The
//! precedences, from lowest to highest, are `||`, `&&`, prefix `!`, the comparisons
//! (which do not chain), `+ -`, `* /`, unary `-`, and `^`, which is right-associative.
//! A prefix operator may follow any binary operator, and takes as its operand what
//! binds more tightly than it does. Each `(`, call, block and prefix operator counts
//! against `max_depth` while it is open, and no expression tree is built taller than
//! `max_depth`, so that nothing that walks the tree can overflow the stack. Neither
//! expressions nor the blocks of `for` and `if` are parsed by recursion, so the
//! parser's own stack use does not grow with nesting.
//!
//! A word is a keyword only when it was written in the source. A word from a data field
//! is only ever a name: a variable, a line or a coordinate system, except after
//! `color` or `fill`, where any data value is a colour literal, checked as a quoted
//! one is and never a role. A name that an
//! earlier `coord` statement declared is a coordinate system wherever a point or a tick
//! specification allows one.
//!
//! This module is public for the sake of the tests and the later stages of this crate,
//! and is not part of the API.

use crate::ast::{
    BarForm, Expr, ExprKind, Fill, Func, LineDesc, LineKind, Point, PrintArg, Program, Shift,
    ShiftDir, Side, SizeRel, StepOp, Stmt, StmtKind, StrExpr, StrKind, StrMod, TickSpec,
};
mod expr;

use self::expr::Ex;
use crate::codes;
use crate::colour;
use crate::lex::{KEYWORDS, RawRow, TokKind, TokLoc, Token};
use alloc::collections::BTreeSet;
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use figure_base::{Code, Diagnostic, Limits, Location, Origin, Paint, Severity, Span};

/// The words of the original grap that grap-svg removed, with the reason.
const REMOVED: &[(&str, &str)] = &[
    ("sh", "sh is removed: grap-svg runs no shell commands"),
    ("pic", "pic is removed: grap-svg has no pass-through to pic"),
    (
        "graph",
        "graph is removed: it placed graphs by pic pass-through, which grap-svg does not have",
    ),
    (
        "svg",
        "svg is removed: grap-svg has no pass-through of raw SVG",
    ),
];

/// The message for a value that is not a colour literal.
const NOT_A_COLOUR: &str = "this is not a colour: a colour is a quoted CSS colour name, #rgb or #rrggbb, or an unquoted role word";

/// Parses an expanded token stream into a program, or gives the first error.
///
/// The tokens need not end with a separator, so that the tokens of one substituted
/// `copy … thru` row parse as they are.
pub fn parse(tokens: Vec<Token>, limits: &Limits) -> Result<Program, Diagnostic> {
    parse_with(tokens, limits, &[])
}

/// [`parse`], with the names of the coordinate systems that are already declared, as
/// for a `copy … thru` row, which is parsed after the `coord` statements before it.
pub fn parse_with(
    tokens: Vec<Token>,
    limits: &Limits,
    coords: &[&str],
) -> Result<Program, Diagnostic> {
    let end = tokens.last().map_or(0, |t| span(t).end);
    let mut parser = Parser {
        tokens,
        pos: 0,
        max_depth: limits.max_depth.min(Limits::DEPTH_CEILING),
        depth: 0,
        coords: coords.iter().map(|c| String::from(*c)).collect(),
        prev: Span { start: 0, end: 0 },
        end,
    };
    let stmts = parser.stmts()?;
    Ok(Program { stmts })
}

type Res<T> = Result<T, Diagnostic>;

/// The span a token stands for: its own, or for a data field the `$n` it replaced.
fn span(t: &Token) -> Span {
    match &t.loc {
        TokLoc::Source(s) | TokLoc::Raw(s) => *s,
        TokLoc::Data { at, .. } => *at,
    }
}

/// The smallest span that covers both. Tokens from a macro body have the body's spans,
/// so the two may come in either order.
fn join(a: Span, b: Span) -> Span {
    Span {
        start: a.start.min(b.start),
        end: a.end.max(b.end),
    }
}

/// Whether a token came from a data field, of a data source or of a raw row.
fn is_data(t: &Token) -> bool {
    !matches!(t.loc, TokLoc::Source(_))
}

/// The field a token came from, if it came from one.
fn data_loc(t: &Token) -> Option<Location> {
    match &t.loc {
        TokLoc::Data {
            name, row, field, ..
        } => Some(Location::Data {
            name: name.clone(),
            row: *row,
            field: *field,
        }),
        TokLoc::Raw(span) => Some(Location::Source {
            origin: Origin(0),
            span: *span,
        }),
        TokLoc::Source(_) => None,
    }
}

/// A leaf expression of one token.
fn leaf(kind: ExprKind, t: &Token) -> Ex {
    (
        Expr {
            kind,
            span: span(t),
            data: data_loc(t),
        },
        0,
    )
}

/// What a token is, for a message.
fn found(t: Option<&Token>) -> String {
    let Some(t) = t else {
        return "the end of the input".into();
    };
    if is_data(t) {
        return match t.kind {
            TokKind::Number(_) => "a data field holding a number",
            TokKind::Str(_) => "a data field holding a string",
            _ => "a data field holding a name",
        }
        .into();
    }
    match &t.kind {
        TokKind::Word(w) if w.len() <= 32 => format!("`{w}`"),
        TokKind::Word(_) => "a long word".into(),
        TokKind::Number(_) => "a number".into(),
        TokKind::Str(_) => "a string".into(),
        TokKind::Dollar(n) => format!("`${n}`, which no macro or copy filled"),
        TokKind::Op(o) => format!("`{o}`"),
        TokKind::Sep => "the end of the statement".into(),
        TokKind::Rows(_) => "data lines".into(),
    }
}

/// A `for` or `if` whose block is being read.
enum Open {
    For {
        start: Span,
        var: String,
        from: Expr,
        to: Expr,
        by: Option<(StepOp, Expr)>,
    },
    Then {
        start: Span,
        cond: Expr,
    },
    Else {
        start: Span,
        cond: Expr,
        then: Vec<Stmt>,
    },
}

struct Parser {
    tokens: Vec<Token>,
    pos: usize,
    max_depth: u32,
    depth: u32,
    /// The coordinate systems declared so far.
    coords: BTreeSet<String>,
    /// The span of the last token read.
    prev: Span,
    /// Where the input ends.
    end: u32,
}

impl Parser {
    // ---- Tokens ----

    fn peek_at(&self, n: usize) -> Option<&Token> {
        self.tokens.get(self.pos.saturating_add(n))
    }

    fn peek(&self) -> Option<&Token> {
        self.peek_at(0)
    }

    fn kind_at(&self, n: usize) -> Option<&TokKind> {
        self.peek_at(n).map(|t| &t.kind)
    }

    /// The text of the token `n` ahead, if it is a word written in the source.
    fn src_word(&self, n: usize) -> Option<&str> {
        match self.peek_at(n)? {
            Token {
                kind: TokKind::Word(w),
                loc: TokLoc::Source(_),
            } => Some(w),
            _ => None,
        }
    }

    /// The token `n` ahead, if it is an operator.
    fn op_at(&self, n: usize) -> Option<&'static str> {
        match self.kind_at(n)? {
            TokKind::Op(o) => Some(o),
            _ => None,
        }
    }

    /// The name `n` ahead: a word from a data field, or a source word that is not
    /// reserved.
    fn name_at(&self, n: usize) -> Option<&str> {
        match self.peek_at(n)? {
            Token {
                kind: TokKind::Word(w),
                loc,
            } if !matches!(loc, TokLoc::Source(_)) || !KEYWORDS.contains(&w.as_str()) => Some(w),
            _ => None,
        }
    }

    fn at_word(&self, w: &str) -> bool {
        self.src_word(0) == Some(w)
    }

    fn at_op(&self, op: &str) -> bool {
        self.op_at(0) == Some(op)
    }

    fn eof(&self) -> Span {
        Span {
            start: self.end,
            end: self.end,
        }
    }

    /// Moves past the current token, and gives its span.
    fn advance(&mut self) -> Span {
        let Some(t) = self.peek() else {
            return self.eof();
        };
        let s = span(t);
        self.pos += 1;
        self.prev = s;
        s
    }

    fn eat_word(&mut self, w: &str) -> bool {
        let hit = self.at_word(w);
        if hit {
            self.advance();
        }
        hit
    }

    fn eat_op(&mut self, op: &str) -> bool {
        let hit = self.at_op(op);
        if hit {
            self.advance();
        }
        hit
    }

    fn expect_word(&mut self, w: &str, what: &str) -> Res<()> {
        if self.eat_word(w) {
            Ok(())
        } else {
            Err(self.expected(what))
        }
    }

    fn expect_op(&mut self, op: &str, what: &str) -> Res<Span> {
        if self.at_op(op) {
            Ok(self.advance())
        } else {
            Err(self.expected(what))
        }
    }

    /// Moves past separators if the token after them passes `want`.
    fn skip_seps_if(&mut self, want: impl Fn(&Self) -> bool) {
        let saved = self.pos;
        while matches!(self.kind_at(0), Some(TokKind::Sep)) {
            self.pos += 1;
        }
        if !want(self) {
            self.pos = saved;
        }
    }

    /// Whether the word ahead calls a built-in function.
    fn at_call(&self) -> bool {
        self.src_word(0)
            .is_some_and(|w| w == "sprintf" || Func::from_name(w).is_some())
            && self.op_at(1) == Some("(")
    }

    /// Whether a string starts here: `"…"`, `math "…"` or `sprintf(…)`.
    fn at_string(&self) -> bool {
        matches!(self.kind_at(0), Some(TokKind::Str(_)))
            || self.at_word("math")
            || (self.at_word("sprintf") && self.op_at(1) == Some("("))
    }

    /// Whether an expression starts here, where one is optional.
    fn starts_expr(&self) -> bool {
        match self.kind_at(0) {
            Some(TokKind::Number(_)) => true,
            Some(TokKind::Op(op)) => matches!(*op, "(" | "-" | "!"),
            Some(TokKind::Word(_)) => self.name_at(0).is_some() && !self.at_string(),
            _ => false,
        }
    }

    // ---- Errors ----

    /// An error at a token: at its field if it came from data, at the end if there is
    /// none.
    fn error_at(&self, code: Code, token: Option<&Token>, message: &str) -> Diagnostic {
        match token {
            Some(Token {
                loc: TokLoc::Data {
                    name, row, field, ..
                },
                ..
            }) => Diagnostic {
                code,
                severity: Severity::Error,
                location: Location::Data {
                    name: name.clone(),
                    row: *row,
                    field: *field,
                },
                message: message
                    .chars()
                    .map(|c| if c.is_control() { ' ' } else { c })
                    .collect(),
            },
            Some(t) => Diagnostic::error(code, Origin(0), span(t), message),
            None => Diagnostic::error(code, Origin(0), self.eof(), message),
        }
    }

    /// The error for the token here, where `what` was expected. A removed word says
    /// so instead.
    fn expected(&self, what: &str) -> Diagnostic {
        let token = self.peek();
        if let Some(w) = self.src_word(0)
            && let Some((_, why)) = REMOVED.iter().find(|r| r.0 == w)
        {
            return self.error_at(codes::REMOVED, token, why);
        }
        self.error_at(
            codes::SYNTAX,
            token,
            &format!("expected {what}, found {}", found(token)),
        )
    }

    /// Runs `f` one level deeper, if the depth allows it.
    fn nested<T>(&mut self, at: Span, f: impl FnOnce(&mut Self) -> Res<T>) -> Res<T> {
        if self.depth >= self.max_depth {
            return Err(Diagnostic::error(
                codes::LIMIT_DEPTH,
                Origin(0),
                at,
                "the program is nested deeper than the limit allows",
            ));
        }
        self.depth += 1;
        let result = f(self);
        self.depth -= 1;
        result
    }

    /// `height`, if a tree that tall is allowed.
    fn tall(&self, height: u32, at: Span) -> Res<u32> {
        if height > self.max_depth {
            return Err(Diagnostic::error(
                codes::LIMIT_DEPTH,
                Origin(0),
                at,
                "the expression is deeper than the limit allows",
            ));
        }
        Ok(height)
    }

    /// Refuses a string written where a number is needed. A string from a data field
    /// is left to the interpreter, which locates its error at the field.
    fn numeric(&self, e: &Expr) -> Res<()> {
        if e.data.is_none() && matches!(e.kind, ExprKind::Str(_) | ExprKind::Sprintf(..)) {
            return Err(Diagnostic::error(
                codes::SYNTAX,
                Origin(0),
                e.span,
                "a string can only be compared with == or !=, or passed to strlen or sprintf",
            ));
        }
        Ok(())
    }

    // ---- Statements ----

    /// All the statements. Blocks are kept on a stack of their own rather than by
    /// recursion, since a statement is large and a debug build's frames for it are
    /// many times larger.
    fn stmts(&mut self) -> Res<Vec<Stmt>> {
        // Each open block, with the list of statements that encloses it.
        let mut open: Vec<(Open, Vec<Stmt>)> = Vec::new();
        let mut list = Vec::new();
        loop {
            match self.kind_at(0) {
                Some(TokKind::Sep) => {
                    self.advance();
                    continue;
                }
                None if open.is_empty() => return Ok(list),
                None => return Err(self.expected("`}`")),
                _ => {}
            }
            if !open.is_empty() && self.at_op("}") {
                self.close(&mut open, &mut list)?;
                continue;
            }
            let start = self.peek().map_or(self.eof(), span);
            let header = if self.at_word("for") {
                Some(self.for_head(start)?)
            } else if self.at_word("if") {
                Some(self.if_head(start)?)
            } else {
                None
            };
            match header {
                Some(block) => self.open(&mut open, &mut list, block)?,
                None => {
                    let kind = self.stmt_kind()?;
                    list.push(Stmt {
                        kind,
                        span: join(start, self.prev),
                    });
                    self.end_stmt()?;
                }
            }
        }
    }

    /// Opens the block of `block` at the `{` here, which may be on a later line.
    fn open(
        &mut self,
        open: &mut Vec<(Open, Vec<Stmt>)>,
        list: &mut Vec<Stmt>,
        block: Open,
    ) -> Res<()> {
        self.skip_seps_if(|p| p.at_op("{"));
        let at = self.expect_op("{", "`{`")?;
        if self.depth >= self.max_depth {
            return Err(Diagnostic::error(
                codes::LIMIT_DEPTH,
                Origin(0),
                at,
                "the program is nested deeper than the limit allows",
            ));
        }
        open.push((block, core::mem::take(list)));
        self.depth += 1;
        Ok(())
    }

    /// Closes the innermost block at the `}` here, which ends its statement unless an
    /// `else` follows.
    fn close(&mut self, open: &mut Vec<(Open, Vec<Stmt>)>, list: &mut Vec<Stmt>) -> Res<()> {
        let Some((block, outer)) = open.pop() else {
            return Err(self.expected("a statement"));
        };
        self.advance();
        self.depth -= 1;
        let body = core::mem::replace(list, outer);
        let (start, kind) = match block {
            Open::For {
                start,
                var,
                from,
                to,
                by,
            } => (
                start,
                StmtKind::For {
                    var,
                    from,
                    to,
                    by,
                    body,
                },
            ),
            Open::Then { start, cond } => {
                self.skip_seps_if(|p| p.at_word("else"));
                if self.eat_word("else") {
                    let block = Open::Else {
                        start,
                        cond,
                        then: body,
                    };
                    return self.open(open, list, block);
                }
                let kind = StmtKind::If {
                    cond,
                    then: body,
                    els: None,
                };
                (start, kind)
            }
            Open::Else { start, cond, then } => (
                start,
                StmtKind::If {
                    cond,
                    then,
                    els: Some(body),
                },
            ),
        };
        list.push(Stmt {
            kind,
            span: join(start, self.prev),
        });
        self.end_stmt()
    }

    /// After a statement: a separator, or a `}` or the end, which are left unread.
    fn end_stmt(&mut self) -> Res<()> {
        match self.kind_at(0) {
            None => Ok(()),
            Some(TokKind::Sep) => {
                self.advance();
                Ok(())
            }
            _ if self.at_op("}") => Ok(()),
            _ => Err(self.expected("the end of the statement")),
        }
    }

    /// The statement here, other than a `for` or an `if`.
    fn stmt_kind(&mut self) -> Res<StmtKind> {
        type Parse = fn(&mut Parser) -> Res<StmtKind>;
        let parse: Parse = match self.src_word(0) {
            Some("frame") => Self::frame,
            Some("coord") => Self::coord,
            Some("draw" | "new") => Self::draw,
            Some("next") => Self::next,
            Some("plot") => Self::plot,
            Some("label") => Self::label,
            Some("ticks" | "tick") => Self::ticks,
            Some("grid") => Self::grid,
            Some("line" | "arrow") => Self::line,
            Some("circle") => Self::circle,
            Some("bar") => Self::bar,
            Some("copy") => Self::copy,
            Some("data") => Self::data,
            Some("print") => Self::print,
            Some("srand") => Self::srand,
            _ if self.at_string() => Self::plot_strings,
            _ => match self.kind_at(0) {
                Some(TokKind::Number(_)) => Self::numbers,
                Some(TokKind::Op("-")) if matches!(self.kind_at(1), Some(TokKind::Number(_))) => {
                    Self::numbers
                }
                _ if self.name_at(0).is_some() => Self::assign,
                _ => return Err(self.expected("a statement")),
            },
        };
        parse(self)
    }

    fn side(&mut self) -> Option<Side> {
        let side = match self.src_word(0)? {
            "left" => Side::Left,
            "right" => Side::Right,
            "top" => Side::Top,
            "bot" | "bottom" => Side::Bottom,
            _ => return None,
        };
        self.advance();
        Some(side)
    }

    /// A line description with no `fill`, if one is here.
    fn desc(&mut self) -> Res<Option<LineDesc>> {
        self.desc_with(false)
    }

    /// A line description, if one is here: a style with its spacing, `color C`,
    /// `thickness e` and, when `fill` allows it, `fill F`, in any order. A second
    /// style word ends it, so that `frame left dashed solid` keeps its meaning.
    fn desc_with(&mut self, fill: bool) -> Res<Option<LineDesc>> {
        let mut d = LineDesc::default();
        let mut any = false;
        loop {
            let kind = match self.src_word(0) {
                Some("solid") => LineKind::Solid,
                Some("invis" | "invisible") => LineKind::Invis,
                Some("dotted") => LineKind::Dotted,
                Some("dashed") => LineKind::Dashed,
                Some("color" | "colour") => {
                    self.advance();
                    d.colour = Some(self.colour()?);
                    any = true;
                    continue;
                }
                Some("thickness") => {
                    self.advance();
                    d.thickness = Some(self.expr()?);
                    any = true;
                    continue;
                }
                Some("fill" | "fillcolor") if fill => {
                    self.advance();
                    d.fill = Some(self.fill()?);
                    any = true;
                    continue;
                }
                Some("fill" | "fillcolor") => {
                    return Err(self.error_at(
                        codes::SYNTAX,
                        self.peek(),
                        "fill applies only to a circle or a bar",
                    ));
                }
                _ => break,
            };
            if d.kind.is_some() {
                break;
            }
            self.advance();
            let spaced = matches!(kind, LineKind::Dotted | LineKind::Dashed);
            d.spacing = if spaced && self.starts_expr() {
                Some(self.expr()?)
            } else {
                None
            };
            d.kind = Some(kind);
            any = true;
        }
        Ok(any.then_some(d))
    }

    /// The colour after `color`: a role word, or a string that is a colour literal. A
    /// value from a data field, a word or a string, is only ever a literal.
    fn colour(&mut self) -> Res<Paint> {
        self.paint(false)
    }

    /// [`Self::colour`], after `fill` when `fill` is true: then the message for a word
    /// that is not a role also says how to write a shade from a variable.
    fn paint(&mut self, fill: bool) -> Res<Paint> {
        let Some(t) = self.peek() else {
            return Err(self.expected("a colour"));
        };
        let paint = match (&t.kind, is_data(t)) {
            (TokKind::Word(w), false) => colour::role_word(w).ok_or_else(|| {
                self.error_at(
                    codes::BAD_COLOUR,
                    Some(t),
                    if fill {
                        "an unquoted colour is a role: fg, muted, grid or series1 to series8; \
                         a colour name or #rgb is quoted, and a shade from a variable is \
                         written `fill (k)`"
                    } else {
                        "an unquoted colour is a role: fg, muted, grid or series1 to series8; \
                         a colour name or #rgb is quoted"
                    },
                )
            })?,
            (TokKind::Str(s) | TokKind::Word(s), _) => colour::literal(s)
                .ok_or_else(|| self.error_at(codes::BAD_COLOUR, Some(t), NOT_A_COLOUR))?,
            (TokKind::Number(_), true) => {
                return Err(self.error_at(codes::BAD_COLOUR, Some(t), NOT_A_COLOUR));
            }
            _ => return Err(self.expected("a colour: a role word or a quoted colour")),
        };
        self.advance();
        Ok(paint)
    }

    /// What follows `fill`: a role word, a colour string, or a number for a grey. An
    /// unquoted word is always a role, so a shade from a variable is written `(v)`.
    fn fill(&mut self) -> Res<Fill> {
        // A word (a role, or a colour from data) or a string is a paint.
        let paint_here = matches!(self.kind_at(0), Some(TokKind::Word(_) | TokKind::Str(_)));
        if paint_here {
            return Ok(Fill::Paint(self.paint(true)?));
        }
        if !self.starts_expr() {
            return Err(self.expected("a fill: a role word, a quoted colour or a number"));
        }
        let e = self.expr()?;
        self.numeric(&e)?;
        Ok(Fill::Shade(e))
    }

    fn shift(&mut self) -> Res<Option<Shift>> {
        let dir = match self.src_word(0) {
            Some("left") => ShiftDir::Left,
            Some("right") => ShiftDir::Right,
            Some("up") => ShiftDir::Up,
            Some("down") => ShiftDir::Down,
            _ => return Ok(None),
        };
        self.advance();
        let amount = self.expr()?;
        Ok(Some(Shift { dir, amount }))
    }

    /// A line's name, if one is here.
    fn line_name(&mut self) -> Option<String> {
        if self.at_string() {
            return None;
        }
        let name = String::from(self.name_at(0)?);
        self.advance();
        Some(name)
    }

    /// A quoted string's content, if one is here.
    fn plain_string(&mut self) -> Option<String> {
        let Some(TokKind::Str(s)) = self.kind_at(0) else {
            return None;
        };
        let s = s.clone();
        self.advance();
        Some(s)
    }

    fn frame(&mut self) -> Res<StmtKind> {
        self.advance();
        let (mut desc, mut ht, mut wid, mut sides) = (None, None, None, Vec::new());
        loop {
            if let Some(d) = self.desc()? {
                desc = Some(d);
            } else if self.eat_word("ht") {
                ht = Some(self.expr()?);
            } else if self.eat_word("wid") {
                wid = Some(self.expr()?);
            } else if let Some(side) = self.side() {
                let Some(d) = self.desc()? else {
                    return Err(self.expected("a line style after the side"));
                };
                sides.push((side, d));
            } else {
                break;
            }
        }
        Ok(StmtKind::Frame {
            desc,
            ht,
            wid,
            sides,
        })
    }

    fn coord(&mut self) -> Res<StmtKind> {
        self.advance();
        let axis = matches!(self.src_word(0), Some("x" | "y" | "log"));
        let name = match self.name_at(0) {
            Some(n) if !axis => {
                let n = String::from(n);
                self.advance();
                Some(n)
            }
            _ => None,
        };
        let (mut x, mut y, mut log_x, mut log_y) = (None, None, false, false);
        loop {
            if self.eat_word("x") {
                x = Some(self.range()?);
            } else if self.eat_word("y") {
                y = Some(self.range()?);
            } else if self.eat_word("log") {
                if self.eat_word("x") {
                    log_x = true;
                } else if self.eat_word("y") {
                    log_y = true;
                } else if self.eat_word("log") {
                    (log_x, log_y) = (true, true);
                } else {
                    return Err(self.expected("x, y or log after log"));
                }
            } else {
                break;
            }
        }
        if let Some(n) = &name {
            self.coords.insert(n.clone());
        }
        Ok(StmtKind::Coord {
            name,
            x,
            y,
            log_x,
            log_y,
        })
    }

    fn range(&mut self) -> Res<(Expr, Expr)> {
        let a = self.expr()?;
        self.expect_op(",", "`,` between the ends of the range")?;
        let b = self.expr()?;
        Ok((a, b))
    }

    fn draw(&mut self) -> Res<StmtKind> {
        self.advance();
        let name = self.line_name();
        let desc = self.desc()?;
        let marker = if self.at_string() {
            Some(self.string()?)
        } else {
            None
        };
        Ok(StmtKind::Draw { name, desc, marker })
    }

    fn next(&mut self) -> Res<StmtKind> {
        self.advance();
        let name = self.line_name();
        self.expect_word("at", "`at`")?;
        let at = self.point()?;
        let desc = self.desc()?;
        Ok(StmtKind::Next { name, at, desc })
    }

    /// `plot e [str] at point`, or `plot str… at point`, which is `str… at point`.
    fn plot(&mut self) -> Res<StmtKind> {
        self.advance();
        if self.at_string() {
            return self.plot_strings();
        }
        let value = self.expr()?;
        let format = if self.at_string() {
            Some(self.string()?)
        } else {
            None
        };
        self.expect_word("at", "`at`")?;
        let at = self.point()?;
        Ok(StmtKind::PlotValue { value, format, at })
    }

    fn plot_strings(&mut self) -> Res<StmtKind> {
        let strings = self.strings()?;
        self.expect_word("at", "`at`")?;
        let at = self.point()?;
        Ok(StmtKind::PlotStrings { strings, at })
    }

    /// One string or more, with commas between them or not.
    fn strings(&mut self) -> Res<Vec<StrExpr>> {
        let mut out = alloc::vec![self.string()?];
        loop {
            if self.eat_op(",") || self.at_string() {
                out.push(self.string()?);
            } else {
                return Ok(out);
            }
        }
    }

    fn label(&mut self) -> Res<StmtKind> {
        self.advance();
        let Some(side) = self.side() else {
            return Err(self.expected("a side"));
        };
        let strings = self.strings()?;
        let shift = self.shift()?;
        Ok(StmtKind::Label {
            side,
            strings,
            shift,
        })
    }

    fn ticks(&mut self) -> Res<StmtKind> {
        self.advance();
        let side = self.side();
        let dir = if self.at_word("in") || self.at_word("out") {
            let out = self.at_word("out");
            self.advance();
            let len = if self.starts_expr() {
                Some(self.expr()?)
            } else {
                None
            };
            Some((out, len))
        } else {
            None
        };
        let shift = self.shift()?;
        let (spec, off) = if self.eat_word("off") {
            (None, true)
        } else {
            (self.spec()?, false)
        };
        Ok(StmtKind::Ticks {
            side,
            dir,
            shift,
            spec,
            off,
        })
    }

    fn grid(&mut self) -> Res<StmtKind> {
        self.advance();
        let Some(side) = self.side() else {
            return Err(self.expected("a side"));
        };
        let ticks = self.at_word("ticks") || self.at_word("tick");
        let ticks_off = ticks && self.src_word(1) == Some("off");
        if ticks_off {
            self.advance();
            self.advance();
        }
        let desc = self.desc()?;
        let shift = self.shift()?;
        let spec = self.spec()?;
        Ok(StmtKind::Grid {
            side,
            ticks_off,
            desc,
            shift,
            spec,
        })
    }

    /// `on [coord]`, `auto [coord]`, `at [coord] list` or `from [coord] e to e …`.
    fn spec(&mut self) -> Res<Option<TickSpec>> {
        if self.eat_word("on") || self.eat_word("auto") {
            let coord = self.spec_coord(true)?;
            return Ok(Some(TickSpec::Auto { coord }));
        }
        if self.eat_word("at") {
            let coord = self.spec_coord(false)?;
            let mut list = Vec::new();
            loop {
                let value = self.expr()?;
                let label = if self.at_string() {
                    Some(self.string()?)
                } else {
                    None
                };
                list.push((value, label));
                if !self.eat_op(",") {
                    return Ok(Some(TickSpec::At { coord, list }));
                }
            }
        }
        if self.eat_word("from") {
            let coord = self.spec_coord(false)?;
            let from = self.expr()?;
            self.expect_word("to", "`to`")?;
            let to = self.expr()?;
            let by = self.by()?;
            let format = if self.at_string() {
                Some(self.string()?)
            } else {
                None
            };
            return Ok(Some(TickSpec::Range {
                coord,
                from,
                to,
                by,
                format,
            }));
        }
        Ok(None)
    }

    /// The coordinate system after `on`, `auto` (`alone`), `at` or `from`. A name that
    /// no `coord` declared is refused where it cannot start the expression: after `on`
    /// or `auto`, or when another expression follows it.
    fn spec_coord(&mut self, alone: bool) -> Res<Option<String>> {
        let Some(name) = self.name_at(0) else {
            return Ok(None);
        };
        // A word from a data field is only ever a value here.
        if self.peek().is_some_and(is_data) {
            return Ok(None);
        }
        if self.coords.contains(name) {
            let name = String::from(name);
            self.advance();
            return Ok(Some(name));
        }
        let named = alone
            || match self.kind_at(1) {
                Some(TokKind::Number(_)) => true,
                Some(TokKind::Op("(")) => !self.at_call(),
                Some(TokKind::Word(_)) => self.name_at(1).is_some(),
                _ => false,
            };
        if named {
            return Err(self.error_at(
                codes::UNDEFINED_COORD,
                self.peek(),
                "no coord statement before this one declares this coordinate system",
            ));
        }
        Ok(None)
    }

    /// `by [+ - * /] e`, if it is here.
    fn by(&mut self) -> Res<Option<(StepOp, Expr)>> {
        if !self.eat_word("by") {
            return Ok(None);
        }
        let op = match self.op_at(0) {
            Some("+") => Some(StepOp::Add),
            Some("-") => Some(StepOp::Sub),
            Some("*") => Some(StepOp::Mul),
            Some("/") => Some(StepOp::Div),
            _ => None,
        };
        if op.is_some() {
            self.advance();
        }
        Ok(Some((op.unwrap_or(StepOp::Add), self.expr()?)))
    }

    fn line(&mut self) -> Res<StmtKind> {
        let arrow = self.at_word("arrow");
        self.advance();
        let before = self.desc()?;
        self.expect_word("from", "`from`")?;
        let from = self.point()?;
        self.expect_word("to", "`to`")?;
        let to = self.point()?;
        let after = self.desc()?;
        let desc = match (before, after) {
            (Some(b), Some(a)) => Some(b.then(a)),
            (b, a) => a.or(b),
        };
        Ok(StmtKind::Line {
            arrow,
            from,
            to,
            desc,
        })
    }

    fn circle(&mut self) -> Res<StmtKind> {
        self.advance();
        self.expect_word("at", "`at`")?;
        let at = self.point()?;
        let (mut radius, mut desc) = (None, None::<LineDesc>);
        loop {
            if self.eat_word("radius") || self.eat_word("rad") {
                radius = Some(self.expr()?);
            } else if let Some(d) = self.desc_with(true)? {
                desc = Some(match desc {
                    Some(before) => before.then(d),
                    None => d,
                });
            } else {
                break;
            }
        }
        Ok(StmtKind::Circle { at, radius, desc })
    }

    fn bar(&mut self) -> Res<StmtKind> {
        self.advance();
        let right = self.at_word("right");
        if right || self.at_word("up") {
            self.advance();
            let coord = match self.src_word(0) {
                Some(n) if self.coords.contains(n) => {
                    let n = String::from(n);
                    self.advance();
                    Some(n)
                }
                _ => None,
            };
            let offset = self.expr()?;
            let (mut ht, mut wid, mut base, mut desc) = (None, None, None, None::<LineDesc>);
            loop {
                if self.eat_word("ht") {
                    ht = Some(self.expr()?);
                } else if self.eat_word("wid") {
                    wid = Some(self.expr()?);
                } else if self.eat_word("base") {
                    base = Some(self.expr()?);
                } else if let Some(d) = self.desc_with(true)? {
                    desc = Some(match desc {
                        Some(before) => before.then(d),
                        None => d,
                    });
                } else {
                    break;
                }
            }
            let Some(ht) = ht else {
                return Err(self.expected("`ht` and the bar's height"));
            };
            let form = BarForm::Offset {
                right,
                coord,
                offset,
                ht,
                wid,
                base,
            };
            Ok(StmtKind::Bar { form, desc })
        } else {
            let from = self.point()?;
            self.expect_op(",", "`,` between the two corners")?;
            let to = self.point()?;
            let desc = self.desc_with(true)?;
            Ok(StmtKind::Bar {
                form: BarForm::Corners(from, to),
                desc,
            })
        }
    }

    fn copy(&mut self) -> Res<StmtKind> {
        self.advance();
        let at = self.peek().map_or(self.eof(), span);
        let name = self.plain_string().map(|s| (s, at));
        let (mut until, mut thru) = (None, None);
        loop {
            if until.is_none() && self.eat_word("until") {
                let Some(s) = self.plain_string() else {
                    return Err(self.expected("a string after until"));
                };
                until = Some(s);
            } else if thru.is_none() && (self.eat_word("thru") || self.eat_word("through")) {
                thru = Some(self.template()?);
            } else {
                break;
            }
        }
        let rows = self.rows().map(Into::into);
        Ok(StmtKind::Copy {
            name,
            until,
            thru,
            rows,
        })
    }

    /// The tokens of a `thru { … }`, without its braces. They are moved out of the
    /// stream, which is never read again here.
    fn template(&mut self) -> Res<Vec<Token>> {
        self.expect_op("{", "`{` or a macro's name after thru")?;
        let mut nesting = 0u32;
        let mut out = Vec::new();
        loop {
            match self.op_at(0) {
                _ if self.peek().is_none() => return Err(self.expected("`}`")),
                Some("{") => nesting += 1,
                Some("}") if nesting == 0 => {
                    self.advance();
                    return Ok(out);
                }
                Some("}") => nesting -= 1,
                _ => {}
            }
            let s = self.advance();
            let placeholder = Token {
                kind: TokKind::Sep,
                loc: TokLoc::Source(s),
            };
            out.push(core::mem::replace(
                &mut self.tokens[self.pos - 1],
                placeholder,
            ));
        }
    }

    /// The raw lines that the expander read after this statement's line, if any.
    fn rows(&mut self) -> Option<Vec<RawRow>> {
        if !matches!(self.kind_at(0), Some(TokKind::Sep))
            || !matches!(self.kind_at(1), Some(TokKind::Rows(_)))
        {
            return None;
        }
        self.advance();
        self.advance();
        match &mut self.tokens[self.pos - 1].kind {
            TokKind::Rows(rows) => Some(core::mem::take(rows)),
            _ => None,
        }
    }

    fn data(&mut self) -> Res<StmtKind> {
        self.advance();
        let Some(name) = self.plain_string() else {
            return Err(self.expected("the block's name in quotes"));
        };
        let Some(rows) = self.rows() else {
            return Err(self.expected("the data lines on the lines after this one"));
        };
        Ok(StmtKind::Data {
            name,
            rows: rows.into(),
        })
    }

    /// `for name from e to e [by [op] e] [do]`, up to its block.
    fn for_head(&mut self, start: Span) -> Res<Open> {
        self.advance();
        let Some(var) = self.name_at(0).map(String::from) else {
            return Err(self.expected("the loop's variable"));
        };
        self.advance();
        if !(self.eat_word("from") || self.eat_op("=")) {
            return Err(self.expected("`from` or `=`"));
        }
        let from = self.expr()?;
        self.expect_word("to", "`to`")?;
        let to = self.expr()?;
        let by = self.by()?;
        self.eat_word("do");
        Ok(Open::For {
            start,
            var,
            from,
            to,
            by,
        })
    }

    /// `if e then`, up to its block.
    fn if_head(&mut self, start: Span) -> Res<Open> {
        self.advance();
        let cond = self.expr()?;
        self.expect_word("then", "`then`")?;
        Ok(Open::Then { start, cond })
    }

    fn print(&mut self) -> Res<StmtKind> {
        self.advance();
        let (Expr { kind, span, data }, _) = self.or()?;
        Ok(StmtKind::Print(match kind {
            ExprKind::Str(s) => PrintArg::Str(*s),
            ExprKind::Sprintf(format, args) => PrintArg::Str(StrExpr {
                kind: StrKind::Sprintf(*format, args),
                mods: StrMod::default(),
                span,
            }),
            kind => PrintArg::Expr(Expr { kind, span, data }),
        }))
    }

    fn srand(&mut self) -> Res<StmtKind> {
        self.advance();
        let open = self.expect_op("(", "`(`")?;
        let seed = self.nested(open, |p| {
            let e = p.expr()?;
            p.expect_op(")", "`)`")?;
            Ok(e)
        })?;
        Ok(StmtKind::Srand(seed))
    }

    fn assign(&mut self) -> Res<StmtKind> {
        let mut names = Vec::new();
        while let Some(name) = self.name_at(0) {
            if self.op_at(1) != Some("=") {
                break;
            }
            names.push(String::from(name));
            self.advance();
            self.advance();
        }
        if names.is_empty() {
            self.advance();
            return Err(self.expected("`=` after the name"));
        }
        let value = self.expr()?;
        Ok(StmtKind::Assign { names, value })
    }

    fn numbers(&mut self) -> Res<StmtKind> {
        let mut out = Vec::new();
        loop {
            let start = self.peek().map_or(self.eof(), span);
            let negative = self.eat_op("-");
            let Some(&TokKind::Number(v)) = self.kind_at(0) else {
                return Err(self.expected("a number"));
            };
            self.advance();
            out.push((if negative { -v } else { v }, join(start, self.prev)));
            let more = self.eat_op(",")
                || matches!(self.kind_at(0), Some(TokKind::Number(_)))
                || self.at_op("-");
            if !more {
                return Ok(StmtKind::Numbers(out));
            }
        }
    }

    // ---- Points and strings ----

    /// `[coord] x, y` or `[coord] (x, y)`. The coordinate system is a word written in
    /// the source: a word from a data field is only ever a value.
    fn point(&mut self) -> Res<Point> {
        let coord = match self.src_word(0) {
            Some(n) if self.coords.contains(n) => {
                let n = String::from(n);
                self.advance();
                Some(n)
            }
            _ => None,
        };
        if self.at_op("(") {
            // `(x, y)`, or else an `x` that starts with a `(`, read again from there.
            let (saved, prev) = (self.pos, self.prev);
            let open = self.advance();
            let pair = self.nested(open, |p| {
                let (x, _) = p.or()?;
                if !p.eat_op(",") {
                    return Ok(None);
                }
                let y = p.expr()?;
                p.expect_op(")", "`)`")?;
                Ok(Some((x, y)))
            })?;
            if let Some((x, y)) = pair {
                self.numeric(&x)?;
                return Ok(Point { coord, x, y });
            }
            (self.pos, self.prev) = (saved, prev);
        }
        let x = self.expr()?;
        self.expect_op(",", "`,` between x and y")?;
        let y = self.expr()?;
        Ok(Point { coord, x, y })
    }

    /// A string, with its modifiers.
    fn string(&mut self) -> Res<StrExpr> {
        let start = self.peek().map_or(self.eof(), span);
        let kind = if let Some(s) = self.plain_string() {
            StrKind::Lit(s)
        } else if self.eat_word("math") {
            let literal = self.peek().map(span);
            let (Some(s), Some(literal)) = (self.plain_string(), literal) else {
                return Err(self.expected("a string after math"));
            };
            StrKind::Math(s, literal)
        } else if self.at_word("sprintf") && self.op_at(1) == Some("(") {
            match self.expression(true)?.0.kind {
                ExprKind::Sprintf(format, args) => StrKind::Sprintf(*format, args),
                _ => return Err(self.expected("a string")),
            }
        } else {
            return Err(self.expected("a string"));
        };
        let mods = self.mods()?;
        Ok(StrExpr {
            kind,
            mods,
            span: join(start, self.prev),
        })
    }

    fn mods(&mut self) -> Res<StrMod> {
        let mut mods = StrMod::default();
        loop {
            match self.src_word(0) {
                Some("ljust") => mods.just = Some(crate::ast::Just::Ljust),
                Some("rjust") => mods.just = Some(crate::ast::Just::Rjust),
                Some("above") => mods.just = Some(crate::ast::Just::Above),
                Some("below") => mods.just = Some(crate::ast::Just::Below),
                Some("clipped") => mods.clipped = Some(true),
                Some("unclipped") => mods.clipped = Some(false),
                Some("aligned" | "unaligned") => {}
                Some("color" | "colour") => {
                    self.advance();
                    mods.colour = Some(self.colour()?);
                    continue;
                }
                Some("size") => {
                    self.advance();
                    let rel = if self.eat_op("+") {
                        SizeRel::Plus
                    } else if self.eat_op("-") {
                        SizeRel::Minus
                    } else {
                        SizeRel::Abs
                    };
                    mods.size = Some((rel, self.expr()?));
                    continue;
                }
                _ => return Ok(mods),
            }
            self.advance();
        }
    }
}

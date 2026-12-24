//! Expressions: the operator table and the iterative, precedence-driven expression
//! parser, which keeps its operators and values on stacks of its own.

use super::{Parser, Res, join, leaf, span};
use crate::ast::{BinOp, Expr, ExprKind, Func, StrExpr, StrKind, StrMod};
use crate::codes;
use crate::lex::TokKind;
use alloc::boxed::Box;
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use figure_base::{Diagnostic, Origin, Span};

// The precedences, from lowest to highest.
const OR: u8 = 1;
const AND: u8 = 2;
const NOT: u8 = 3;
const CMP: u8 = 4;
const ADD: u8 = 5;
const MUL: u8 = 6;
const NEG: u8 = 7;
const POW: u8 = 8;

/// An expression and the height of its tree, a leaf being 0.
pub(super) type Ex = (Expr, u32);

impl Parser {
    /// An expression where a number is needed.
    pub(super) fn expr(&mut self) -> Res<Expr> {
        let (e, _) = self.or()?;
        self.numeric(&e)?;
        Ok(e)
    }

    /// A whole expression, of any type.
    pub(super) fn or(&mut self) -> Res<Ex> {
        self.expression(false)
    }

    /// `a op b`, after checking the operands and the height.
    fn bin(&self, op: BinOp, at: Span, l: Ex, r: Ex) -> Res<Ex> {
        if !matches!(op, BinOp::Eq | BinOp::Ne) {
            self.numeric(&l.0)?;
            self.numeric(&r.0)?;
        }
        let height = self.tall(1 + l.1.max(r.1), at)?;
        let span = join(l.0.span, r.0.span);
        let kind = ExprKind::Bin(op, at, Box::new(l.0), Box::new(r.0));
        Ok((
            Expr {
                kind,
                span,
                data: None,
            },
            height,
        ))
    }

    /// A prefix operator's node over `e`.
    fn prefix(&self, at: Span, (e, h): Ex, make: fn(Box<Expr>) -> ExprKind) -> Res<Ex> {
        self.numeric(&e)?;
        let height = self.tall(h + 1, at)?;
        let span = join(at, e.span);
        Ok((
            Expr {
                kind: make(Box::new(e)),
                span,
                data: None,
            },
            height,
        ))
    }

    /// The binary operator here, with its precedence.
    fn bin_op(&self) -> Option<(BinOp, u8)> {
        Some(match self.op_at(0)? {
            "||" => (BinOp::Or, OR),
            "&&" => (BinOp::And, AND),
            "==" => (BinOp::Eq, CMP),
            "!=" => (BinOp::Ne, CMP),
            "<" => (BinOp::Lt, CMP),
            "<=" => (BinOp::Le, CMP),
            ">" => (BinOp::Gt, CMP),
            ">=" => (BinOp::Ge, CMP),
            "+" => (BinOp::Add, ADD),
            "-" => (BinOp::Sub, ADD),
            "*" => (BinOp::Mul, MUL),
            "/" => (BinOp::Div, MUL),
            "%" => (BinOp::Rem, MUL),
            "^" => (BinOp::Pow, POW),
            _ => return None,
        })
    }

    /// Goes one level deeper for an open bracket or a prefix operator at `at`, if the
    /// depth allows it.
    fn deeper(&mut self, at: Span) -> Res<()> {
        if self.depth >= self.max_depth {
            return Err(Diagnostic::error(
                codes::LIMIT_DEPTH,
                Origin(0),
                at,
                "the program is nested deeper than the limit allows",
            ));
        }
        self.depth += 1;
        Ok(())
    }

    /// An expression, parsed by precedence on stacks of its own, with no recursion, so
    /// that its stack use does not grow with its nesting. With `single`, it is one
    /// operand only, such as a `sprintf(…)` in a string's place.
    ///
    /// A prefix operator takes as its operand everything after it that binds more
    /// tightly than it does: `!` takes a comparison, and `-` a power. Either may follow
    /// any binary operator, so `1 + !0` is `1 + (!0)`.
    pub(super) fn expression(&mut self, single: bool) -> Res<Ex> {
        let base = self.depth;
        let result = self.expression_at(single);
        self.depth = base;
        result
    }

    fn expression_at(&mut self, single: bool) -> Res<Ex> {
        let mut ops: Vec<Pending> = Vec::new();
        let mut vals: Vec<Ex> = Vec::new();
        // The index in `ops` of each open bracket, innermost last, so that no
        // operator searches the stack: a `2^2^…` chain never reduces until its
        // end, and a search per operator would make it quadratic.
        let mut brackets: Vec<usize> = Vec::new();
        loop {
            // An operand, after any prefix operators and open brackets.
            loop {
                let Some(t) = self.peek().cloned() else {
                    return Err(self.expected("an expression"));
                };
                match &t.kind {
                    TokKind::Op("-") | TokKind::Op("!") => {
                        let at = span(&t);
                        self.deeper(at)?;
                        self.advance();
                        let neg = t.kind == TokKind::Op("-");
                        ops.push(Pending::Prefix(neg, at));
                    }
                    TokKind::Op("(") => {
                        let at = span(&t);
                        self.deeper(at)?;
                        self.advance();
                        brackets.push(ops.len());
                        ops.push(Pending::Group(at));
                    }
                    TokKind::Word(w) if self.at_call() => {
                        let start = span(&t);
                        let open = span(self.peek_at(1).unwrap_or(&t));
                        self.deeper(open)?;
                        self.advance();
                        self.advance();
                        let call = Call {
                            func: Func::from_name(w),
                            name: w.clone(),
                            start,
                            open,
                            args: Vec::new(),
                            height: 0,
                        };
                        if self.at_op(")") {
                            let close = self.advance();
                            self.depth -= 1;
                            vals.push(self.finish(call, close)?);
                            break;
                        }
                        brackets.push(ops.len());
                        ops.push(Pending::Call(call));
                    }
                    TokKind::Number(v) => {
                        self.advance();
                        vals.push(leaf(ExprKind::Num(*v), &t));
                        break;
                    }
                    TokKind::Str(s) => {
                        self.advance();
                        let s = StrExpr {
                            kind: StrKind::Lit(s.clone()),
                            mods: StrMod::default(),
                            span: span(&t),
                        };
                        vals.push(leaf(ExprKind::Str(Box::new(s)), &t));
                        break;
                    }
                    TokKind::Word(w) if self.name_at(0).is_some() => {
                        self.advance();
                        vals.push(leaf(ExprKind::Var(w.clone()), &t));
                        break;
                    }
                    _ => return Err(self.expected("an expression")),
                }
            }
            // Operators and closing brackets, until the next operand or the end.
            loop {
                let open = brackets.last().copied();
                let bin = self.bin_op().filter(|_| !(single && open.is_none()));
                if let Some((op, prec)) = bin {
                    let at = self.advance();
                    let mut chained = false;
                    while let Some(top) = ops.last().and_then(Pending::prec) {
                        let pops = top > prec || (top == prec && op != BinOp::Pow);
                        if !pops {
                            break;
                        }
                        chained |= matches!(ops.last(), Some(Pending::Bin(_, CMP, _)));
                        self.reduce(&mut ops, &mut vals)?;
                    }
                    if prec == CMP && chained {
                        return Err(Diagnostic::error(
                            codes::SYNTAX,
                            Origin(0),
                            at,
                            "comparisons do not chain: use && or parentheses",
                        ));
                    }
                    ops.push(Pending::Bin(op, prec, at));
                    break;
                }
                let Some(open) = open else {
                    while !ops.is_empty() {
                        self.reduce(&mut ops, &mut vals)?;
                    }
                    return self.pop(&mut vals);
                };
                let is_call = matches!(ops[open], Pending::Call(_));
                let close = self.at_op(")");
                if !close && !(is_call && self.at_op(",")) {
                    let what = if is_call { "`,` or `)`" } else { "`)`" };
                    return Err(self.expected(what));
                }
                let at = self.advance();
                while ops.len() > open + 1 {
                    self.reduce(&mut ops, &mut vals)?;
                }
                let value = self.pop(&mut vals)?;
                match ops.last_mut() {
                    Some(Pending::Call(call)) => {
                        if !matches!(call.func, None | Some(Func::Strlen)) {
                            self.numeric(&value.0)?;
                        }
                        call.height = call.height.max(value.1);
                        call.args.push(value.0);
                    }
                    _ => {
                        let (e, h) = value;
                        let span = match ops.last() {
                            Some(Pending::Group(open)) => join(*open, at),
                            _ => e.span,
                        };
                        vals.push((Expr { span, ..e }, h));
                    }
                }
                if !close {
                    break;
                }
                brackets.pop();
                if let Some(Pending::Call(call)) = ops.pop() {
                    vals.push(self.finish(call, at)?);
                }
                self.depth -= 1;
            }
        }
    }

    /// The value on top of the stack.
    fn pop(&self, vals: &mut Vec<Ex>) -> Res<Ex> {
        vals.pop().ok_or_else(|| self.expected("an expression"))
    }

    /// Applies the operator on top of `ops` to the values on top of `vals`.
    fn reduce(&mut self, ops: &mut Vec<Pending>, vals: &mut Vec<Ex>) -> Res<()> {
        let value = match ops.pop() {
            Some(Pending::Bin(op, _, at)) => {
                let r = self.pop(vals)?;
                let l = self.pop(vals)?;
                self.bin(op, at, l, r)?
            }
            Some(Pending::Prefix(neg, at)) => {
                let e = self.pop(vals)?;
                self.depth -= 1;
                let make = if neg { ExprKind::Neg } else { ExprKind::Not };
                self.prefix(at, e, make)?
            }
            _ => return Err(self.expected("an expression")),
        };
        vals.push(value);
        Ok(())
    }

    /// A call whose arguments are all read, up to its `)` at `close`.
    fn finish(&self, call: Call, close: Span) -> Res<Ex> {
        let at = join(call.start, close);
        let height = self.tall(call.height + 1, call.open)?;
        let bad_call = |message: &str| Diagnostic::error(codes::BAD_CALL, Origin(0), at, message);
        let kind = match call.func {
            None => {
                let mut args = call.args.into_iter();
                let Some(format) = args.next() else {
                    return Err(bad_call("sprintf takes a format and then its values"));
                };
                ExprKind::Sprintf(Box::new(format), args.collect())
            }
            Some(f) if call.args.len() != f.arity() => {
                let name = call.name;
                let message = match f.arity() {
                    0 => format!("{name} takes no arguments"),
                    1 => format!("{name} takes 1 argument"),
                    n => format!("{name} takes {n} arguments"),
                };
                return Err(bad_call(&message));
            }
            Some(f) => ExprKind::Call(f, call.args),
        };
        Ok((
            Expr {
                kind,
                span: at,
                data: None,
            },
            height,
        ))
    }
}

/// A call whose `)` has not been read yet.
struct Call {
    /// The function, or `None` for `sprintf`.
    func: Option<Func>,
    name: String,
    start: Span,
    open: Span,
    args: Vec<Expr>,
    /// The greatest height of the arguments so far.
    height: u32,
}

/// What waits on the operator stack of [`Parser::expression`].
enum Pending {
    /// A binary operator, its precedence and its span.
    Bin(BinOp, u8, Span),
    /// `-` (`true`) or `!`, and its span.
    Prefix(bool, Span),
    /// A `(`.
    Group(Span),
    /// A call's `(`.
    Call(Call),
}

impl Pending {
    /// The precedence of an operator; `None` for a bracket, which nothing passes.
    fn prec(&self) -> Option<u8> {
        match self {
            Pending::Bin(_, prec, _) => Some(*prec),
            Pending::Prefix(true, _) => Some(NEG),
            Pending::Prefix(false, _) => Some(NOT),
            _ => None,
        }
    }
}

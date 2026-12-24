//! Expressions: values, operators, the built-in functions and `sprintf`.

use super::{Interp, Res, at};
use crate::ast::{BinOp, Expr, ExprKind, Func, SizeRel, StrExpr, StrKind};
use crate::codes;
use crate::model::{MathAt, TextSpec};
use alloc::string::String;
use alloc::vec::Vec;
use figure_base::format::{self, Arg, FormatError, FormatErrorKind};
use figure_base::{ColourRole, Location, Origin, Paint, Span, math};

/// The colour of text that has no `color`.
const FOREGROUND: Paint = Paint::Role(ColourRole::Foreground);

/// A value: variables hold only numbers, but an expression may be a string.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Value {
    Num(f64),
    Str(String),
}

/// Where an expression is: its data field, if it is one, or else its span.
pub(crate) fn loc_of(e: &Expr) -> Location {
    e.data.clone().unwrap_or(Location::Source {
        origin: Origin(0),
        span: e.span,
    })
}

/// `%g` of `v`.
pub(crate) fn g(v: f64) -> String {
    format::sprintf("%g", &[Arg::Num(v)]).unwrap_or_default()
}

/// A step of [`Interp::eval`], which keeps its work on a stack of its own rather than
/// recursing, so that a tree as tall as `max_depth` cannot overflow the stack.
enum Task<'e> {
    /// Push the value of this expression.
    Eval(&'e Expr),
    /// Replace the values of this expression's operands, on top of the value stack,
    /// with its own value.
    Apply(&'e Expr),
    /// The left side of this `&&` or `||` is on top: decide, or evaluate the right.
    Logic(&'e Expr),
}

/// `v`, which must be a string since it is the value of `e`.
fn string(v: Value, e: &Expr) -> Res<String> {
    match v {
        Value::Str(s) => Ok(s),
        Value::Num(_) => Err(at(
            codes::TYPE,
            loc_of(e),
            "a number is used where a string is needed",
        )),
    }
}

fn finite(v: f64, e: &Expr) -> Res<f64> {
    if v.is_finite() {
        Ok(v)
    } else {
        Err(at(
            codes::NOT_FINITE,
            loc_of(e),
            "the value of the expression is not a finite number",
        ))
    }
}

fn truth(t: bool) -> f64 {
    f64::from(t)
}

/// The top value. The stack always holds the operands that a task expects, so the
/// default is never used.
fn pop(vals: &mut Vec<Value>) -> Value {
    vals.pop().unwrap_or(Value::Num(0.0))
}

/// The top `n` values, the deepest first.
fn pop_n(vals: &mut Vec<Value>, n: usize) -> Vec<Value> {
    vals.split_off(vals.len().saturating_sub(n))
}

/// Schedules a call or a `sprintf`: its format, if any, and its arguments, in order.
fn schedule<'e>(
    tasks: &mut Vec<Task<'e>>,
    e: &'e Expr,
    format: Option<&'e Expr>,
    args: &'e [Expr],
) {
    tasks.push(Task::Apply(e));
    tasks.extend(args.iter().rev().map(Task::Eval));
    tasks.extend(format.map(Task::Eval));
}

impl Interp<'_> {
    /// `v`, which must be a number since it is the value of `e`. A string from a data
    /// field, of a data source or a raw row, is `grap.data-empty` or
    /// `grap.data-not-number` at the field, and any other string is `grap.type`.
    pub(crate) fn number(&self, v: Value, e: &Expr) -> Res<f64> {
        match v {
            Value::Num(x) => Ok(x),
            Value::Str(s) => Err(match e.data.clone() {
                Some(loc) if s.trim_matches([' ', '\t']).is_empty() => at(
                    codes::DATA_EMPTY,
                    loc,
                    "the data field is empty, where a number is needed",
                ),
                Some(loc) => at(
                    codes::DATA_NOT_NUMBER,
                    loc,
                    "the data field is not a number, where a number is needed",
                ),
                None => at(
                    codes::TYPE,
                    loc_of(e),
                    "a string is used where a number is needed",
                ),
            }),
        }
    }

    /// The value of `e`, its operands evaluated from left to right.
    pub(crate) fn eval(&mut self, e: &Expr) -> Res<Value> {
        let mut tasks = alloc::vec![Task::Eval(e)];
        let mut vals: Vec<Value> = Vec::new();
        while let Some(task) = tasks.pop() {
            match task {
                Task::Eval(e) => match &e.kind {
                    ExprKind::Num(v) => vals.push(Value::Num(*v)),
                    ExprKind::Var(name) => match self.vars.get(name) {
                        Some(v) => vals.push(Value::Num(*v)),
                        None => {
                            // A name from a data field is a value only if it names a
                            // variable; otherwise the field is not a number.
                            let (code, loc, message) = match e.data.clone() {
                                Some(loc) => (
                                    codes::DATA_NOT_NUMBER,
                                    loc,
                                    alloc::format!(
                                        "the data field {name} is not a number or a variable with a value"
                                    ),
                                ),
                                None => (
                                    codes::UNDEFINED_VARIABLE,
                                    loc_of(e),
                                    alloc::format!("the variable {name} has no value yet"),
                                ),
                            };
                            return Err(at(code, loc, message));
                        }
                    },
                    ExprKind::Str(s) => match &s.kind {
                        StrKind::Lit(t) | StrKind::Math(t, _) => vals.push(Value::Str(t.clone())),
                        StrKind::Sprintf(format, args) => {
                            schedule(&mut tasks, e, Some(format), args);
                        }
                    },
                    ExprKind::Sprintf(format, args) => schedule(&mut tasks, e, Some(format), args),
                    ExprKind::Call(_, args) => schedule(&mut tasks, e, None, args),
                    ExprKind::Neg(a) | ExprKind::Not(a) => {
                        tasks.push(Task::Apply(e));
                        tasks.push(Task::Eval(a));
                    }
                    ExprKind::Bin(BinOp::Or | BinOp::And, _, a, _) => {
                        tasks.push(Task::Logic(e));
                        tasks.push(Task::Eval(a));
                    }
                    ExprKind::Bin(_, _, a, b) => {
                        tasks.push(Task::Apply(e));
                        tasks.push(Task::Eval(b));
                        tasks.push(Task::Eval(a));
                    }
                },
                Task::Logic(e) => {
                    if let ExprKind::Bin(op, _, a, b) = &e.kind {
                        let x = self.number(pop(&mut vals), a)?;
                        let or = *op == BinOp::Or;
                        if (x != 0.0) == or {
                            vals.push(Value::Num(truth(or)));
                        } else {
                            tasks.push(Task::Apply(e));
                            tasks.push(Task::Eval(b));
                        }
                    }
                }
                Task::Apply(e) => {
                    let v = self.apply(e, &mut vals)?;
                    vals.push(v);
                }
            }
        }
        Ok(pop(&mut vals))
    }

    /// The value of `e`, from the values of its operands on top of `vals`.
    fn apply(&mut self, e: &Expr, vals: &mut Vec<Value>) -> Res<Value> {
        let v = match &e.kind {
            ExprKind::Neg(a) => -self.number(pop(vals), a)?,
            ExprKind::Not(a) => truth(self.number(pop(vals), a)? == 0.0),
            ExprKind::Bin(op, op_span, a, b) => {
                let y = pop(vals);
                if matches!(op, BinOp::Or | BinOp::And) {
                    // The left side decided nothing, so the right side is the answer.
                    truth(self.number(y, b)? != 0.0)
                } else {
                    self.binary(*op, *op_span, (pop(vals), a), (y, b))?
                }
            }
            ExprKind::Call(f, args) => {
                let values = pop_n(vals, args.len());
                self.call(*f, values, args)?
            }
            ExprKind::Sprintf(format, args) => return self.sprintf_of(format, args, e.span, vals),
            ExprKind::Str(s) => match &s.kind {
                StrKind::Sprintf(format, args) => {
                    return self.sprintf_of(format, args, e.span, vals);
                }
                StrKind::Lit(t) | StrKind::Math(t, _) => return Ok(Value::Str(t.clone())),
            },
            ExprKind::Num(v) => *v,
            ExprKind::Var(_) => 0.0,
        };
        finite(v, e).map(Value::Num)
    }

    /// `sprintf(format, args…)` at `call`, from the values of its operands.
    fn sprintf_of(
        &mut self,
        format: &Expr,
        args: &[Expr],
        call: Span,
        vals: &mut Vec<Value>,
    ) -> Res<Value> {
        let mut values = pop_n(vals, args.len() + 1).into_iter();
        let text = string(values.next().unwrap_or(Value::Num(0.0)), format)?;
        self.format_values(format, &text, values.collect(), call)
            .map(Value::Str)
    }

    /// The value of `e`, which must be a number.
    pub(crate) fn num(&mut self, e: &Expr) -> Res<f64> {
        let v = self.eval(e)?;
        self.number(v, e)
    }

    fn binary(&self, op: BinOp, op_span: Span, a: (Value, &Expr), b: (Value, &Expr)) -> Res<f64> {
        if let BinOp::Eq | BinOp::Ne = op {
            let same = match (a.0, b.0) {
                (Value::Num(x), Value::Num(y)) => x == y,
                (Value::Str(x), Value::Str(y)) => x == y,
                _ => {
                    return Err(at(
                        codes::TYPE,
                        loc_of(b.1),
                        "== and != cannot compare a string with a number",
                    ));
                }
            };
            return Ok(truth(same == (op == BinOp::Eq)));
        }
        let x = self.number(a.0, a.1)?;
        let y = self.number(b.0, b.1)?;
        Ok(match op {
            BinOp::Lt => truth(x < y),
            BinOp::Le => truth(x <= y),
            BinOp::Gt => truth(x > y),
            BinOp::Ge => truth(x >= y),
            BinOp::Add => x + y,
            BinOp::Sub => x - y,
            BinOp::Mul => x * y,
            BinOp::Div | BinOp::Rem if y == 0.0 => {
                return Err(at(
                    codes::DIVIDE_BY_ZERO,
                    Location::Source {
                        origin: Origin(0),
                        span: op_span,
                    },
                    "division by zero",
                ));
            }
            BinOp::Div => x / y,
            // C's fmod: the sign of the dividend.
            BinOp::Rem => x - y * math::trunc(x / y),
            _ => math::pow(x, y),
        })
    }

    /// `f` of `values`, the values of `args`.
    fn call(&mut self, f: Func, values: Vec<Value>, args: &[Expr]) -> Res<f64> {
        let mut values = values.into_iter().zip(args);
        let Some((first, first_expr)) = values.next() else {
            // `rand()`, the only function of no arguments.
            return Ok(self.rng.next_f64());
        };
        if f == Func::Strlen {
            return Ok(string(first, first_expr)?.chars().count() as f64);
        }
        let x = self.number(first, first_expr)?;
        let y = match values.next() {
            Some((v, e)) => self.number(v, e)?,
            None => 0.0,
        };
        Ok(match f {
            Func::Log => math::log10(x),
            Func::Exp => math::pow(10.0, x),
            Func::Int => math::trunc(x),
            Func::Sin => math::sin(x),
            Func::Cos => math::cos(x),
            Func::Sqrt => math::sqrt(x),
            Func::Floor => math::floor(x),
            Func::Ceil => math::ceil(x),
            Func::Ln => math::ln(x),
            Func::Eexp => math::exp(x),
            Func::Atan2 => math::atan2(x, y),
            Func::Min => {
                if y < x {
                    y
                } else {
                    x
                }
            }
            Func::Max => {
                if x < y {
                    y
                } else {
                    x
                }
            }
            Func::Rand | Func::Strlen => 0.0,
        })
    }

    /// `values` in `text`, the value of the format `format`, for the call at `call`.
    fn format_values(
        &mut self,
        format: &Expr,
        text: &str,
        values: Vec<Value>,
        call: Span,
    ) -> Res<String> {
        let list: Vec<Arg<'_>> = values
            .iter()
            .map(|v| match v {
                Value::Num(n) => Arg::Num(*n),
                Value::Str(s) => Arg::Str(s),
            })
            .collect();
        let out = format::sprintf(text, &list).map_err(|e| format_error(&e, loc_of(format)))?;
        if list.len() > conversions(text) {
            self.warn_once(
                codes::SURPLUS_ARGS,
                call,
                "sprintf is given more values than its format uses; the rest are ignored",
            );
        }
        Ok(out)
    }

    /// The text of a string.
    pub(crate) fn str_value(&mut self, s: &StrExpr) -> Res<String> {
        match &s.kind {
            StrKind::Lit(t) | StrKind::Math(t, _) => Ok(t.clone()),
            StrKind::Sprintf(format, args) => {
                let v = self.eval(format)?;
                let text = string(v, format)?;
                let mut values = Vec::with_capacity(args.len());
                for a in args {
                    values.push(self.eval(a)?);
                }
                self.format_values(format, &text, values, s.span)
            }
        }
    }

    /// A string as one line of text, with its modifiers.
    pub(crate) fn text(&mut self, s: &StrExpr) -> Res<TextSpec> {
        let text = self.str_value(s)?;
        let size_pt = match &s.mods.size {
            None => self.font_size,
            Some((rel, e)) => {
                let v = self.num(e)?;
                let size = match rel {
                    SizeRel::Abs => v,
                    SizeRel::Plus => self.font_size + v,
                    SizeRel::Minus => self.font_size - v,
                };
                let size = finite(size, e)?;
                if size <= 0.0 {
                    return Err(at(
                        codes::BAD_SIZE,
                        loc_of(e),
                        "the size of text must be above 0 points",
                    ));
                }
                size
            }
        };
        Ok(TextSpec {
            text,
            math: matches!(s.kind, StrKind::Math(..)),
            just: s.mods.just,
            size_pt,
            clipped: s.mods.clipped.unwrap_or(true),
            paint: s.mods.colour.unwrap_or(FOREGROUND),
            math_at: match &s.kind {
                StrKind::Math(_, literal) => Some(MathAt {
                    whole: Span {
                        start: s.span.start.min(literal.start),
                        end: literal.end.max(s.span.start),
                    },
                    literal: *literal,
                }),
                _ => None,
            },
        })
    }

    /// Plain text at the base size.
    pub(crate) fn plain_text(&self, text: String) -> TextSpec {
        TextSpec {
            text,
            math: false,
            just: None,
            size_pt: self.font_size,
            clipped: true,
            paint: FOREGROUND,
            math_at: None,
        }
    }

    /// `v` in `format`, `%g` by default, as a line of text with the format's modifiers.
    pub(crate) fn formatted(&mut self, format: Option<&StrExpr>, v: f64) -> Res<TextSpec> {
        let Some(f) = format else {
            return Ok(self.plain_text(g(v)));
        };
        let spec = self.text(f)?;
        apply_format_with(spec, f, v, |f, v| format::sprintf(f, &[Arg::Num(v)]))
    }

    /// The label of a tick or grid line at `v`: `%g` with no string, none for `""`,
    /// a literal string as a format when it has a `%`, and otherwise the string as it
    /// is. A `sprintf` has been formatted by its author already, so its `%` is text.
    pub(crate) fn tick_label(&mut self, label: Option<&StrExpr>, v: f64) -> Res<Option<TextSpec>> {
        let Some(f) = label else {
            let text = crate::layout::ticks::tick_label("%g", v).unwrap_or_default();
            return Ok(Some(self.plain_text(text)));
        };
        let spec = self.text(f)?;
        if spec.text.is_empty() {
            Ok(None)
        } else if matches!(f.kind, StrKind::Lit(_)) && spec.text.contains('%') {
            // A label that reads as -0 reads as 0, as an automatic one does.
            apply_format_with(spec, f, v, crate::layout::ticks::tick_label).map(Some)
        } else {
            Ok(Some(spec))
        }
    }
}

/// `spec` with its text, the format `f`, applied to `v`, through `apply`. An error is
/// located over `f`.
fn apply_format_with(
    mut spec: TextSpec,
    f: &StrExpr,
    v: f64,
    apply: fn(&str, f64) -> Result<String, FormatError>,
) -> Res<TextSpec> {
    spec.text = apply(&spec.text, v).map_err(|e| {
        format_error(
            &e,
            Location::Source {
                origin: Origin(0),
                span: f.span,
            },
        )
    })?;
    Ok(spec)
}

/// The number of conversions in a format that [`format::sprintf`] accepted.
fn conversions(format: &str) -> usize {
    let mut n = 0;
    let mut chars = format.chars();
    while let Some(c) = chars.next() {
        if c != '%' {
            continue;
        }
        let conv = chars.find(|c| !matches!(c, '-' | '+' | ' ' | '#' | '0'..='9' | '.'));
        if conv.is_some_and(|c| c != '%') {
            n += 1;
        }
    }
    n
}

fn format_error(e: &FormatError, loc: Location) -> figure_base::Diagnostic {
    let message = match e.kind {
        FormatErrorKind::NoConversion => "the format has no conversion",
        FormatErrorKind::BadConversion => {
            "the format has a conversion other than %d %i %f %e %g %s and %%"
        }
        FormatErrorKind::WidthTooLarge => "a width in the format is larger than 64",
        FormatErrorKind::PrecisionTooLarge => "a precision in the format is larger than 64",
        FormatErrorKind::MissingArgument => "the format has more conversions than values",
        FormatErrorKind::WrongArgument => "a value is of the wrong kind for its conversion",
        FormatErrorKind::NotFinite => "a value for %d or %i is not finite",
        _ => "the format cannot be used",
    };
    at(codes::FORMAT, loc, message)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_conversions() {
        assert_eq!(conversions("%g"), 1);
        assert_eq!(conversions("%% %-05.2f %s"), 2);
        assert_eq!(conversions("a%%b"), 0);
    }
}

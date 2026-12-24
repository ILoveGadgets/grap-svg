//! The expander: `define` and macro calls, `thru NAME`, raw data lines, and the value
//! substitution of a data row into a `copy … thru` template.
//!
//! Macros are lexical: a body is kept as its span of the source, and lexed again at each
//! call, so that its tokens keep the definition's spans. The expander keeps a stack of
//! frames, one for the source text and one for each body being read, and reads the
//! next token from the top one.
//!
//! # The budget
//!
//! Every token counts against `max_tokens` as it enters the stream, before anything
//! is allocated for it: each token lexed from the source or a body, each copy of a
//! macro argument however many times a body uses it, and each token the expander makes
//! (a `thru NAME`'s braces and a `Rows`). A token counts as one, and one more for each
//! 64 bytes of its source text or its content, whichever is longer, as in eqn-svg. A
//! macro call's own name and brackets count as well, so that calls that write nothing
//! are bounded too. Each call, and each `thru NAME`, is also charged one more, plus
//! one for each 64 bytes of the body it lexes again, so that the bytes lexed are
//! bounded by about 64 times `max_tokens` however long a body is. `substitute`
//! charges its output to the same budget.
//!
//! This module is public for the sake of the tests and the later stages of this crate,
//! and is not part of the API.

use crate::codes;
use crate::lex::{
    KEYWORDS, KnownBlock, KnownRaw, Lexeme, Lexer, RawEnd, RawWatch, Seen, TokKind, TokLoc, Token,
    Watched, read_raw, scan, span_of,
};
use crate::library;
use alloc::collections::BTreeMap;
use alloc::rc::Rc;
use alloc::string::String;
use alloc::vec::Vec;
use figure_base::{Code, Diagnostic, Limits, Origin, Span};

/// One row of data, for [`substitute`]: each field's text, and the location its tokens
/// take.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FieldRow<'a> {
    /// The fields, in order. A `TokLoc::Data` field's `at` is set by [`substitute`] to
    /// the `$n` it replaces.
    pub fields: Vec<(&'a str, TokLoc)>,
}

/// Expands `source`: it runs the `define`s, expands macro calls and `thru NAME`, and
/// reads raw data lines into `Rows` tokens. It returns the whole stream, or the first
/// error, which may be the lexer's.
pub fn expand(source: &str, limits: &Limits) -> Result<Vec<Token>, Diagnostic> {
    expand_traced(source, limits).0.map(|(tokens, _)| tokens)
}

/// [`expand`], with the count it charged to the budget, which a run's `copy` rows go
/// on charging, and the raw data blocks it read, for `check` to read the source as the
/// expander did.
pub(crate) fn expand_traced(
    source: &str,
    limits: &Limits,
) -> (Result<(Vec<Token>, u32), Diagnostic>, KnownRaw) {
    let mut expander = Expander {
        source,
        budget: Budget {
            count: 0,
            max: limits.max_tokens,
        },
        max_depth: limits.max_depth.min(Limits::DEPTH_CEILING),
        macros: BTreeMap::new(),
        frames: alloc::vec![Frame::new(Lexer::new(source, 0), Rc::default(), None)],
        out: Vec::new(),
        watch: RawWatch::default(),
        known: KnownRaw::default(),
        reading_library: false,
    };
    let result = expander.load_library().and_then(|()| expander.run());
    let mut known = expander.known;
    known.upto = match result {
        Ok(()) => source.len(),
        Err(_) => expander.frames[0].lexer.offset(),
    };
    let charged = expander.budget.count;
    (result.map(|()| (expander.out, charged)), known)
}

/// The one token a field's text becomes (spec §5.2), located at `loc`.
///
/// The text is trimmed of spaces and tabs. A number is an optional sign (`+`, `-` or
/// U+2212), digits with an optional fraction or a leading `.`, and an optional exponent;
/// one too large to be finite is a string. A name of `[A-Za-z][A-Za-z0-9_]*` that is not
/// a keyword is a word. Anything else is a string of the untrimmed text.
pub fn field_token(text: &str, loc: TokLoc) -> Token {
    let trimmed = text.trim_matches([' ', '\t']);
    let kind = if let Some(v) = field_number(trimmed) {
        TokKind::Number(v)
    } else if is_name(trimmed) && !KEYWORDS.contains(&trimmed) {
        TokKind::Word(String::from(trimmed))
    } else {
        TokKind::Str(String::from(text))
    };
    Token { kind, loc }
}

/// Substitutes `row` into a `copy … thru` template, by value.
///
/// Each `$n` becomes the one token of field n by [`field_token`], with the field's
/// location; a `TokLoc::Data` location's `at` is the span of the `$n`. A field that the
/// row does not have is `grap.missing-field`, and a `$n` straight after `math` is
/// `grap.data-in-math`, since data must never become notation. In a string, `$n` is
/// replaced by the field's text as content, unless the string follows `math`, and is
/// left as it is if the row has no field n. A string straight after `color`, `colour`,
/// `fill` or `fillcolor` that took a field is located at the first field it took, as a
/// `$n` is, since it is that field's value. Each output token is charged to `budget`,
/// as the module explains, up to `limits.max_tokens`.
pub fn substitute(
    template: &[Token],
    row: &FieldRow<'_>,
    limits: &Limits,
    budget: &mut u32,
) -> Result<Vec<Token>, Diagnostic> {
    let mut charge = Budget {
        count: *budget,
        max: limits.max_tokens,
    };
    let result = substitute_charged(template, row, &mut charge);
    *budget = charge.count;
    result
}

fn substitute_charged(
    template: &[Token],
    row: &FieldRow<'_>,
    charge: &mut Budget,
) -> Result<Vec<Token>, Diagnostic> {
    let field = |n: usize| n.checked_sub(1).and_then(|i| row.fields.get(i));
    let mut out = Vec::with_capacity(template.len());
    let mut after_math = false;
    let mut after_colour = false;
    for token in template {
        let at = loc_span(&token.loc);
        let made = match &token.kind {
            TokKind::Dollar(_) if after_math => {
                return Err(error(
                    codes::DATA_IN_MATH,
                    at,
                    "a data field cannot follow math, which would make it notation",
                ));
            }
            TokKind::Dollar(n) => {
                let Some((text, loc)) = field(usize::from(*n)) else {
                    return Err(error(
                        codes::MISSING_FIELD,
                        at,
                        "this row has no field for this $",
                    ));
                };
                charge.take(1 + text.len() / 64, at)?;
                field_token(text, field_loc(loc, at))
            }
            TokKind::Str(s) if !after_math => {
                let value = |n: usize| field(n).map(|f| f.0);
                let len = interpolated_len(s, value);
                charge.take(1 + len / 64, at)?;
                // A colour string that took a field is that field's value, so that a
                // bad colour is reported at the field (the first, if it took several).
                let loc = match first_interpolated(s, value).and_then(field) {
                    Some((_, loc)) if after_colour => field_loc(loc, at),
                    _ => token.loc.clone(),
                };
                Token {
                    kind: TokKind::Str(interpolate(s, value)),
                    loc,
                }
            }
            _ => {
                charge.take(cost(token), at)?;
                token.clone()
            }
        };
        after_math = matches!(&token.kind, TokKind::Word(w) if w == "math");
        after_colour = matches!(&token.kind, TokKind::Word(w)
            if matches!(w.as_str(), "color" | "colour" | "fill" | "fillcolor"));
        out.push(made);
    }
    Ok(out)
}

/// The fields that [`substitute`] can read from a row for `template`, as a mask with
/// bit n set for `$n`: each `$n` token, and each `$n` in a string. Bit 0 is never set.
pub(crate) fn fields_used(template: &[Token]) -> u128 {
    let mut mask = 0u128;
    for token in template {
        match &token.kind {
            TokKind::Dollar(n) => mask |= 1 << (n % 128),
            TokKind::Str(s) => {
                let mut rest = s.as_str();
                while let Some(k) = rest.find('$') {
                    let after = &rest[k + 1..];
                    let (n, digits) = dollar_at(after);
                    if digits > 0 && n < 128 {
                        mask |= 1 << n;
                    }
                    rest = after;
                }
            }
            _ => {}
        }
    }
    mask & !1
}

/// The value of a field that is a number by `field_token`'s grammar.
fn field_number(text: &str) -> Option<f64> {
    let (negative, digits) = if let Some(rest) = text.strip_prefix('\u{2212}') {
        (true, rest)
    } else if let Some(rest) = text.strip_prefix('-') {
        (true, rest)
    } else {
        (false, text.strip_prefix('+').unwrap_or(text))
    };
    let b = digits.as_bytes();
    let run = |from: usize| {
        b.get(from..)
            .map_or(0, |r| r.iter().take_while(|c| c.is_ascii_digit()).count())
    };
    let whole = run(0);
    let mut end = whole;
    let mut fraction = 0;
    if b.get(end) == Some(&b'.') {
        fraction = run(end + 1);
        end += 1 + fraction;
    }
    if whole == 0 && fraction == 0 {
        return None;
    }
    if matches!(b.get(end), Some(b'e' | b'E')) {
        end += 1;
        if matches!(b.get(end), Some(b'+' | b'-')) {
            end += 1;
        }
        let exponent = run(end);
        if exponent == 0 {
            return None;
        }
        end += exponent;
    }
    if end != b.len() {
        return None;
    }
    let v: f64 = digits.parse().ok()?;
    if !v.is_finite() {
        return None;
    }
    Some(if negative { -v } else { v })
}

/// Whether `text` is `[A-Za-z][A-Za-z0-9_]*`.
fn is_name(text: &str) -> bool {
    let mut bytes = text.bytes();
    bytes.next().is_some_and(|b| b.is_ascii_alphabetic())
        && bytes.all(|b| b.is_ascii_alphanumeric() || b == b'_')
}

/// The span a token's location points at in the source.
fn loc_span(loc: &TokLoc) -> Span {
    match loc {
        TokLoc::Source(span) | TokLoc::Raw(span) => *span,
        TokLoc::Data { at, .. } => *at,
    }
}

/// The length of a token's name or text.
fn payload_len(kind: &TokKind) -> usize {
    match kind {
        TokKind::Word(s) | TokKind::Str(s) => s.len(),
        _ => 0,
    }
}

/// The `$n` in a string: the value of `n` and the bytes it takes after the `$`, or 0.
fn dollar_at(after: &str) -> (usize, usize) {
    let digits = after.bytes().take(2).take_while(u8::is_ascii_digit).count();
    let n = after[..digits].parse().unwrap_or(0);
    (n, digits)
}

/// A field's location for a token substituted at `at`: a data source's field is
/// located by row and field, with `at` the span of what it replaced; a raw row's
/// field keeps its span.
fn field_loc(loc: &TokLoc, at: Span) -> TokLoc {
    match loc.clone() {
        TokLoc::Data {
            name, row, field, ..
        } => TokLoc::Data {
            name,
            row,
            field,
            at,
        },
        source => source,
    }
}

/// The first `$n` of `s` that `interpolate` replaces, if any.
fn first_interpolated<'t>(s: &str, value: impl Fn(usize) -> Option<&'t str>) -> Option<usize> {
    let mut rest = s;
    while let Some(k) = rest.find('$') {
        let after = &rest[k + 1..];
        let (n, digits) = dollar_at(after);
        if digits > 0 && value(n).is_some() {
            return Some(n);
        }
        rest = after;
    }
    None
}

/// The length of `s` once `interpolate` has replaced its `$n`.
fn interpolated_len<'t>(s: &str, value: impl Fn(usize) -> Option<&'t str>) -> usize {
    let mut len = 0usize;
    let mut rest = s;
    while let Some(k) = rest.find('$') {
        let after = &rest[k + 1..];
        let (n, digits) = dollar_at(after);
        match value(n) {
            Some(text) if digits > 0 => {
                len = len.saturating_add(k).saturating_add(text.len());
                rest = &after[digits..];
            }
            _ => {
                len = len.saturating_add(k + 1);
                rest = after;
            }
        }
    }
    len.saturating_add(rest.len())
}

/// `s` with each `$n` for which `value` has a text replaced by it.
fn interpolate<'t>(s: &str, value: impl Fn(usize) -> Option<&'t str>) -> String {
    let mut out = String::new();
    let mut rest = s;
    while let Some(k) = rest.find('$') {
        out.push_str(&rest[..k]);
        let after = &rest[k + 1..];
        let (n, digits) = dollar_at(after);
        match value(n) {
            Some(text) if digits > 0 => {
                out.push_str(text);
                rest = &after[digits..];
            }
            _ => {
                out.push('$');
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out
}

/// The count of tokens charged so far, against the limit.
#[derive(Debug)]
struct Budget {
    count: u32,
    max: u32,
}

impl Budget {
    /// Charges `cost`, or fails with `limit.tokens` at `at` if that crosses the limit.
    fn take(&mut self, cost: usize, at: Span) -> Result<(), Diagnostic> {
        let cost = u32::try_from(cost).unwrap_or(u32::MAX);
        self.count = self.count.saturating_add(cost);
        if self.count > self.max {
            return Err(Diagnostic::error(
                codes::LIMIT_TOKENS,
                Origin(0),
                at,
                "the expansion has more tokens than the limit allows",
            ));
        }
        Ok(())
    }
}

/// A macro argument: its tokens, and its source text for strings.
#[derive(Debug, Default, Clone)]
struct Arg {
    tokens: Vec<Token>,
    text: String,
}

/// The source text, or one macro body being read.
#[derive(Debug)]
struct Frame<'a> {
    lexer: Lexer<'a>,
    args: Rc<Vec<Arg>>,
    /// Tokens to read before the lexer's, last first: the copies of an argument, a
    /// token read ahead and put back, and a `thru NAME`'s closing brace. Each has
    /// been charged, and each says whether it was lexed from this frame's text.
    pending: Vec<(Token, bool)>,
    /// The span of the outermost call, in the source text, or `None` for the source
    /// frame. Limits that a body crosses are located there.
    origin: Option<Span>,
    /// For a library body, the span that every token lexed from it takes: the call's.
    /// Tokens are charged by their own span, then relocated.
    relocate: Option<Span>,
}

impl<'a> Frame<'a> {
    fn new(lexer: Lexer<'a>, args: Rc<Vec<Arg>>, origin: Option<Span>) -> Frame<'a> {
        Frame {
            lexer,
            args,
            pending: Vec::new(),
            origin,
            relocate: None,
        }
    }

    /// `token`, located at the call if this frame is a library body's.
    fn located(&self, mut token: Token) -> Token {
        if let Some(at) = self.relocate {
            token.loc = TokLoc::Source(at);
        }
        token
    }

    /// Where a limit crossed by `at` in this frame is located.
    fn limit_at(&self, at: Span) -> Span {
        self.origin.unwrap_or(at)
    }

    /// The next token of this frame, charged, with whether it was lexed from its text;
    /// `None` at its end. A `$n` with an argument n is replaced by the argument's
    /// tokens, and a `$n` in a string by the argument's text.
    fn next(&mut self, budget: &mut Budget) -> Result<Option<(Token, bool)>, Diagnostic> {
        loop {
            if let Some(item) = self.pending.pop() {
                return Ok(Some(item));
            }
            let Some(item) = self.lexer.next_token() else {
                return Ok(None);
            };
            let mut token = item?;
            let at = loc_span(&token.loc);
            let limit_at = self.limit_at(at);
            match &mut token.kind {
                TokKind::Dollar(n) => {
                    if let Some(arg) = usize::from(*n)
                        .checked_sub(1)
                        .and_then(|i| self.args.get(i))
                    {
                        for t in &arg.tokens {
                            budget.take(cost(t), limit_at)?;
                        }
                        self.pending
                            .extend(arg.tokens.iter().rev().map(|t| (t.clone(), false)));
                        continue;
                    }
                }
                TokKind::Str(s) if !self.args.is_empty() => {
                    let args = &*self.args;
                    let value = |n: usize| {
                        n.checked_sub(1)
                            .and_then(|i| args.get(i))
                            .map(|a| a.text.as_str())
                    };
                    let len = interpolated_len(s, value).max(span_len(at));
                    budget.take(1 + len / 64, limit_at)?;
                    *s = interpolate(s, value);
                    return Ok(Some((self.located(token), true)));
                }
                _ => {}
            }
            budget.take(cost(&token), limit_at)?;
            return Ok(Some((self.located(token), true)));
        }
    }
}

/// The length of a span.
fn span_len(span: Span) -> usize {
    span.end.saturating_sub(span.start) as usize
}

/// What a token costs: one, and one more for each 64 bytes of its source text or its
/// content, whichever is longer.
fn cost(token: &Token) -> usize {
    let len = span_len(loc_span(&token.loc)).max(payload_len(&token.kind));
    1 + len / 64
}

/// A token, the frame it came from, and whether it was lexed from that frame's text.
#[derive(Debug)]
struct Item {
    token: Token,
    lexed: bool,
    frame: usize,
}

/// A macro: its body, as a byte range of the source, and the arguments it was defined
/// under.
#[derive(Clone)]
struct Macro {
    body: (usize, usize),
    /// Whether the body is a range of the library's text and not of the source.
    library: bool,
    /// The arguments of the call whose body held the `define`, if any. Macros are
    /// textual (spec §10.1), so that call's `$n` were in the body when it was defined.
    outer: Rc<Vec<Arg>>,
}

struct Expander<'a> {
    source: &'a str,
    budget: Budget,
    max_depth: u32,
    /// Each macro's body, as a byte range of the source, with the arguments of the
    /// call whose body defined it, which fill its `$n` before a call's own do.
    macros: BTreeMap<String, Macro>,
    frames: Vec<Frame<'a>>,
    out: Vec<Token>,
    watch: RawWatch,
    known: KnownRaw,
    /// Whether the library is being read, so that its `define`s make library macros.
    reading_library: bool,
}

fn error(code: Code, at: Span, message: &str) -> Diagnostic {
    Diagnostic::error(code, Origin(0), at, message)
}

impl<'a> Expander<'a> {
    /// Reads the library's `define`s into the macro table, charging them as the user's
    /// would be. Its tokens are dropped and the span of everything it does is empty, at
    /// the start of the source, so that nothing is ever located in library text.
    fn load_library(&mut self) -> Result<(), Diagnostic> {
        let nowhere = span_of(0, 0);
        let mut frame = Frame::new(Lexer::new(library::SOURCE, 0), Rc::default(), Some(nowhere));
        frame.relocate = Some(nowhere);
        let user = core::mem::replace(&mut self.frames, alloc::vec![frame]);
        self.reading_library = true;
        let result = self.run();
        self.reading_library = false;
        self.frames = user;
        self.out.clear();
        self.watch = RawWatch::default();
        result
    }

    fn run(&mut self) -> Result<(), Diagnostic> {
        while let Some(item) = self.next_item()? {
            self.step(item)?;
        }
        Ok(())
    }

    /// The next token of the top frame, dropping the frames that have ended.
    fn next_item(&mut self) -> Result<Option<Item>, Diagnostic> {
        loop {
            let frame = self.frames.len() - 1;
            if let Some((token, lexed)) = self.frames[frame].next(&mut self.budget)? {
                return Ok(Some(Item {
                    token,
                    lexed,
                    frame,
                }));
            }
            if frame == 0 {
                return Ok(None);
            }
            self.frames.pop();
        }
    }

    /// Handles one token.
    fn step(&mut self, item: Item) -> Result<(), Diagnostic> {
        if let TokKind::Word(word) = &item.token.kind {
            match word.as_str() {
                "define" | "undefine" => return self.define(item),
                "thru" | "through" => {
                    self.emit(item.token, item.frame)?;
                    return self.thru();
                }
                name => {
                    if let Some(m) = self.macros.get(name).cloned() {
                        return self.call(item, m);
                    }
                }
            }
        }
        self.emit(item.token, item.frame)
    }

    /// Writes a token to the output, and reads the raw lines it may start.
    fn emit(&mut self, token: Token, frame: usize) -> Result<(), Diagnostic> {
        let at = loc_span(&token.loc);
        let seen = match &token.kind {
            TokKind::Word(w) => Seen::Word(w),
            TokKind::Str(s) => Seen::Str(s),
            TokKind::Op("{") => Seen::Open,
            TokKind::Op("}") => Seen::Close,
            TokKind::Sep
                if frame == 0
                    && self.source.get(at.start as usize..at.end as usize) == Some("\n") =>
            {
                Seen::Newline
            }
            _ => Seen::Other,
        };
        let watched = self.watch.feed(seen, at, frame > 0);
        self.out.push(token);
        match watched {
            Watched::Nothing => Ok(()),
            Watched::InMacro(at) => Err(error(
                codes::RAW_IN_MACRO,
                at,
                "raw data lines can be read only from the source, not from a macro body",
            )),
            Watched::Rows(end, at) => self.raw(&end, at),
        }
    }

    /// Reads the raw lines after the line feed just written, as one `Rows` token.
    fn raw(&mut self, end: &RawEnd, at: Span) -> Result<(), Diagnostic> {
        let lexer = &mut self.frames[0].lexer;
        let from = lexer.offset();
        let block = read_raw(self.source, from, end);
        let Some((line_start, line_end)) = block.end else {
            return Err(error(
                codes::UNCLOSED_DATA,
                at,
                "the data lines are not ended before the end of the text",
            ));
        };
        lexer.seek(line_end);
        self.known.blocks.push(KnownBlock {
            start: from,
            fields: block
                .rows
                .iter()
                .flat_map(|r| &r.fields)
                .map(|f| f.1)
                .collect(),
            end_line: (line_start, line_end),
        });
        let span = span_of(from, line_end);
        self.budget.take(1, span)?;
        self.out.push(Token {
            kind: TokKind::Rows(block.rows),
            loc: TokLoc::Source(span),
        });
        Ok(())
    }

    /// Where a call at `at` in `frame` is said to start: its own span in the source,
    /// or the outermost call's.
    fn origin(&self, frame: usize, at: Span) -> Span {
        self.frames[frame].limit_at(at)
    }

    /// Pushes a frame for a macro body, if the depth and the budget allow it. The
    /// body's length is charged, since it is lexed again.
    fn push(
        &mut self,
        m: &Macro,
        args: Rc<Vec<Arg>>,
        origin: Span,
        at: Span,
    ) -> Result<(), Diagnostic> {
        let body = m.body;
        let depth = u32::try_from(self.frames.len()).unwrap_or(u32::MAX);
        if depth > self.max_depth {
            return Err(error(
                codes::LIMIT_DEPTH,
                origin,
                "macros are nested deeper than the limit allows",
            ));
        }
        self.budget
            .take(1 + body.1.saturating_sub(body.0) / 64, origin)?;
        let whole = if m.library {
            library::SOURCE
        } else {
            self.source
        };
        let text = whole.get(body.0..body.1).unwrap_or("");
        let base = u32::try_from(body.0).unwrap_or(u32::MAX);
        let mut frame = Frame::new(Lexer::new(text, base), args, Some(origin));
        if m.library {
            frame.relocate = Some(at);
        }
        self.frames.push(frame);
        Ok(())
    }

    /// A call of a macro, with its arguments if a `(` follows its name directly. A `$n`
    /// that the macro's outer arguments have is theirs; the call's fill the rest.
    fn call(&mut self, item: Item, m: Macro) -> Result<(), Diagnostic> {
        let at = loc_span(&item.token.loc);
        let origin = self.origin(item.frame, at);
        let frame = item.frame;
        let mut args = Vec::new();
        match self.frames[frame].next(&mut self.budget)? {
            Some((t, _)) if t.kind == TokKind::Op("(") && loc_span(&t.loc).start == at.end => {
                args = self.arguments(frame, loc_span(&t.loc))?;
            }
            Some(other) => self.frames[frame].pending.push(other),
            None => {}
        }
        let args = if args.len() <= m.outer.len() {
            Rc::clone(&m.outer)
        } else if m.outer.is_empty() {
            Rc::new(args)
        } else {
            // The outer arguments are copied in front of the call's, and charged.
            for t in m.outer.iter().flat_map(|a| &a.tokens) {
                self.budget.take(cost(t), origin)?;
            }
            let mut all = Vec::with_capacity(args.len());
            all.extend(m.outer.iter().cloned());
            all.extend(args.into_iter().skip(m.outer.len()));
            Rc::new(all)
        };
        self.push(&m, args, origin, at)
    }

    /// The arguments of a call, read from `frame` after the `(` at `open`, up to the
    /// matching `)`, split at the commas outside nested parentheses. `()` is none.
    fn arguments(&mut self, frame: usize, open: Span) -> Result<Vec<Arg>, Diagnostic> {
        let mut args = Vec::new();
        let mut arg = Arg::default();
        let mut nesting = 0u32;
        loop {
            let Some((token, _)) = self.frames[frame].next(&mut self.budget)? else {
                return Err(error(
                    codes::UNCLOSED_BLOCK,
                    open,
                    "the macro call's arguments need a closing )",
                ));
            };
            match token.kind {
                TokKind::Op("(") => nesting += 1,
                TokKind::Op(")") if nesting == 0 => {
                    if !(args.is_empty() && arg.tokens.is_empty()) {
                        args.push(arg);
                    }
                    return Ok(args);
                }
                TokKind::Op(")") => nesting -= 1,
                TokKind::Op(",") if nesting == 0 => {
                    args.push(core::mem::take(&mut arg));
                    continue;
                }
                _ => {}
            }
            let span = loc_span(&token.loc);
            if arg
                .tokens
                .last()
                .is_some_and(|last| loc_span(&last.loc).end != span.start)
            {
                arg.text.push(' ');
            }
            let text = self
                .source
                .get(span.start as usize..span.end as usize)
                .unwrap_or("");
            arg.text.push_str(text);
            arg.tokens.push(token);
        }
    }

    /// After a `thru`: a macro's name becomes its body in braces.
    fn thru(&mut self) -> Result<(), Diagnostic> {
        let Some(item) = self.next_item()? else {
            return Ok(());
        };
        let TokKind::Word(name) = &item.token.kind else {
            self.frames[item.frame]
                .pending
                .push((item.token, item.lexed));
            return Ok(());
        };
        let at = loc_span(&item.token.loc);
        let Some(m) = self.macros.get(name).cloned() else {
            return Err(error(
                codes::UNKNOWN_MACRO,
                at,
                "thru needs a { body } or the name of a macro",
            ));
        };
        let origin = self.origin(item.frame, at);
        let brace = |op| Token {
            kind: TokKind::Op(op),
            loc: TokLoc::Source(at),
        };
        self.budget.take(2, origin)?;
        self.emit(brace("{"), item.frame)?;
        self.frames[item.frame].pending.push((brace("}"), false));
        self.push(&m, Rc::clone(&m.outer), origin, at)
    }

    /// `define NAME BODY` or `undefine NAME`, read from the frame's own text.
    fn define(&mut self, item: Item) -> Result<(), Diagnostic> {
        let at = loc_span(&item.token.loc);
        let undefine = item.token.kind == TokKind::Word(String::from("undefine"));
        if !item.lexed {
            return Err(error(
                codes::BAD_DEFINE,
                at,
                "a define must be written out, not passed in a macro argument",
            ));
        }
        let lexer = &mut self.frames[item.frame].lexer;
        let name = match lexer.next_token() {
            None => None,
            Some(token) => Some(token?),
        };
        let name = match name {
            Some(Token {
                kind: TokKind::Word(name),
                loc,
            }) => {
                let span = loc_span(&loc);
                if KEYWORDS.contains(&name.as_str()) {
                    return Err(error(
                        codes::BAD_DEFINE,
                        span,
                        "a keyword cannot be defined or undefined",
                    ));
                }
                name
            }
            Some(Token {
                kind: TokKind::Sep, ..
            })
            | None => {
                return Err(error(codes::BAD_DEFINE, at, "a define needs a name"));
            }
            Some(other) => {
                return Err(error(
                    codes::BAD_DEFINE,
                    loc_span(&other.loc),
                    "a macro's name must be a word",
                ));
            }
        };
        if undefine {
            self.macros.remove(&name);
            return Ok(());
        }
        let text = lexer.text();
        let base = lexer.base() as usize;
        let from = lexer.offset();
        let rest = &text[from..];
        let open = from + (rest.len() - rest.trim_start_matches([' ', '\t', '\r', '\n']).len());
        let unclosed = || {
            error(
                codes::UNCLOSED_BLOCK,
                at,
                "the macro's body is not closed before the end of its text",
            )
        };
        let Some(delimiter) = text[open..].chars().next() else {
            return Err(unclosed());
        };
        let (start, end, after) = if delimiter == '{' {
            matching_brace(text, open).ok_or_else(unclosed)?
        } else {
            let start = open + delimiter.len_utf8();
            let len = text[start..].find(delimiter).ok_or_else(unclosed)?;
            (start, start + len, start + len + delimiter.len_utf8())
        };
        lexer.seek(after);
        let outer = Rc::clone(&self.frames[item.frame].args);
        self.macros.insert(
            name,
            Macro {
                body: (base + start, base + end),
                library: self.reading_library,
                outer,
            },
        );
        Ok(())
    }
}

/// The body inside the `{` at byte `open` of `text`: its start and end, and the byte
/// after the matching `}`. Braces in strings and comments do not count.
fn matching_brace(text: &str, open: usize) -> Option<(usize, usize, usize)> {
    let mut nesting = 0u32;
    let mut i = open + 1;
    while let Some((lexeme, end)) = scan(text, i) {
        match lexeme {
            Lexeme::Op("{") => nesting += 1,
            Lexeme::Op("}") if nesting == 0 => return Some((open + 1, i, end)),
            Lexeme::Op("}") => nesting -= 1,
            _ => {}
        }
        i = end;
    }
    None
}

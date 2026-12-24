//! The lexer: grap's text as tokens, with spans offset by a base.
//!
//! The scanner, `scan`, is shared with the highlighter, so that the two cannot
//! disagree about where a token ends. This module is public for the sake of the tests
//! and the later stages of this crate, and is not part of the API.

use crate::codes;
use alloc::string::String;
use alloc::vec::Vec;
use figure_base::{Diagnostic, Origin, Span};

/// The reserved words. Functions, and `log`, `x` and `y`, are not reserved: the parser
/// recognises them by context.
pub const KEYWORDS: &[&str] = &[
    "frame",
    "ht",
    "wid",
    "top",
    "bot",
    "bottom",
    "left",
    "right",
    "label",
    "ticks",
    "tick",
    "grid",
    "coord",
    "draw",
    "new",
    "next",
    "at",
    "plot",
    "line",
    "arrow",
    "circle",
    "radius",
    "rad",
    "from",
    "to",
    "by",
    "copy",
    "thru",
    "through",
    "until",
    "for",
    "do",
    "if",
    "then",
    "else",
    "define",
    "undefine",
    "print",
    "srand",
    "data",
    "end",
    "solid",
    "invis",
    "invisible",
    "dotted",
    "dashed",
    "ljust",
    "rjust",
    "above",
    "below",
    "size",
    "aligned",
    "unaligned",
    "clipped",
    "unclipped",
    "in",
    "out",
    "off",
    "on",
    "auto",
    "up",
    "down",
    "math",
    "sh",
    "pic",
    "graph",
    "svg",
    "bar",
    "color",
    "colour",
    "fill",
    "fillcolor",
    "thickness",
];

/// One field of a raw row of data, with its place in the source.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RawRow {
    /// The fields, each with the span it was read from.
    pub fields: Vec<(String, Span)>,
}

/// What a token is.
#[derive(Debug, Clone, PartialEq)]
pub enum TokKind {
    /// A name or keyword: `[A-Za-z_][A-Za-z0-9_]*`.
    Word(String),
    /// A number, with no sign.
    Number(f64),
    /// A string's content, with its escapes resolved.
    Str(String),
    /// `$1` to `$99`.
    Dollar(u8),
    /// One of `+ - * / ^ = == != < > <= >= && || ! ( ) , { }`.
    Op(&'static str),
    /// `;` or a newline.
    Sep,
    /// Rows of data, filled by the expander.
    Rows(Vec<RawRow>),
}

/// Where a token came from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TokLoc {
    /// A span of the source text.
    Source(Span),
    /// A field of a data row, substituted for a `$n` or a `copy` statement.
    Data {
        /// The data source, or `None` for the default one.
        name: Option<String>,
        /// The row, counting from zero.
        row: u32,
        /// The field, counting from zero.
        field: u32,
        /// The span of the `$n` (or `copy` statement) that the token replaced.
        at: Span,
    },
    /// A field of a raw data row of the source (an inline `data` block or the lines
    /// after a `copy until`), at the field's span. It follows the rules of data: a word
    /// is only ever a name, and a string where a number is needed is an error at the
    /// field.
    Raw(Span),
}

/// A token and its place.
#[derive(Debug, Clone, PartialEq)]
pub struct Token {
    /// What it is.
    pub kind: TokKind,
    /// Where it came from.
    pub loc: TokLoc,
}

/// What [`scan`] found at one place.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Lexeme {
    /// A run of spaces, tabs and carriage returns.
    Space,
    /// A line feed.
    Newline,
    /// A `\` at the end of a line, with the line feed.
    Continuation,
    /// `#` to the end of the line.
    Comment,
    Word,
    Number(f64),
    BadNumber,
    Str(String),
    UnclosedString,
    Dollar(u8),
    BadDollar,
    Op(&'static str),
    /// `;`.
    Semi,
    BadChar,
    /// A line whose first character is a `.` that starts no number, such as a troff
    /// request `.G1`, up to the line feed.
    Troff,
}

const OPS2: &[&str] = &["==", "!=", "<=", ">=", "&&", "||"];
const OPS1: &[&str] = &[
    "+", "-", "*", "/", "%", "^", "=", "<", ">", "!", "(", ")", ",", "{", "}",
];

/// The lexeme starting at byte `i` of `text` and where it ends, or `None` at the end.
/// `i` must be on a char boundary.
pub(crate) fn scan(text: &str, i: usize) -> Option<(Lexeme, usize)> {
    let rest = text.get(i..)?;
    let c = rest.chars().next()?;
    let bytes = rest.as_bytes();
    let found = match c {
        ' ' | '\t' | '\r' => {
            let n = rest
                .find(|c| !matches!(c, ' ' | '\t' | '\r'))
                .unwrap_or(rest.len());
            (Lexeme::Space, n)
        }
        '\n' => (Lexeme::Newline, 1),
        '\\' => {
            let after = rest[1..].strip_prefix('\r').unwrap_or(&rest[1..]);
            if after.starts_with('\n') {
                (Lexeme::Continuation, rest.len() - after.len() + 1)
            } else {
                (Lexeme::BadChar, 1)
            }
        }
        '#' => (Lexeme::Comment, rest.find('\n').unwrap_or(rest.len())),
        ';' => (Lexeme::Semi, 1),
        '"' => string(rest),
        '$' => dollar(rest),
        '.' if line_start(text, i) && !bytes.get(1).is_some_and(u8::is_ascii_digit) => {
            (Lexeme::Troff, rest.find('\n').unwrap_or(rest.len()))
        }
        '0'..='9' | '.' => number(rest),
        c if c.is_ascii_alphabetic() || c == '_' => {
            let n = bytes
                .iter()
                .position(|b| !(b.is_ascii_alphanumeric() || *b == b'_'))
                .unwrap_or(bytes.len());
            (Lexeme::Word, n)
        }
        c => match operator(rest) {
            Some(op) => (Lexeme::Op(op), op.len()),
            None => (Lexeme::BadChar, c.len_utf8()),
        },
    };
    Some((found.0, i + found.1))
}

/// Whether byte `i` of `text` starts a line of it.
fn line_start(text: &str, i: usize) -> bool {
    i == 0 || text.as_bytes().get(i - 1) == Some(&b'\n')
}

fn operator(rest: &str) -> Option<&'static str> {
    let two = rest.get(..2);
    if let Some(op) = OPS2.iter().find(|op| Some(**op) == two) {
        return Some(op);
    }
    OPS1.iter().find(|op| rest.starts_with(**op)).copied()
}

/// A number, or a `.` that starts none. `rest` starts with a digit or a `.`.
fn number(rest: &str) -> (Lexeme, usize) {
    let b = rest.as_bytes();
    let digits = |from: usize| b[from..].iter().take_while(|c| c.is_ascii_digit()).count();
    let mut end = digits(0);
    if b[0] == b'.' && end == 0 && digits(1) == 0 {
        return (Lexeme::BadChar, 1);
    }
    if b.get(end) == Some(&b'.') {
        end += 1 + digits(end + 1);
    }
    if matches!(b.get(end), Some(b'e' | b'E')) {
        end += 1;
        if matches!(b.get(end), Some(b'+' | b'-')) {
            end += 1;
        }
        let exp = digits(end);
        if exp == 0 {
            return (Lexeme::BadNumber, end);
        }
        end += exp;
    }
    match rest[..end].parse::<f64>() {
        Ok(v) if v.is_finite() => (Lexeme::Number(v), end),
        _ => (Lexeme::BadNumber, end),
    }
}

/// A string. `rest` starts with the quote.
fn string(rest: &str) -> (Lexeme, usize) {
    let mut out = String::new();
    let mut chars = rest.char_indices().skip(1).peekable();
    while let Some((at, c)) = chars.next() {
        match c {
            '"' => return (Lexeme::Str(out), at + 1),
            '\n' | '\r' => return (Lexeme::UnclosedString, at),
            '\\' => match chars.peek() {
                Some(&(_, e @ ('"' | '\\'))) => {
                    out.push(e);
                    chars.next();
                }
                _ => out.push('\\'),
            },
            c => out.push(c),
        }
    }
    (Lexeme::UnclosedString, rest.len())
}

/// `$n`. `rest` starts with the `$`.
fn dollar(rest: &str) -> (Lexeme, usize) {
    let n = rest.as_bytes()[1..]
        .iter()
        .take(2)
        .take_while(|c| c.is_ascii_digit())
        .count();
    if n == 0 {
        return (Lexeme::BadDollar, 1);
    }
    match rest[1..=n].parse::<u8>() {
        Ok(v) if v >= 1 => (Lexeme::Dollar(v), n + 1),
        _ => (Lexeme::BadDollar, n + 1),
    }
}

/// Reads tokens from a text, one at a time.
#[derive(Debug, Clone)]
pub struct Lexer<'a> {
    text: &'a str,
    base: u32,
    pos: usize,
    /// No token has been read on the current line.
    fresh: bool,
}

impl<'a> Lexer<'a> {
    /// A lexer over `text`, whose spans are offset by `base`.
    pub fn new(text: &'a str, base: u32) -> Lexer<'a> {
        Lexer {
            text,
            base,
            pos: 0,
            fresh: true,
        }
    }

    fn span(&self, start: usize, end: usize) -> Span {
        let at = |i: usize| {
            self.base
                .saturating_add(u32::try_from(i).unwrap_or(u32::MAX))
        };
        Span {
            start: at(start),
            end: at(end),
        }
    }

    fn error(&self, code: figure_base::Code, start: usize, end: usize, msg: &str) -> Diagnostic {
        Diagnostic::error(code, Origin(0), self.span(start, end), msg)
    }

    /// The next token, or `None` at the end. An error is reported and the lexer goes on
    /// after the text that caused it.
    pub fn next_token(&mut self) -> Option<Result<Token, Diagnostic>> {
        loop {
            let start = self.pos;
            let (mut lexeme, mut end) = scan(self.text, start)?;
            // A macro body's text starts after its `{`, never at the start of a line.
            if lexeme == Lexeme::Troff && start == 0 && self.base > 0 {
                (lexeme, end) = (Lexeme::BadChar, 1);
            }
            self.pos = end;
            let source = |s: &Self, kind| {
                Ok(Token {
                    kind,
                    loc: TokLoc::Source(s.span(start, end)),
                })
            };
            let item = match lexeme {
                Lexeme::Space | Lexeme::Continuation | Lexeme::Comment => continue,
                Lexeme::Newline => {
                    self.fresh = true;
                    return Some(source(self, TokKind::Sep));
                }
                Lexeme::Semi => source(self, TokKind::Sep),
                Lexeme::Word => source(self, TokKind::Word(String::from(&self.text[start..end]))),
                Lexeme::Number(v) => source(self, TokKind::Number(v)),
                Lexeme::Str(s) => source(self, TokKind::Str(s)),
                Lexeme::Dollar(n) => source(self, TokKind::Dollar(n)),
                Lexeme::Op(op) => source(self, TokKind::Op(op)),
                bad => {
                    let (code, message) = lexeme_error(&bad)
                        .unwrap_or((codes::BAD_CHAR, "this character is not part of grap"));
                    Err(self.error(code, start, end, message))
                }
            };
            self.fresh = false;
            return Some(item);
        }
    }

    /// The rest of the current line, without its line feed, which is left to be read as
    /// a `Sep`. A `\r` just before the line feed is dropped from the text. The span
    /// covers the text as it is in the source.
    pub fn rest_of_line(&mut self) -> (String, Span) {
        let start = self.pos;
        let rest = self.text.get(start..).unwrap_or("");
        let len = rest.find('\n').unwrap_or(rest.len());
        let line = &rest[..len];
        self.pos = start + len;
        self.fresh = false;
        let text = line.strip_suffix('\r').unwrap_or(line);
        (String::from(text), self.span(start, start + len))
    }

    /// Whether nothing but blanks and comments has been read on the current line, so
    /// that the next token would be its first.
    pub fn at_line_start(&self) -> bool {
        self.fresh
    }

    /// The text being read.
    pub(crate) fn text(&self) -> &'a str {
        self.text
    }

    /// What the spans are offset by.
    pub(crate) fn base(&self) -> u32 {
        self.base
    }

    /// The byte of the text the next token starts at, or after.
    pub(crate) fn offset(&self) -> usize {
        self.pos
    }

    /// Moves to byte `pos` of the text, which must be on a char boundary, in the middle
    /// of a line.
    pub(crate) fn seek(&mut self, pos: usize) {
        self.pos = pos.min(self.text.len());
        self.fresh = false;
    }
}

/// The code and message of a lexeme that is an error, or `None` for one that is not.
pub(crate) fn lexeme_error(lexeme: &Lexeme) -> Option<(figure_base::Code, &'static str)> {
    Some(match lexeme {
        Lexeme::BadNumber => (
            codes::BAD_NUMBER,
            "a number needs digits in its exponent and must be finite",
        ),
        Lexeme::UnclosedString => (
            codes::UNCLOSED_STRING,
            "a string must be closed by a quote on its line",
        ),
        Lexeme::BadDollar => (
            codes::BAD_DOLLAR,
            "a $ must be followed by a number from 1 to 99",
        ),
        Lexeme::BadChar => (codes::BAD_CHAR, "this character is not part of grap"),
        Lexeme::Troff => (
            codes::REMOVED,
            "troff lines such as .G1 are removed: the source is the grap program alone",
        ),
        _ => return None,
    })
}

/// `limit.input`, at `max_input_bytes..len`, for a source longer than `max_input_bytes`:
/// `len` is the length of `source` clamped to `u32::MAX`, and each end is rounded down
/// to a char boundary, as in eqn-svg.
pub(crate) fn input_too_large(source: &str, limits: &figure_base::Limits) -> Diagnostic {
    let down = |n: usize| {
        (0..=n.min(source.len()))
            .rev()
            .find(|&i| source.is_char_boundary(i))
            .unwrap_or(0)
    };
    let start = down(limits.max_input_bytes as usize);
    let end = down(source.len().min(u32::MAX as usize));
    Diagnostic::error(
        codes::LIMIT_INPUT,
        Origin(0),
        span_of(start, end),
        alloc::format!("the text is larger than {} bytes", limits.max_input_bytes),
    )
}

/// A span of `text`'s bytes `start..end`, offset by nothing, saturating at `u32::MAX`.
pub(crate) fn span_of(start: usize, end: usize) -> Span {
    let at = |i: usize| u32::try_from(i).unwrap_or(u32::MAX);
    Span {
        start: at(start),
        end: at(end),
    }
}

/// What ends a block of raw data lines.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum RawEnd {
    /// `copy until STR`: a line whose first field is STR.
    Until(String),
    /// `data STR`: a line of two fields, `end` and STR in quotes.
    End(String),
}

/// A token, as [`RawWatch`] needs to see it.
#[derive(Debug, Clone, Copy)]
pub(crate) enum Seen<'t> {
    Word(&'t str),
    Str(&'t str),
    Open,
    Close,
    /// A line feed of the source text itself.
    Newline,
    Other,
}

/// What [`RawWatch::feed`] found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Watched {
    Nothing,
    /// A `copy until STR` or `data STR` came, wholly or partly, from a macro body. The
    /// span is the `copy` or `data`.
    InMacro(Span),
    /// The statement that started at the span has ended its line, and raw lines follow,
    /// up to the end given.
    Rows(RawEnd, Span),
}

#[derive(Debug, Clone, Default)]
enum WatchState {
    #[default]
    Idle,
    Copy(Span, bool),
    CopyUntil(Span, bool),
    Data(Span, bool),
    /// Waiting for the line feed that ends the statement, outside braces.
    Armed(RawEnd, Span, u32),
}

/// Finds where raw data lines start, from the tokens of the text before them.
///
/// The two patterns are `copy until STR`, with the `until` straight after the `copy`,
/// and `data STR`. The raw lines start after the first line feed of the source text at
/// which the braces opened since the pattern are all closed, which is the line feed
/// that ends the statement, and a `}` that closes a brace opened before the pattern
/// disarms it. The expander feeds it the tokens it writes, and [`walk`] the source's
/// lexemes. They agree except where a macro call changes the tokens: the expander sees
/// the expansion, which a lexical reading cannot. So `check` reads the source with the
/// blocks the expander actually read.
#[derive(Debug, Clone, Default)]
pub(crate) struct RawWatch {
    state: WatchState,
}

impl RawWatch {
    /// Feeds the next token, at `at`. `in_macro` says that it came from a macro body.
    pub(crate) fn feed(&mut self, seen: Seen<'_>, at: Span, in_macro: bool) -> Watched {
        let state = core::mem::take(&mut self.state);
        let (next, found) = match (state, seen) {
            (WatchState::Armed(end, start, depth), seen) => match seen {
                Seen::Open => (
                    WatchState::Armed(end, start, depth.saturating_add(1)),
                    Watched::Nothing,
                ),
                // A brace opened before the pattern closes: the pattern was inside it,
                // and its statement has ended.
                Seen::Close if depth == 0 => (WatchState::Idle, Watched::Nothing),
                Seen::Close => (WatchState::Armed(end, start, depth - 1), Watched::Nothing),
                Seen::Newline if depth == 0 => (WatchState::Idle, Watched::Rows(end, start)),
                _ => (WatchState::Armed(end, start, depth), Watched::Nothing),
            },
            (WatchState::Copy(start, tainted), Seen::Word("until")) => (
                WatchState::CopyUntil(start, tainted || in_macro),
                Watched::Nothing,
            ),
            (WatchState::CopyUntil(start, tainted), Seen::Str(s)) => {
                Self::arm(RawEnd::Until(String::from(s)), start, tainted || in_macro)
            }
            (WatchState::Data(start, tainted), Seen::Str(s)) => {
                Self::arm(RawEnd::End(String::from(s)), start, tainted || in_macro)
            }
            (_, Seen::Word("copy")) => (WatchState::Copy(at, in_macro), Watched::Nothing),
            (_, Seen::Word("data")) => (WatchState::Data(at, in_macro), Watched::Nothing),
            _ => (WatchState::Idle, Watched::Nothing),
        };
        self.state = next;
        found
    }

    fn arm(end: RawEnd, start: Span, tainted: bool) -> (WatchState, Watched) {
        if tainted {
            (WatchState::Idle, Watched::InMacro(start))
        } else {
            (WatchState::Armed(end, start, 0), Watched::Nothing)
        }
    }
}

/// A block of raw data lines, as [`read_raw`] reads it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct RawBlock {
    /// The rows, with spans of `text` as [`read_raw`] was given it.
    pub(crate) rows: Vec<RawRow>,
    /// The start and end of the line that ended the block, without its line feed, or
    /// `None` if the text ended first.
    pub(crate) end: Option<(usize, usize)>,
}

/// Reads raw data lines from byte `from` of `text`, which starts a line, up to the line
/// that `end` describes. The fields are split as `TextRows::from_whitespace` splits
/// them, and blank lines give no row.
pub(crate) fn read_raw(text: &str, from: usize, end: &RawEnd) -> RawBlock {
    let mut rows = Vec::new();
    let mut start = from.min(text.len());
    while start < text.len() {
        let rest = &text[start..];
        let len = rest.find('\n').unwrap_or(rest.len());
        let line = &rest[..len];
        let line = line.strip_suffix('\r').unwrap_or(line);
        let fields = crate::data::split_fields(line);
        let ends = match end {
            RawEnd::Until(s) => fields.first().is_some_and(|f| f.text == s),
            RawEnd::End(s) => {
                fields.len() == 2
                    && fields[0].text == "end"
                    && !fields[0].quoted
                    && fields[1].quoted
                    && fields[1].text == s
            }
        };
        if ends {
            return RawBlock {
                rows,
                end: Some((start, start + len)),
            };
        }
        if !fields.is_empty() {
            let fields = fields
                .into_iter()
                .map(|f| {
                    let span = span_of(start + f.start, start + f.end);
                    (String::from(f.text), span)
                })
                .collect();
            rows.push(RawRow { fields });
        }
        start += len + 1;
    }
    RawBlock { rows, end: None }
}

/// A block of raw data lines that the expander read.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct KnownBlock {
    /// The byte its first line starts at.
    pub(crate) start: usize,
    /// The spans of its fields.
    pub(crate) fields: Vec<Span>,
    /// The start and end of the line that ended it, without its line feed.
    pub(crate) end_line: (usize, usize),
}

/// The raw data blocks the expander read, up to byte `upto` of the source, where it
/// stopped.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct KnownRaw {
    pub(crate) blocks: Vec<KnownBlock>,
    pub(crate) upto: usize,
}

/// One piece of a text, as [`walk`] reads it.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Piece {
    /// A lexeme, from byte to byte.
    Lexeme(Lexeme, usize, usize),
    /// A lexeme of the line that ends a block of raw lines, which the expander skips.
    EndLine(Lexeme, usize, usize),
    /// A field of a raw data line, from byte to byte.
    Field(usize, usize),
}

/// Reads `text` lexeme by lexeme, as the source text's own lexer would, except that the
/// fields of raw data lines are given as fields. It never fails, and it stops at the
/// first byte a `u32` span cannot address.
///
/// Before byte `known.upto`, the raw blocks are those the expander read, in `known`.
/// From there on, or with no `known`, they are found lexically by [`RawWatch`], which
/// cannot see what a macro call expands to: `copy z until "E"` with an empty macro `z`
/// reads raw lines in the expander and not here.
pub(crate) fn walk(text: &str, known: Option<&KnownRaw>, mut each: impl FnMut(Piece)) {
    let limit = u32::MAX as usize;
    let (blocks, upto) = known.map_or((&[][..], 0), |k| (&k.blocks[..], k.upto));
    let mut blocks = blocks.iter().peekable();
    let mut watch = RawWatch::default();
    // The end of the terminator line being read, whose tokens are not watched.
    let mut end_line: Option<usize> = None;
    let mut i = 0;
    while i < text.len() && i <= limit {
        let Some((lexeme, end)) = scan(text, i) else {
            break;
        };
        let end = end.min(limit);
        if end <= i || !text.is_char_boundary(end) {
            break;
        }
        if end_line.is_some_and(|e| i >= e) {
            end_line = None;
        }
        if end_line.is_some() {
            each(Piece::EndLine(lexeme, i, end));
            i = end;
            continue;
        }
        let seen = match &lexeme {
            Lexeme::Space | Lexeme::Continuation | Lexeme::Comment => None,
            Lexeme::Newline => Some(Seen::Newline),
            Lexeme::Word => Some(Seen::Word(&text[i..end])),
            Lexeme::Str(s) => Some(Seen::Str(s)),
            Lexeme::Op("{") => Some(Seen::Open),
            Lexeme::Op("}") => Some(Seen::Close),
            _ => Some(Seen::Other),
        };
        let watched = seen.map(|seen| watch.feed(seen, span_of(i, end), false));
        each(Piece::Lexeme(lexeme, i, end));
        i = end;
        while blocks.peek().is_some_and(|b| b.start < i) {
            blocks.next();
        }
        let (fields, line) = if i < upto {
            match blocks.next_if(|b| b.start == i) {
                Some(b) => (b.fields.clone(), Some(b.end_line)),
                None => continue,
            }
        } else if let Some(Watched::Rows(raw_end, _)) = watched {
            let block = read_raw(text, i, &raw_end);
            let fields = block
                .rows
                .iter()
                .flat_map(|r| &r.fields)
                .map(|f| f.1)
                .collect();
            (fields, block.end)
        } else {
            continue;
        };
        for span in fields {
            let (s, e) = (span.start as usize, span.end as usize);
            if e > limit {
                return;
            }
            each(Piece::Field(s, e));
        }
        let Some((start, line_end)) = line else {
            return;
        };
        watch = RawWatch::default();
        i = start;
        end_line = Some(line_end);
    }
}

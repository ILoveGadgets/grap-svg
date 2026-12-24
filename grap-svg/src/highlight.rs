//! Syntax classes for an editor: `highlight` reads a source a lexeme at a time through
//! the lexer's own scanner, and never fails.

use crate::lex::{KEYWORDS, Lexeme, Piece, span_of, walk};
use alloc::vec::Vec;
use figure_base::Span;

/// The functions that are classed as such when a `(` follows.
const FUNCTIONS: &[&str] = &[
    "log", "exp", "int", "sin", "cos", "sqrt", "rand", "floor", "ceil", "ln", "eexp", "atan2",
    "min", "max", "strlen", "sprintf", "srand",
];

/// The class of one highlighted span of a source.
///
/// The classes are lexical, as [`highlight`] explains, and the enum is
/// `#[non_exhaustive]`: a `match` needs a wildcard arm, so that a class added later does
/// not break it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum TokenClass {
    /// A reserved word such as `frame`, `draw` or `next`.
    Keyword,
    /// A function name: one of `log exp int sin cos sqrt rand floor ceil ln eexp atan2
    /// min max strlen sprintf srand`, followed by `(`.
    Function,
    /// Any other word.
    Identifier,
    /// A number.
    Number,
    /// A quoted string, with its quotes.
    String,
    /// A data field or macro argument, `$1` to `$99`.
    Parameter,
    /// An operator, a bracket, a comma or a `;`.
    Operator,
    /// `#` to the end of the line.
    Comment,
    /// What the lexer would refuse: a character grap has no use for, a malformed
    /// number or `$`, a string not closed on its line (from its quote to the end of the
    /// line), and a troff line such as `.G1`, which grap-svg removed (the whole line).
    Error,
    /// A field of a raw data line: a row of an inline `data` block, or of the lines a
    /// `copy until` with no file reads.
    Data,
}

/// The syntax classes of `source`, for an editor.
///
/// Classing is lexical: each span is classed by its own characters, with no expansion,
/// so a word that a `define` has made into something else is still classed as it is in
/// the language. Raw data lines are found lexically too, by the expander's own rule:
/// after a `data "name"` or a `copy until "s"` written out in the source, the lines
/// after the statement's own line are `Data`, field by field, up to the line that ends
/// them, which is classed as source. A word that is a function name and is followed by
/// `(`, blanks allowed between, is a `Function`; any other reserved word is a
/// `Keyword`.
///
/// The spans ascend, never overlap, lie on char boundaries, and together cover every
/// byte of the source except white space (space, tab, carriage return and line feed)
/// and a `\` that ends a line, with its line feed. It never fails, applies no limit
/// and does no expansion, and its work and output are linear in `source.len()`. A
/// source longer than `u32::MAX` bytes is read as far as spans can address.
///
/// # Example
///
/// ```
/// use grap_svg::{TokenClass, highlight};
///
/// let spans = highlight("next at 1, sin(2)");
/// let classes: Vec<TokenClass> = spans.iter().map(|s| s.1).collect();
/// assert_eq!(classes[0], TokenClass::Keyword);
/// assert_eq!(classes[4], TokenClass::Function);
/// assert_eq!((spans[0].0.start, spans[0].0.end), (0, 4));
/// ```
pub fn highlight(source: &str) -> Vec<(Span, TokenClass)> {
    let mut out = Vec::new();
    walk(source, None, |piece| {
        let (class, start, end) = match piece {
            Piece::Field(start, end) => (Some(TokenClass::Data), start, end),
            Piece::Lexeme(lexeme, start, end) | Piece::EndLine(lexeme, start, end) => {
                let class = match lexeme {
                    Lexeme::Space | Lexeme::Newline | Lexeme::Continuation => None,
                    Lexeme::Comment => Some(TokenClass::Comment),
                    Lexeme::Word => Some(word_class(source, start, end)),
                    Lexeme::Number(_) => Some(TokenClass::Number),
                    Lexeme::Str(_) => Some(TokenClass::String),
                    Lexeme::Dollar(_) => Some(TokenClass::Parameter),
                    Lexeme::Op(_) | Lexeme::Semi => Some(TokenClass::Operator),
                    Lexeme::BadNumber
                    | Lexeme::UnclosedString
                    | Lexeme::BadDollar
                    | Lexeme::BadChar
                    | Lexeme::Troff => Some(TokenClass::Error),
                };
                (class, start, end)
            }
        };
        if let Some(class) = class {
            out.push((span_of(start, end), class));
        }
    });
    out
}

fn word_class(source: &str, start: usize, end: usize) -> TokenClass {
    let word = &source[start..end];
    let called = source[end..]
        .trim_start_matches([' ', '\t'])
        .starts_with('(');
    if called && FUNCTIONS.contains(&word) {
        TokenClass::Function
    } else if KEYWORDS.contains(&word) {
        TokenClass::Keyword
    } else {
        TokenClass::Identifier
    }
}

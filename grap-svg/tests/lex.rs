//! The lexer: tokens, spans and lexical errors.

use grap_svg::lex::{Lexer, TokKind, TokLoc};
use grap_svg::{Diagnostic, Location, Span};

/// Every item the lexer gives for `text`.
fn lex(text: &str) -> Vec<Result<(TokKind, Span), Diagnostic>> {
    let mut lexer = Lexer::new(text, 0);
    let mut out = Vec::new();
    while let Some(item) = lexer.next_token() {
        out.push(item.map(|t| match t.loc {
            TokLoc::Source(s) => (t.kind, s),
            TokLoc::Data { .. } | TokLoc::Raw(_) => panic!("source text gave a data token"),
        }));
    }
    out
}

fn kinds(text: &str) -> Vec<TokKind> {
    lex(text).into_iter().map(|r| r.unwrap().0).collect()
}

/// The code and span of the one diagnostic `text` gives.
fn error(text: &str) -> (&'static str, u32, u32) {
    let errors: Vec<_> = lex(text).into_iter().filter_map(Result::err).collect();
    assert_eq!(errors.len(), 1, "{text:?}: {errors:?}");
    let Location::Source { span, .. } = errors[0].location else {
        panic!("not a source location");
    };
    (errors[0].code.0, span.start, span.end)
}

fn word(s: &str) -> TokKind {
    TokKind::Word(s.into())
}

#[test]
fn lexes_statement() {
    let text = "frame ht 2 wid 3; next at 1.5, -2e3 # c\n";
    assert_eq!(
        kinds(text),
        [
            word("frame"),
            word("ht"),
            TokKind::Number(2.0),
            word("wid"),
            TokKind::Number(3.0),
            TokKind::Sep,
            word("next"),
            word("at"),
            TokKind::Number(1.5),
            TokKind::Op(","),
            TokKind::Op("-"),
            TokKind::Number(2000.0),
            TokKind::Sep,
        ]
    );
    let spans: Vec<_> = lex(text).into_iter().map(|r| r.unwrap().1).collect();
    assert_eq!(spans[8], Span { start: 26, end: 29 });
}

#[test]
fn base_offsets_spans() {
    let mut lexer = Lexer::new("ab", 10);
    let t = lexer.next_token().unwrap().unwrap();
    assert_eq!(t.loc, TokLoc::Source(Span { start: 10, end: 12 }));
}

#[test]
fn strings() {
    assert_eq!(
        kinds(r#""a \"b\" \\ \q""#),
        [TokKind::Str("a \"b\" \\ \\q".into())]
    );
    assert_eq!(kinds("\"é\""), [TokKind::Str("é".into())]);
}

#[test]
fn dollars() {
    let items = lex("$1 $12 $0");
    assert_eq!(items[0].as_ref().unwrap().0, TokKind::Dollar(1));
    assert_eq!(items[1].as_ref().unwrap().0, TokKind::Dollar(12));
    assert_eq!(error("$1 $12 $0"), ("grap.bad-dollar", 7, 9));
    assert_eq!(error("$x"), ("grap.bad-dollar", 0, 1));
}

#[test]
fn errors() {
    assert_eq!(error("1e+"), ("grap.bad-number", 0, 3));
    assert_eq!(error("\"ab"), ("grap.unclosed-string", 0, 3));
    assert_eq!(error("x ~ y"), ("grap.bad-char", 2, 3));
    assert_eq!(error("1e400").0, "grap.bad-number");
    assert_eq!(error("\"ab\ncd").0, "grap.unclosed-string");
    assert_eq!(error("a é").1, 2);
}

#[test]
fn numbers() {
    assert_eq!(
        kinds(".5 1. 1E2 0.1"),
        [
            TokKind::Number(0.5),
            TokKind::Number(1.0),
            TokKind::Number(100.0),
            TokKind::Number(0.1)
        ]
    );
}

#[test]
fn operators() {
    let ops = "+ - * / ^ = == != < > <= >= && || ! ( ) , { }";
    let got: Vec<_> = kinds(ops)
        .into_iter()
        .map(|k| match k {
            TokKind::Op(o) => o,
            other => panic!("{other:?}"),
        })
        .collect();
    assert_eq!(got.join(" "), ops);
}

#[test]
fn continuation() {
    assert_eq!(kinds("a \\\nb"), [word("a"), word("b")]);
    assert_eq!(kinds("a \\\r\nb"), [word("a"), word("b")]);
    assert_eq!(error("a \\ b"), ("grap.bad-char", 2, 3));
}

#[test]
fn line_helpers() {
    let mut lexer = Lexer::new("  copy x y\r\nz", 5);
    assert!(lexer.at_line_start());
    lexer.next_token().unwrap().unwrap();
    assert!(!lexer.at_line_start());
    let (rest, span) = lexer.rest_of_line();
    assert_eq!(rest, " x y");
    assert_eq!(span, Span { start: 11, end: 16 });
    assert_eq!(lexer.next_token().unwrap().unwrap().kind, TokKind::Sep);
    assert!(lexer.at_line_start());
}

#[test]
fn troff_lines_are_removed() {
    assert_eq!(error(".G1"), ("grap.removed", 0, 3));
    assert_eq!(error("frame\n.G2 x\r\nframe"), ("grap.removed", 6, 12));
    // A number may start a line with a `.`, and a `.` elsewhere is a bad character.
    assert_eq!(kinds(".5 1"), [TokKind::Number(0.5), TokKind::Number(1.0)]);
    assert_eq!(error("x .y"), ("grap.bad-char", 2, 3));
    // A macro body's text starts after its `{`, not at the start of a line.
    let mut lexer = Lexer::new(".x", 10);
    let d = lexer.next_token().unwrap().unwrap_err();
    assert_eq!(d.code.0, "grap.bad-char");
}

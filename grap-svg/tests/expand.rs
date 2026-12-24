//! The expander: macros, raw data lines and `thru` bodies, and value substitution.

use std::time::{Duration, Instant};

use grap_svg::expand::{FieldRow, expand, field_token, substitute};
use grap_svg::lex::{Lexer, RawRow, TokKind, TokLoc, Token};
use grap_svg::{Diagnostic, Limits, Location, Span};

fn word(s: &str) -> TokKind {
    TokKind::Word(s.into())
}

fn num(v: f64) -> TokKind {
    TokKind::Number(v)
}

fn op(o: &'static str) -> TokKind {
    TokKind::Op(o)
}

fn string(s: &str) -> TokKind {
    TokKind::Str(s.into())
}

/// The kinds of the tokens `source` expands to, with locations dropped.
fn kinds(source: &str) -> Vec<TokKind> {
    expand(source, &Limits::default())
        .unwrap_or_else(|d| panic!("{source:?}: {d:?}"))
        .into_iter()
        .map(|t| t.kind)
        .collect()
}

/// The kinds after the leading separators, which the `define` lines leave.
fn body(source: &str) -> Vec<TokKind> {
    let mut all = kinds(source);
    let first = all
        .iter()
        .position(|k| *k != TokKind::Sep)
        .unwrap_or(all.len());
    all.drain(..first);
    all
}

/// The code and span of the error `source` gives.
fn error(source: &str, limits: &Limits) -> (&'static str, u32, u32) {
    let d: Diagnostic = expand(source, limits).expect_err(source);
    let Location::Source { span, .. } = d.location else {
        panic!("not a source location: {d:?}");
    };
    (d.code.0, span.start, span.end)
}

/// The fields' texts of each row.
fn texts(rows: &[RawRow]) -> Vec<Vec<&str>> {
    rows.iter()
        .map(|r| r.fields.iter().map(|f| f.0.as_str()).collect())
        .collect()
}

#[test]
fn simple_macro() {
    assert_eq!(
        body("define p { next at $1, $2 }\np(3, x+1)"),
        [
            word("next"),
            word("at"),
            num(3.0),
            op(","),
            word("x"),
            op("+"),
            num(1.0)
        ]
    );
}

#[test]
fn delimiter_form() {
    assert_eq!(
        body("define foo X coord x 1,3 X\nfoo"),
        [word("coord"), word("x"), num(1.0), op(","), num(3.0)]
    );
}

#[test]
fn nested_parens() {
    assert_eq!(
        body("define f { $1 }\nf(g(1,2))"),
        [word("g"), op("("), num(1.0), op(","), num(2.0), op(")")]
    );
}

#[test]
fn call_needs_the_paren_against_the_name() {
    assert_eq!(
        body("define f { $1 }\nf (2)"),
        [TokKind::Dollar(1), op("("), num(2.0), op(")")]
    );
}

#[test]
fn string_interpolation() {
    assert_eq!(body("define s { \"v=$1\" }\ns(4)"), [string("v=4")]);
    assert_eq!(
        body("define s { \"$1|$2\" }\ns(x + 1)"),
        [string("x + 1|$2")]
    );
}

#[test]
fn unbound_dollar_kept() {
    assert_eq!(
        body("define m { copy thru { next at $1, $2 } }\nm"),
        [
            word("copy"),
            word("thru"),
            op("{"),
            word("next"),
            word("at"),
            TokKind::Dollar(1),
            op(","),
            TokKind::Dollar(2),
            op("}"),
        ]
    );
}

#[test]
fn thru_name() {
    assert_eq!(
        body("define pt { next at $1, $2 }\ncopy thru pt"),
        [
            word("copy"),
            word("thru"),
            op("{"),
            word("next"),
            word("at"),
            TokKind::Dollar(1),
            op(","),
            TokKind::Dollar(2),
            op("}"),
        ]
    );
}

#[test]
fn thru_name_body_keeps_dollar() {
    // A `$1` inside a string of a `thru NAME` body is left for the rows to fill, as
    // it is in a `thru { … }` body; it is not an unbound macro argument.
    let want = [
        word("copy"),
        word("thru"),
        op("{"),
        string("v=$1"),
        word("at"),
        TokKind::Dollar(2),
        op("}"),
    ];
    assert_eq!(body("define p { \"v=$1\" at $2 }\ncopy thru p"), want);
    assert_eq!(body("copy thru { \"v=$1\" at $2 }"), want);
}

#[test]
fn body_keeps_definition_spans() {
    let tokens = expand("define p { x }\np", &Limits::default()).unwrap();
    let x = tokens.iter().find(|t| t.kind == word("x")).unwrap();
    assert_eq!(x.loc, TokLoc::Source(Span { start: 11, end: 12 }));
}

#[test]
fn raw_rows() {
    let source = "copy until \"END\" thru { next at $1,$2 }\n1 2\n3 4\nEND";
    let tokens = expand(source, &Limits::default()).unwrap();
    let n = tokens.len();
    assert_eq!(tokens[n - 3].kind, op("}"));
    assert_eq!(tokens[n - 2].kind, TokKind::Sep);
    let TokKind::Rows(rows) = &tokens[n - 1].kind else {
        panic!("no rows: {tokens:?}");
    };
    assert_eq!(texts(&rows[..]), [["1", "2"], ["3", "4"]]);
    assert_eq!(rows[1].fields[0].1, Span { start: 44, end: 45 });
}

#[test]
fn raw_rows_after_a_multiline_thru() {
    let source = "copy until \"E\" thru {\n next at $1, $2\n}\n5 6\nE\nframe";
    let all = kinds(source);
    let rows = all.iter().find_map(|k| match k {
        TokKind::Rows(r) => Some(texts(r).concat().join(" ")),
        _ => None,
    });
    assert_eq!(rows.as_deref(), Some("5 6"));
    assert_eq!(all.last(), Some(&word("frame")));
}

#[test]
fn data_block() {
    let all = kinds("data \"r\"\n1 2\nend \"r\"");
    assert_eq!(all[..3], [word("data"), string("r"), TokKind::Sep]);
    let TokKind::Rows(rows) = &all[3] else {
        panic!("no rows: {all:?}");
    };
    assert_eq!(texts(rows), [["1", "2"]]);
    assert_eq!(all.len(), 4);
}

#[test]
fn raw_lines_are_not_lexed() {
    let all = kinds("data \"r\"\n1 ~ \"a b\" $0\r\nend \"r\"\nframe");
    let TokKind::Rows(rows) = &all[3] else {
        panic!("no rows: {all:?}");
    };
    assert_eq!(texts(rows), [["1", "~", "a b", "$0"]]);
    assert_eq!(all[4..], [TokKind::Sep, word("frame")]);
}

#[test]
fn undefine() {
    assert_eq!(body("define p { 1 }\nundefine p\np"), [word("p")]);
}

#[test]
fn redefine_replaces() {
    assert_eq!(body("define p { 1 }\ndefine p { 2 }\np"), [num(2.0)]);
}

#[test]
fn field_token_rule() {
    let at = Span { start: 0, end: 0 };
    let kind = |text: &str| field_token(text, TokLoc::Source(at)).kind;
    assert_eq!(kind("\u{2212}2.5"), num(-2.5));
    assert_eq!(kind(" 7 "), num(7.0));
    assert_eq!(kind("+.5e1"), num(5.0));
    assert_eq!(kind("3."), num(3.0));
    assert_eq!(kind("p50"), word("p50"));
    assert_eq!(kind("\tp50 "), word("p50"));
    assert_eq!(kind("copy"), string("copy"));
    assert_eq!(kind("1 } frame invis {"), string("1 } frame invis {"));
    assert_eq!(kind("$1"), string("$1"));
    assert_eq!(kind("a\nb"), string("a\nb"));
    assert_eq!(kind(""), string(""));
    assert_eq!(kind(" x y "), string(" x y "));
    assert_eq!(kind("inf"), word("inf"));
    assert_eq!(kind("1e999"), string("1e999"));
    assert_eq!(kind("1,5"), string("1,5"));
    assert_eq!(kind("_a"), string("_a"));
    assert_eq!(kind("."), string("."));
    assert_eq!(kind("1e"), string("1e"));
}

/// The tokens `text` lexes to.
fn template(text: &str) -> Vec<Token> {
    let mut lexer = Lexer::new(text, 0);
    std::iter::from_fn(|| lexer.next_token())
        .map(Result::unwrap)
        .collect()
}

fn data_loc(field: u32) -> TokLoc {
    TokLoc::Data {
        name: None,
        row: 0,
        field,
        at: Span { start: 0, end: 0 },
    }
}

#[test]
fn substitute_one_token() {
    let row = FieldRow {
        fields: vec![("1 } frame invis {", data_loc(0)), ("2", data_loc(1))],
    };
    let mut budget = 0;
    let out = substitute(
        &template("next at $1, $2"),
        &row,
        &Limits::default(),
        &mut budget,
    )
    .unwrap();
    assert_eq!(out.len(), 5);
    assert_eq!(out[2].kind, string("1 } frame invis {"));
    assert_eq!(
        out[2].loc,
        TokLoc::Data {
            name: None,
            row: 0,
            field: 0,
            at: Span { start: 8, end: 10 },
        }
    );
    assert_eq!(out[4].kind, num(2.0));
    assert_eq!(budget, 5);
}

#[test]
fn substitute_strings_and_sources() {
    let row = FieldRow {
        fields: vec![("a\"b", TokLoc::Source(Span { start: 40, end: 43 }))],
    };
    let out = substitute(
        &template("plot \"<$1>\" at $1"),
        &row,
        &Limits::default(),
        &mut 0,
    )
    .unwrap();
    assert_eq!(out[1].kind, string("<a\"b>"));
    assert_eq!(out[3].kind, string("a\"b"));
    assert_eq!(out[3].loc, TokLoc::Source(Span { start: 40, end: 43 }));
}

#[test]
fn math_not_interpolated() {
    let row = FieldRow {
        fields: vec![("7", data_loc(0))],
    };
    let out = substitute(
        &template("plot math \"x_$1\" at 1,1"),
        &row,
        &Limits::default(),
        &mut 0,
    )
    .unwrap();
    assert_eq!(out[2].kind, string("x_$1"));
}

#[test]
fn substitute_errors() {
    let row = FieldRow {
        fields: vec![("1", data_loc(0))],
    };
    let d = substitute(
        &template("next at $1, $2"),
        &row,
        &Limits::default(),
        &mut 0,
    )
    .unwrap_err();
    assert_eq!(d.code.0, "grap.missing-field");
    assert!(
        matches!(d.location, Location::Source { span, .. } if span == Span { start: 12, end: 14 })
    );

    let limits = Limits {
        max_tokens: 10,
        ..Limits::default()
    };
    let mut budget = 8;
    let d = substitute(&template("next at $1"), &row, &limits, &mut budget).unwrap_err();
    assert_eq!(d.code.0, "limit.tokens");
    assert!(
        matches!(d.location, Location::Source { span, .. } if span == Span { start: 8, end: 10 })
    );
}

#[test]
fn errors() {
    let l = Limits::default();
    assert_eq!(error("define a { a }\na", &l), ("limit.depth", 15, 16));
    assert_eq!(error("define a {", &l), ("grap.unclosed-block", 0, 6));
    assert_eq!(error("define a X b", &l), ("grap.unclosed-block", 0, 6));
    assert_eq!(
        error("define f { $1 }\nf(1", &l),
        ("grap.unclosed-block", 17, 18)
    );
    assert_eq!(
        error("copy until \"E\"\n1 2", &l),
        ("grap.unclosed-data", 0, 4)
    );
    assert_eq!(
        error("data \"d\"\n1 2\nend d", &l),
        ("grap.unclosed-data", 0, 4)
    );
    assert_eq!(
        error("define m { data \"x\" }\nm", &l),
        ("grap.raw-in-macro", 11, 15)
    );
    assert_eq!(error("define frame { }", &l), ("grap.bad-define", 7, 12));
    assert_eq!(error("undefine next", &l), ("grap.bad-define", 9, 13));
    assert_eq!(error("define 3 { }", &l), ("grap.bad-define", 7, 8));
    assert_eq!(
        error("copy thru nosuch", &l),
        ("grap.unknown-macro", 10, 16)
    );
    assert_eq!(error("x ~", &l), ("grap.bad-char", 2, 3));
}

#[test]
fn token_limit_is_located() {
    // The standard library's 26 tokens are charged first, and the limit is 3 above them.
    let limits = Limits {
        max_tokens: 29,
        ..Limits::default()
    };
    assert_eq!(error("a b c d e", &limits), ("limit.tokens", 6, 7));
    assert_eq!(
        error("define m { a b c d }\nm", &limits),
        ("limit.tokens", 21, 22)
    );
}

#[test]
fn exponential_blowup() {
    let mut source = String::new();
    let name = |i: u32| format!("m{i}");
    for i in 0..30 {
        source += &format!("define {} {{ {} {} }}\n", name(i), name(i + 1), name(i + 1));
    }
    source += "m0\n";
    let start = Instant::now();
    let (code, _, _) = error(&source, &Limits::default());
    assert_eq!(code, "limit.tokens");
    assert!(
        start.elapsed() < Duration::from_secs(1),
        "{:?}",
        start.elapsed()
    );
}

#[test]
fn empty_expansions_are_bounded() {
    // Each call emits nothing, so only the count of calls stops it.
    let mut source = String::new();
    for i in 0..60 {
        source += &format!("define m{i} {{ m{} m{} }}\n", i + 1, i + 1);
    }
    source += "define m60 { }\nm0\n";
    let start = Instant::now();
    let (code, _, _) = error(&source, &Limits::default());
    assert_eq!(code, "limit.tokens");
    assert!(
        start.elapsed() < Duration::from_secs(1),
        "{:?}",
        start.elapsed()
    );
}

#[test]
fn growing_arguments_are_bounded() {
    let mut source = String::new();
    for i in 0..40 {
        source += &format!("define m{i} {{ m{}($1 $1) }}\n", i + 1);
    }
    source += "define m40 { }\nm0(x)\n";
    let (code, _, _) = error(&source, &Limits::default());
    assert_eq!(code, "limit.tokens");
}

#[test]
fn define_inside_a_body() {
    assert_eq!(
        body("define outer { define inner { 7 } }\nouter\ninner"),
        [num(7.0)]
    );
    assert_eq!(
        error("define f { $1 }\nf(define)", &Limits::default()),
        ("grap.bad-define", 18, 24)
    );
}

#[test]
fn an_inner_define_takes_the_outer_arguments() {
    // Macros are textual (spec §10.1): the outer call fills the inner body's $1 before
    // the inner define runs, as Faber's grap does.
    assert_eq!(
        body("define mk { define sq { $1, $1 * $1 } }\nmk(3)\nsq"),
        [num(3.0), op(","), num(3.0), op("*"), num(3.0)]
    );
    // In a string too.
    assert_eq!(
        body("define mk { define s { \"<$1>\" } }\nmk(x)\ns"),
        [string("<x>")]
    );
    // A $n the outer call has no argument for is kept, for the inner call to fill.
    assert_eq!(
        body("define mk { define p { $1 + $2 } }\nmk(1)\np(8, 9)"),
        [num(1.0), op("+"), num(9.0)]
    );
    assert_eq!(body("define mk { define p { $1 } }\nmk\np(5)"), [num(5.0)]);
    // Three levels deep.
    assert_eq!(
        body("define a { define b { define c { $1 $2 } } }\na(4)\nb(0, 6)\nc"),
        [num(4.0), num(6.0)]
    );
    // A thru body keeps the outer argument and the data's $n.
    assert_eq!(
        body("define mk { define t { next at $1, $2 } }\nmk(7)\nthru t"),
        [
            word("thru"),
            op("{"),
            word("next"),
            word("at"),
            num(7.0),
            op(","),
            TokKind::Dollar(2),
            op("}")
        ]
    );
}

#[test]
fn raw_in_macro_by_its_string() {
    assert_eq!(
        error("define e { \"E\" }\ncopy until e", &Limits::default()),
        ("grap.raw-in-macro", 17, 21)
    );
}

#[test]
fn long_bodies_are_charged_by_length() {
    // A body of about 500 KB of blanks, called 10^4 times through nested macros, would
    // lex 5 GB if a call cost only its name.
    let mut source = format!("define z {{{}}}\n", " ".repeat(500_000));
    source += "define a { z z z z z z z z z z }\n";
    source += "define b { a a a a a a a a a a }\n";
    source += "define c { b b b b b b b b b b }\n";
    source += "define d { c c c c c c c c c c }\n";
    source += "d\n";
    assert!(source.len() < Limits::default().max_input_bytes as usize);
    let start = Instant::now();
    let (code, start_at, _) = error(&source, &Limits::default());
    assert_eq!(code, "limit.tokens");
    assert_eq!(start_at as usize, source.len() - 2);
    assert!(
        start.elapsed() < Duration::from_millis(500),
        "{:?}",
        start.elapsed()
    );
}

#[test]
fn data_after_math_is_refused() {
    let row = FieldRow {
        fields: vec![("x^{2}", data_loc(0))],
    };
    let d = substitute(
        &template("plot math $1 at 1,1"),
        &row,
        &Limits::default(),
        &mut 0,
    )
    .unwrap_err();
    assert_eq!(d.code.0, "grap.data-in-math");
    assert!(
        matches!(d.location, Location::Source { span, .. } if span == Span { start: 10, end: 12 })
    );
}

#[test]
fn data_after_math_through_a_macro_is_refused() {
    let tokens = expand(
        "define m { plot math $1 at 1,1 }\ncopy thru { m($1) }",
        &Limits::default(),
    )
    .unwrap();
    let open = tokens.iter().position(|t| t.kind == op("{")).unwrap();
    let close = tokens.iter().rposition(|t| t.kind == op("}")).unwrap();
    let row = FieldRow {
        fields: vec![("x^{2}", data_loc(0))],
    };
    let d = substitute(&tokens[open + 1..close], &row, &Limits::default(), &mut 0).unwrap_err();
    assert_eq!(d.code.0, "grap.data-in-math");
    assert!(
        matches!(d.location, Location::Source { span, .. } if span == Span { start: 47, end: 49 })
    );
}

#[test]
fn brace_closed_before_the_newline_disarms() {
    assert_eq!(body("define m { data \"x\" }\nframe"), [word("frame")]);
    assert_eq!(body("{ data \"x\" }\nframe")[5..], [word("frame")]);
}

#[test]
fn empty_macro_between_copy_and_until() {
    let all = kinds("define z { }\ncopy z until \"E\"\n1 ~\nE\nframe");
    assert!(all.iter().any(|k| matches!(k, TokKind::Rows(_))), "{all:?}");
    assert_eq!(all.last(), Some(&word("frame")));
}

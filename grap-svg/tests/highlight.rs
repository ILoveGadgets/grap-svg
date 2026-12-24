//! `highlight`: syntax classes for an editor.

mod common;

use TokenClass::{Comment, Error, Function, Keyword, Number, Operator, Parameter, String};
use grap_svg::{TokenClass, highlight};

fn classes(source: &str) -> Vec<(u32, u32, TokenClass)> {
    highlight(source)
        .into_iter()
        .map(|(s, c)| (s.start, s.end, c))
        .collect()
}

#[test]
fn classes_of_a_statement() {
    let source = "ticks left from 0 to sin(1) \"%g\" # x";
    let got = classes(source);
    let want = [
        Keyword, Keyword, Keyword, Number, Keyword, Function, Operator, Number, Operator, String,
        Comment,
    ];
    assert_eq!(got.iter().map(|g| g.2).collect::<Vec<_>>(), want);
    // Every non-blank byte is covered, and the blanks inside the string and comment.
    let comment = got[got.len() - 1].0 as usize;
    for (i, c) in source.char_indices() {
        let covered = got.iter().any(|g| g.0 as usize <= i && i < g.1 as usize);
        assert_eq!(covered, c != ' ' || i > comment, "byte {i}");
    }
}

#[test]
fn function_needs_a_call() {
    assert_eq!(classes("log")[0].2, TokenClass::Identifier);
    assert_eq!(classes("log (2)")[0].2, Function);
    assert_eq!(classes("srand")[0].2, Keyword);
    assert_eq!(classes("srand(1)")[0].2, Function);
}

#[test]
fn errors_do_not_stop_it() {
    assert_eq!(
        classes("a ~ \"b\n$0 1e+ $2;"),
        [
            (0, 1, TokenClass::Identifier),
            (2, 3, Error),
            (4, 6, Error),
            (7, 9, Error),
            (10, 13, Error),
            (14, 16, Parameter),
            (16, 17, Operator),
        ]
    );
}

#[test]
fn continuation_is_not_reported() {
    assert_eq!(
        classes("a \\\nb"),
        [
            (0, 1, TokenClass::Identifier),
            (4, 5, TokenClass::Identifier)
        ]
    );
}

#[test]
fn raw_lines_are_data() {
    use TokenClass::{Data, Identifier};
    // The rows of a data block, and the terminator classed as source.
    assert_eq!(
        classes("data \"r\"\n1 ~\n\"a b\" x\nend \"r\"\nz"),
        [
            (0, 4, Keyword),
            (5, 8, String),
            (9, 10, Data),
            (11, 12, Data),
            (13, 18, Data),
            (19, 20, Data),
            (21, 24, Keyword),
            (25, 28, String),
            (29, 30, Identifier),
        ]
    );
    // `copy until`: the rows start after the statement's own line.
    let got = classes("copy until \"E\" thru {\n$1\n}\n1 2\nE");
    let data: Vec<_> = got
        .iter()
        .filter(|g| g.2 == Data)
        .map(|g| (g.0, g.1))
        .collect();
    assert_eq!(data, [(27, 28), (29, 30)]);
    assert_eq!(got.last(), Some(&(31, 32, Identifier)));
    // Unclosed, the rest of the text is data.
    assert_eq!(
        classes("data \"r\"\n1 ~")[2..],
        [(9, 10, Data), (11, 12, Data)]
    );
    // `copy "file" until` is not raw.
    assert_eq!(classes("copy \"f\" until \"E\"\n~")[4].2, Error);
}

#[test]
fn raw_watch_edges() {
    // A brace closed before the line ends disarms the pattern inside it.
    assert_eq!(
        classes("define m { data \"x\" }\nframe").last(),
        Some(&(22, 27, Keyword))
    );
    // The terminator line does not start a block of its own.
    assert_eq!(
        classes("copy until \"data\"\n1\ndata \"q\"\nframe").last(),
        Some(&(29, 34, Keyword))
    );
}

#[test]
fn troff_line_is_an_error() {
    assert_eq!(classes(".G1 x\nframe")[0], (0, 5, Error));
    assert_eq!(classes(".G1 x\nframe")[1], (6, 11, Keyword));
}

#[test]
fn spans_keep_the_invariants_on_awkward_text() {
    for source in [
        "",
        "\"é\" at 1, 1 # 日本\n",
        "a \\\r\nb",
        "\"unclosed é\n$ 1e+ ~",
        "data \"r\"\né 日本 \"a b\"\nend \"r\"",
        ".G1\n\u{1f600}",
    ] {
        common::invariants::check_highlight(source).unwrap_or_else(|e| panic!("{source:?}: {e}"));
    }
}

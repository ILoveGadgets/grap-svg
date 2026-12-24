//! Property tests: `highlight`, the expander, the parser and `render` never panic, their
//! spans keep their invariants, and `render` is deterministic and gives a scene of
//! finite coordinates. The invariants are `tests/common/invariants.rs`, which the fuzz
//! targets share.
//!
//! The RNG seed is fixed, so a run is reproducible; `PROPTEST_CASES` sets the number
//! of cases (256 by default).

mod common;

use common::invariants::{
    check_highlight, check_located, check_located_in, check_render, check_render_no_data,
    check_render_over, check_scene, check_spans,
};
use grap_svg::expand::expand;
use grap_svg::layout_probe::{auto_range, linear_ticks, log_ticks, tick_label};
use grap_svg::lex::{TokKind, TokLoc};
use grap_svg::{
    Item, LabelMath, Limits, Location, MathBox, Options, Outcome, Output, Point, Scene, Span,
    TokenClass, check, highlight, render,
};
use proptest::prelude::*;
use proptest::test_runner::{FileFailurePersistence, RngSeed};

fn config() -> ProptestConfig {
    ProptestConfig {
        rng_seed: RngSeed::Fixed(0xB2),
        failure_persistence: Some(Box::new(FileFailurePersistence::Direct(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/proptest-regressions/properties.txt"
        )))),
        ..ProptestConfig::default()
    }
}

/// Text weighted towards what the lexer treats specially.
fn source() -> impl Strategy<Value = String> {
    let piece = prop_oneof![
        3 => Just("\"".to_string()),
        3 => Just("\\".to_string()),
        2 => Just("#".to_string()),
        2 => Just("$".to_string()),
        3 => "[0-9]".prop_map(String::from),
        2 => Just("e".to_string()),
        2 => Just(".".to_string()),
        2 => Just("\n".to_string()),
        2 => Just("\r".to_string()),
        2 => Just(" ".to_string()),
        1 => Just("é".to_string()),
        2 => Just("+".to_string()),
        2 => "[a-z]".prop_map(String::from),
        1 => Just("(".to_string()),
        1 => any::<char>().prop_map(String::from),
    ];
    prop::collection::vec(piece, 0..40).prop_map(|v| v.concat())
}

proptest! {
    #![proptest_config(config())]

    #[test]
    fn highlight_never_panics(text in source()) {
        prop_assert!(check_highlight(&text).is_ok(), "{:?}", check_highlight(&text));
        let spans = highlight(&text);
        let mut covered = vec![false; text.len()];
        let mut last = 0usize;
        for (span, _) in &spans {
            let (s, e) = (span.start as usize, span.end as usize);
            prop_assert!(s < e && e <= text.len());
            prop_assert!(s >= last, "spans out of order or overlapping");
            prop_assert!(text.is_char_boundary(s) && text.is_char_boundary(e));
            covered[s..e].iter_mut().for_each(|c| *c = true);
            last = e;
        }
        let bytes = text.as_bytes();
        for (i, &b) in bytes.iter().enumerate() {
            if covered[i] || matches!(b, b' ' | b'\t' | b'\r' | b'\n') {
                continue;
            }
            // Otherwise it must be the `\` of a continuation.
            let after = &bytes[i + 1..];
            let after = after.strip_prefix(b"\r").unwrap_or(after);
            prop_assert!(b == b'\\' && after.starts_with(b"\n"), "byte {} uncovered", i);
        }
        // The lexer agrees with the highlighter about where errors are. `check` gives
        // every lexical error, or else the expander's first error.
        let errors = spans.iter().filter(|s| s.1 == TokenClass::Error).count();
        let lexical = check(&text).iter().filter(|d| is_lexical(d, &text)).count();
        prop_assert_eq!(lexical, errors);
    }

    #[test]
    fn expand_never_panics(text in macro_source()) {
        let limits = Limits { max_tokens: 2000, ..Limits::default() };
        if let Err(d) = expand(&text, &limits) {
            prop_assert!(check_located(&d, &text).is_ok(), "{:?}", check_located(&d, &text));
        }
    }

    /// Every token the expander gives is located in range, on char boundaries, and a
    /// row's fields too.
    #[test]
    fn every_token_span_in_range(text in prop_oneof![macro_source(), raw_source(), token_soup()]) {
        let limits = Limits { max_tokens: 2000, ..Limits::default() };
        let Ok(tokens) = expand(&text, &limits) else { return Ok(()); };
        let in_range = |span: &Span| {
            let (s, e) = (span.start as usize, span.end as usize);
            s <= e && e <= text.len() && text.is_char_boundary(s) && text.is_char_boundary(e)
        };
        for t in &tokens {
            match &t.loc {
                TokLoc::Source(span) | TokLoc::Raw(span) => {
                    prop_assert!(in_range(span), "{:?}", t);
                }
                TokLoc::Data { at, .. } => prop_assert!(in_range(at), "{:?}", t),
            }
            if let TokKind::Rows(rows) = &t.kind {
                for (_, span) in rows.iter().flat_map(|r| &r.fields) {
                    prop_assert!(in_range(span), "{:?}", span);
                }
            }
        }
    }

    /// The highlighter's `Data` spans are the fields of the rows the expander reads, for
    /// raw lines written out in the source.
    #[test]
    fn highlight_raw_lines_agree_with_expander(text in raw_source()) {
        let Ok(tokens) = expand(&text, &Limits::default()) else { return Ok(()); };
        let from_expander: Vec<(u32, u32)> = tokens
            .iter()
            .filter_map(|t| match &t.kind {
                TokKind::Rows(rows) => Some(rows),
                _ => None,
            })
            .flat_map(|rows| rows.iter().flat_map(|r| &r.fields))
            .map(|(_, span)| (span.start, span.end))
            .collect();
        let from_highlight: Vec<(u32, u32)> = highlight(&text)
            .into_iter()
            .filter(|(_, c)| *c == TokenClass::Data)
            .map(|(span, _)| (span.start, span.end))
            .collect();
        prop_assert_eq!(from_highlight, from_expander);
    }
}

/// Sources with raw data lines written out: `data` blocks and `copy until` blocks, with
/// statements, comments and blank lines about them, and fields of every kind.
fn raw_source() -> impl Strategy<Value = String> {
    let field = prop_oneof![
        3 => Just("1"),
        2 => Just("x"),
        2 => Just("\"a b\""),
        1 => Just("é"),
        1 => Just("\"日本\""),
        1 => Just("~"),
        1 => Just("$1"),
        1 => Just("\"\""),
        1 => Just("# c"),
        1 => Just("data"),
        1 => Just("end"),
    ];
    let line = prop::collection::vec(
        (field, prop_oneof![Just(" "), Just("\t"), Just("  ")]),
        0..4,
    )
    .prop_map(|v| {
        v.into_iter()
            .map(|(f, s)| format!("{f}{s}"))
            .collect::<String>()
    });
    let rows = prop::collection::vec(line, 0..4).prop_map(|v| v.join("\n"));
    let block = prop_oneof![
        rows.clone()
            .prop_map(|r| format!("data \"d\"\n{r}\nend \"d\"")),
        rows.clone().prop_map(|r| format!("data \"d\"\n{r}")),
        rows.clone()
            .prop_map(|r| format!("copy until \"E\"\n{r}\nE")),
        rows.clone()
            .prop_map(|r| format!("copy until \"E\" thru {{ next at $1, $2 }}\n{r}\nE")),
        rows.prop_map(|r| format!("copy until \"E\" thru {{\n next at $1, $2\n}}\n{r}\nE")),
        Just("frame".to_string()),
        Just("# é\n".to_string()),
        Just("\"é\" at 1, 1".to_string()),
        Just("\n".to_string()),
    ];
    prop::collection::vec(block, 0..5).prop_map(|v| v.join("\n"))
}

/// Whether a diagnostic is one of the lexer's own: a lexical code, or a troff line,
/// which is `grap.removed` over a line starting with a `.`.
fn is_lexical(d: &grap_svg::Diagnostic, text: &str) -> bool {
    let troff = matches!(&d.location, Location::Source { span, .. }
        if text.as_bytes().get(span.start as usize) == Some(&b'.'));
    LEXICAL.contains(&d.code.0) || (d.code.0 == "grap.removed" && troff)
}

/// The codes of the lexer's own errors.
const LEXICAL: &[&str] = &[
    "grap.bad-char",
    "grap.bad-dollar",
    "grap.bad-number",
    "grap.unclosed-string",
];

/// Sources weighted towards what the expander treats specially.
fn macro_source() -> impl Strategy<Value = String> {
    let piece = prop_oneof![
        3 => Just("define"),
        1 => Just("undefine"),
        3 => Just("{"),
        3 => Just("}"),
        2 => Just("$1"),
        2 => Just("("),
        2 => Just(")"),
        2 => Just(","),
        3 => Just("a"),
        3 => Just("b"),
        1 => Just("thru"),
        1 => Just("X"),
        1 => Just("é"),
        1 => Just("\"v=$1\""),
        2 => Just("copy until \"E\""),
        2 => Just("data \"d\""),
        1 => Just("end \"d\""),
        1 => Just("E"),
        3 => Just("\n"),
    ];
    let sep = prop_oneof![Just(" "), Just("")];
    prop::collection::vec((piece, sep), 0..40)
        .prop_map(|v| v.into_iter().map(|(p, s)| format!("{p}{s}")).collect())
}

/// Token soup: keywords, names, numbers, strings, operators, braces and separators.
fn token_soup() -> impl Strategy<Value = String> {
    let piece = prop_oneof![
        3 => prop::sample::select(grap_svg::lex::KEYWORDS).prop_map(String::from),
        2 => prop::sample::select(&["x", "y", "log", "c", "sin", "sprintf", "rand", "atan2"][..])
            .prop_map(String::from),
        2 => prop::sample::select(&["0", "1", "2.5", ".1", "1e3"][..]).prop_map(String::from),
        1 => prop::sample::select(&["\"a\"", "\"%g\"", "\"\""][..]).prop_map(String::from),
        3 => prop::sample::select(
            &[
                "+", "-", "*", "/", "^", "=", "==", "!=", "<", "<=", ">", ">=", "&&", "||", "!",
                "(", ")", ",", "$1",
            ][..]
        )
        .prop_map(String::from),
        2 => prop::sample::select(&["{", "}"][..]).prop_map(String::from),
        2 => prop::sample::select(&["\n", ";"][..]).prop_map(String::from),
    ];
    prop::collection::vec(piece, 0..40).prop_map(|v| v.join(" "))
}

proptest! {
    #![proptest_config(config())]

    #[test]
    fn parse_never_panics(text in token_soup()) {
        for d in check(&text) {
            prop_assert!(check_located(&d, &text).is_ok(), "{:?}", check_located(&d, &text));
        }
    }

    #[test]
    fn ticks_never_panic(a in finite(), b in finite(), fmt in prop::sample::select(&["%g", "%.1f", "%d", "%e"][..])) {
        let (lo, hi) = if a < b { (a, b) } else { (b, a) };
        prop_assume!(lo < hi);
        let check = |ticks: Vec<f64>| -> Result<(), TestCaseError> {
            prop_assert!(ticks.len() <= 64);
            for t in &ticks {
                prop_assert!(t.is_finite() && *t >= lo && *t <= hi, "{t} outside {lo}..{hi}");
            }
            prop_assert!(ticks.windows(2).all(|w| w[0] <= w[1]), "unsorted {:?}", ticks);
            for t in &ticks {
                prop_assert!(tick_label(fmt, *t).is_ok());
            }
            Ok(())
        };
        check(linear_ticks(lo, hi))?;
        if lo > 0.0 {
            check(log_ticks(lo, hi))?;
        }
        for log in [false, true] {
            if let Some((l, h)) = auto_range(lo, hi, log) {
                prop_assert!(l.is_finite() && h.is_finite());
            }
        }
    }
}

/// Any finite `f64`, weighted towards the extremes and the small.
fn finite() -> impl Strategy<Value = f64> {
    prop_oneof![
        4 => prop::num::f64::NORMAL | prop::num::f64::SUBNORMAL | prop::num::f64::ZERO,
        2 => -1e6f64..1e6,
        1 => prop::sample::select(&[1e15, 1e300, -1e300, 1e-300, 1.7e308, -1.7e308, 5e-324][..]),
    ]
}

/// A number as grap source writes it: ±0, the huge, the tiny, the negative and the
/// plain, in exponent form so that no literal is long.
fn number() -> impl Strategy<Value = String> {
    prop_oneof![
        3 => (-20i32..20).prop_map(|n| n.to_string()),
        2 => finite().prop_map(|v| format!("{v:e}")),
        1 => prop::sample::select(&["0", "-0", "1e308", "-1e308", "1e-308", "5e-324", ".5"][..])
            .prop_map(String::from),
    ]
}

/// An expression: numbers, variables, operators and calls, nested a little.
fn expr() -> impl Strategy<Value = String> {
    let leaf = prop_oneof![
        4 => number(),
        2 => prop::sample::select(&["x", "y", "i"][..]).prop_map(String::from),
        1 => Just("rand()".to_string()),
    ];
    leaf.prop_recursive(3, 12, 2, |inner| {
        prop_oneof![
            (
                inner.clone(),
                prop::sample::select(&["+", "-", "*", "/", "^", "<", "==", "&&", "||"][..]),
                inner.clone()
            )
                .prop_map(|(a, op, b)| format!("({a} {op} {b})")),
            inner.clone().prop_map(|a| format!("-{a}")),
            inner.clone().prop_map(|a| format!("!{a}")),
            (
                prop::sample::select(
                    &[
                        "log", "exp", "int", "sin", "cos", "sqrt", "floor", "ceil", "ln", "eexp"
                    ][..]
                ),
                inner.clone()
            )
                .prop_map(|(f, a)| format!("{f}({a})")),
            (
                prop::sample::select(&["atan2", "min", "max"][..]),
                inner.clone(),
                inner
            )
                .prop_map(|(f, a, b)| format!("{f}({a}, {b})")),
        ]
    })
}

fn side() -> impl Strategy<Value = &'static str> {
    prop::sample::select(&["left", "right", "top", "bot"][..])
}

fn desc() -> impl Strategy<Value = String> {
    prop_oneof![
        3 => Just(String::new()),
        1 => Just("solid".to_string()),
        1 => Just("invis".to_string()),
        1 => number().prop_map(|n| format!("dotted {n}")),
        1 => number().prop_map(|n| format!("dashed {n}")),
    ]
}

/// Text for a string: any characters but a quote, a backslash and a line end, so that
/// multibyte ones (and the lexer's `\` escapes, in the other pieces) are taken.
fn text() -> impl Strategy<Value = String> {
    prop_oneof![
        2 => "[^\"\\\\\n\r]{0,6}",
        1 => prop::sample::select(&["é", "日本語", "😀", "a\u{301}", "\u{2212}1", "x\\n", "%g"][..])
            .prop_map(String::from),
    ]
}

fn string() -> impl Strategy<Value = String> {
    prop_oneof![
        3 => prop::sample::select(&["\"a\"", "\"\"", "\"%g\"", "\"é\"", "math \"x^2\""][..])
            .prop_map(String::from),
        2 => text().prop_map(|t| format!("\"{t}\"")),
        1 => text().prop_map(|t| format!("math \"{t}\"")),
        1 => prop::sample::select(&["math \"bad!\"", "math \"nan\"", "math \"θ!\"", "math \"\""][..])
            .prop_map(String::from),
        1 => expr().prop_map(|e| format!("sprintf(\"%g\", {e})")),
    ]
}

fn point() -> impl Strategy<Value = String> {
    (expr(), expr()).prop_map(|(x, y)| format!("{x}, {y}"))
}

/// A coordinate system's name, or a series', both from a small set so that they meet.
fn coord_name() -> impl Strategy<Value = &'static str> {
    prop::sample::select(&["c", "d"][..])
}

fn series_name() -> impl Strategy<Value = &'static str> {
    prop::sample::select(&["s", "t"][..])
}

/// One statement of the grammar of Task 3, with no block.
fn simple() -> impl Strategy<Value = String> {
    prop_oneof![
        (number(), number(), desc()).prop_map(|(h, w, d)| format!("frame ht {h} wid {w} {d}")),
        (
            number(),
            number(),
            number(),
            number(),
            prop::sample::select(&["", "log x", "log y", "log log"][..])
        )
            .prop_map(|(a, b, c, d, l)| format!("coord x {a}, {b} y {c}, {d} {l}")),
        prop::sample::select(&["coord log x", "coord log y", "coord log log", "coord"][..])
            .prop_map(String::from),
        (
            coord_name(),
            number(),
            number(),
            number(),
            number(),
            prop::sample::select(&["", "log x", "log y", "log log"][..])
        )
            .prop_map(|(n, a, b, c, d, l)| format!("coord {n} x {a}, {b} y {c}, {d} {l}")),
        coord_name().prop_map(|n| format!("coord {n}")),
        (coord_name(), point(), desc()).prop_map(|(n, p, d)| format!("next at {n} {p} {d}")),
        (series_name(), point(), desc()).prop_map(|(n, p, d)| format!("next {n} at {p} {d}")),
        (series_name(), desc()).prop_map(|(n, d)| format!("draw {n} {d}")),
        (series_name(), number()).prop_map(|(n, a)| format!("new {n} dashed {a}")),
        (coord_name(), side(), number()).prop_map(|(n, s, a)| format!("ticks {s} in {a} auto {n}")),
        (side(), number(), number(), number())
            .prop_map(|(s, a, b, c)| format!("ticks {s} from {a} to {b} by {c}")),
        (side(), number(), string()).prop_map(|(s, a, t)| format!("ticks {s} out at {a} {t}")),
        (side(), number(), number())
            .prop_map(|(s, a, b)| format!("grid {s} dotted from {a} to {b}")),
        side().prop_map(|s| format!("ticks {s} off")),
        (side(), string(), number()).prop_map(|(s, t, n)| format!("label {s} {t} up {n}")),
        desc().prop_map(|d| format!("draw {d}")),
        (point(), desc()).prop_map(|(p, d)| format!("next at {p} {d}")),
        (number(), number()).prop_map(|(a, b)| format!("{a} {b}")),
        (string(), point()).prop_map(|(t, p)| format!("{t} at {p}")),
        (string(), point()).prop_map(|(t, p)| format!("{t} unclipped at {p}")),
        (string(), coord_name(), point()).prop_map(|(t, n, p)| format!("{t} at {n} {p}")),
        (expr(), point()).prop_map(|(e, p)| format!("plot {e} at {p}")),
        (point(), point(), desc()).prop_map(|(a, b, d)| format!("line from {a} to {b} {d}")),
        (point(), point()).prop_map(|(a, b)| format!("arrow from {a} to {b}")),
        (point(), number()).prop_map(|(p, r)| format!("circle at {p} radius {r}")),
        (point(), number()).prop_map(|(p, r)| format!("circle at {p} rad {r}")),
        text().prop_map(|t| format!("# {t}")),
        expr().prop_map(|e| format!("x = {e}")),
        expr().prop_map(|e| format!("y = {e}")),
        expr().prop_map(|e| format!("print {e}")),
        number().prop_map(|n| format!("srand({n})")),
        Just("copy thru { next at $1, $2 }".to_string()),
        Just("copy thru { next at c $1, $2 }".to_string()),
        Just("copy".to_string()),
        Just("m(1, 2)".to_string()),
    ]
}

/// A program: statements, with `for` and `if` blocks, after a macro `m`.
fn program() -> impl Strategy<Value = String> {
    let stmt = simple().prop_recursive(2, 16, 4, |inner| {
        let body = prop::collection::vec(inner, 0..4).prop_map(|v| v.join("\n"));
        prop_oneof![
            (number(), number(), number(), body.clone())
                .prop_map(|(a, b, c, s)| format!("for i from {a} to {b} by {c} do {{\n{s}\n}}")),
            (expr(), body.clone(), body)
                .prop_map(|(e, a, b)| format!("if {e} then {{\n{a}\n}} else {{\n{b}\n}}")),
        ]
    });
    prop::collection::vec(stmt, 0..8).prop_map(|v| {
        format!(
            "define m {{ next at $1, $2 }}\nx = 1\ny = 2\ni = 0\ncoord c x 0, 10 y 0, 10\ncoord d x 1, 10 y 1, 10 log y\n{}",
            v.join("\n")
        )
    })
}

/// Rows of random fields: numbers mostly, with words, gaps and multibyte text.
fn rows() -> impl Strategy<Value = String> {
    let field = prop_oneof![
        4 => number(),
        1 => prop::sample::select(
            &["x", "abc", "\"\"", "\u{2212}3", "é", "\"日本 語\"", "😀"][..]
        )
        .prop_map(String::from),
    ];
    prop::collection::vec(
        prop::collection::vec(field, 0..4).prop_map(|f| f.join(" ")),
        0..6,
    )
    .prop_map(|r| r.join("\n"))
}

/// Small limits, so that a loop over a huge range ends soon.
fn limits() -> Limits {
    Limits {
        max_steps: 20_000,
        max_items: 5_000,
        ..Limits::default()
    }
}

/// A `LabelMath` hook for `math "…"`: a box with a group of every kind of item, an error
/// at a `!`, and a box that is not finite for `nan`. It counts what it is asked.
#[derive(Default)]
struct Hook {
    calls: std::cell::Cell<u32>,
    bangs: std::cell::Cell<u32>,
    nans: std::cell::Cell<u32>,
}

impl LabelMath for Hook {
    fn layout(&self, source: &str, size: f64) -> Outcome<MathBox> {
        self.calls.set(self.calls.get() + 1);
        if let Some(i) = source.find('!') {
            self.bangs.set(self.bangs.get() + 1);
            let at = Span {
                start: i as u32,
                end: i as u32 + 1,
            };
            return Err(vec![grap_svg::Diagnostic::error(
                grap_svg::Code("eqn.prop"),
                grap_svg::Origin(0),
                at,
                "bang",
            )]);
        }
        let w = if source == "nan" {
            self.nans.set(self.nans.get() + 1);
            f64::NAN
        } else {
            source.chars().count() as f64 * size
        };
        let p = |x, y| Point { x, y };
        let stroke = grap_svg::Stroke {
            paint: grap_svg::Paint::Role(grap_svg::ColourRole::Foreground),
            width: 1.0,
            dash: Some(vec![2.0, 1.0]),
        };
        let items = vec![
            Item::Line {
                a: p(0.0, 0.0),
                b: p(w, -size),
                stroke: stroke.clone(),
            },
            Item::Circle {
                c: p(w / 2.0, -size / 2.0),
                r: size / 4.0,
                stroke: Some(stroke),
                fill: None,
            },
            Item::Group {
                class: "inner",
                items: vec![Item::Text {
                    at: p(0.0, 0.0),
                    text: source.to_string(),
                    role: grap_svg::FontRole::MathItalic,
                    size,
                    anchor: grap_svg::Anchor::Start,
                    paint: grap_svg::Paint::Role(grap_svg::ColourRole::Foreground),
                }],
            },
        ];
        Ok(Output {
            value: MathBox {
                scene: Scene {
                    width: w,
                    height: size,
                    baseline: size,
                    items,
                },
                width: w,
                ascent: size,
                descent: 0.0,
            },
            warnings: vec![],
        })
    }
}

/// What a render on the big stack gave: what `check_render` said, the codes `render`
/// gave, and how often the hook was called and took its error and non-finite paths.
struct Ran {
    checked: Result<(), String>,
    codes: Vec<&'static str>,
    /// Whether `render` gave `Ok`.
    ok: bool,
    calls: u32,
    bangs: u32,
    nans: u32,
}

/// `check_render` and `render` on a thread with a 2 MiB stack, as `Limits::DEPTH_CEILING`
/// assumes, under small limits (`max_depth` and `max_tokens` where given), with the hook
/// or without.
fn render_big_stack(
    source: &str,
    rows: &str,
    max_depth: Option<u32>,
    max_tokens: Option<u32>,
    hook: bool,
) -> Ran {
    let (source, rows) = (source.to_string(), rows.to_string());
    std::thread::Builder::new()
        .stack_size(2 << 20)
        .spawn(move || {
            let mut limits = limits();
            if let Some(d) = max_depth {
                limits.max_depth = d;
            }
            if let Some(t) = max_tokens {
                limits.max_tokens = t;
            }
            let hook_state = Hook::default();
            let opts = Options {
                label_math: if hook { Some(&hook_state) } else { None },
                limits,
                ..Options::default()
            };
            let checked = check_render(&source, &rows, &opts);
            let data = grap_svg::TextRows::from_whitespace(&rows);
            struct D(grap_svg::TextRows);
            impl grap_svg::DataSource for D {
                fn default(&self) -> Option<&dyn grap_svg::Rows> {
                    Some(&self.0)
                }
            }
            let outcome = render(&source, &D(data), &opts);
            let ok = outcome.is_ok();
            let codes: Vec<&'static str> = match outcome {
                Ok(o) => o.warnings,
                Err(e) => e,
            }
            .iter()
            .map(|d| d.code.0)
            .collect();
            Ran {
                checked,
                codes,
                ok,
                calls: hook_state.calls.get(),
                bangs: hook_state.bangs.get(),
                nans: hook_state.nans.get(),
            }
        })
        .unwrap()
        .join()
        .expect("render panicked")
}

/// A straight-line program that reaches the hook: a `coord`, then math strings as text
/// in range, as tick labels and as axis labels. No loops, so every statement runs.
fn hook_program() -> impl Strategy<Value = String> {
    let math = prop_oneof![
        4 => text().prop_map(|t| format!("math \"{t}\"")),
        2 => Just("math \"x^2\"".to_string()),
        2 => Just("math \"bad!\"".to_string()),
        2 => Just("math \"nan\"".to_string()),
        1 => Just("math \"θ!\"".to_string()),
        1 => Just("\"plain\"".to_string()),
    ];
    let coord_n = || (0u32..=10, 0u32..=10);
    let stmt = prop_oneof![
        (math.clone(), coord_n()).prop_map(|(m, (x, y))| format!("{m} at {x}, {y}")),
        (math.clone(), coord_n()).prop_map(|(m, (x, y))| format!("{m} size 14 above at {x}, {y}")),
        (side(), 0u32..=10, math.clone()).prop_map(|(s, n, m)| format!("ticks {s} out at {n} {m}")),
        (side(), math.clone()).prop_map(|(s, m)| format!("label {s} {m}")),
        (side(), math.clone()).prop_map(|(s, m)| format!("label {s} {m} up 0.2")),
        coord_n().prop_map(|(x, y)| format!("{x} {y}")),
    ];
    prop::collection::vec(stmt, 1..7)
        .prop_map(|v| format!("frame ht 2 wid 3\ncoord x 0, 10 y 0, 10\n{}", v.join("\n")))
}

proptest! {
    #![proptest_config(config())]

    /// Nesting up to and past `max_depth` is `limit.depth` or runs, on a small stack,
    /// and keeps the invariants either way. Each construct that nests by itself is
    /// `limit.depth` exactly when it is nested more than `max_depth` deep.
    #[test]
    fn deep_nesting_keeps_the_invariants(
        kind in 0usize..7,
        n in prop_oneof![180u32..=256, 257u32..=300],
        rows in rows(),
    ) {
        let (source, tokens, depth) = nested(kind, n as usize);
        let rows = if kind == 6 { "1 2".to_string() } else { rows };
        let ran = render_big_stack(&source, &rows, None, tokens, false);
        prop_assert!(ran.checked.is_ok(), "{:?}", ran.checked);
        let deep = ran.codes.contains(&"limit.depth");
        prop_assert_eq!(deep, depth > Limits::default().max_depth as usize, "{} levels of kind {}: {:?}", depth, kind, ran.codes);
    }

    /// The same at small depths, set by `max_depth`.
    #[test]
    fn nesting_at_a_small_max_depth(
        kind in 0usize..7,
        max in 1u32..=24,
        over in 0u32..=2,
        rows in rows(),
    ) {
        let n = (max + over).saturating_sub(1).max(1);
        let (source, tokens, depth) = nested(kind, n as usize);
        let rows = if kind == 6 { "1 2".to_string() } else { rows };
        let ran = render_big_stack(&source, &rows, Some(max), tokens, false);
        prop_assert!(ran.checked.is_ok(), "{:?}", ran.checked);
        let deep = ran.codes.contains(&"limit.depth");
        prop_assert_eq!(deep, depth > max as usize, "{} levels of kind {} at {}: {:?}", depth, kind, max, ran.codes);
    }
}

/// `n` levels of one construct, and the `max_tokens` it needs, if more than the default
/// of the properties: `if` blocks, `for` blocks, the two alternating, parentheses, a
/// chain of macros ending in a `copy` or in a `print`, and nested `copy thru`.
fn nested(kind: usize, n: usize) -> (String, Option<u32>, usize) {
    let source = match kind {
        0 => format!("{}print 1{}", "if 1 then { ".repeat(n), " }".repeat(n)),
        1 => format!(
            "{}print 1{}",
            "for i from 1 to 1 do { ".repeat(n),
            " }".repeat(n)
        ),
        2 => format!(
            "{}print 1{}",
            "if 1 then { for i from 1 to 1 do { ".repeat(n / 2),
            " } }".repeat(n / 2)
        ),
        3 => format!("print {}1{}", "(".repeat(n), ")".repeat(n)),
        4 | 5 => {
            let end = if kind == 4 {
                "copy thru { next at $1, $2 }"
            } else {
                "print 1"
            };
            let mut s = format!("define a0 {{ {end} }}\n");
            for k in 1..n {
                s += &format!("define a{k} {{ a{} }}\n", k - 1);
            }
            s + &format!("a{}", n - 1)
        }
        _ => format!(
            "{}next at $1, $2{}",
            "copy thru { ".repeat(n),
            " }".repeat(n)
        ),
    };
    let depth = if kind == 2 { n / 2 * 2 } else { n };
    (
        source,
        if kind == 6 { Some(2_000_000) } else { None },
        depth,
    )
}

/// The programs of `program` keep the invariants, and enough of them render `Ok` that the
/// interpreter, the layout and the SVG are reached: a program that stopped at its first
/// statement would pass `check_render` too.
#[test]
fn render_keeps_the_invariants() {
    use proptest::test_runner::TestRunner;
    use std::cell::Cell;
    let (cases, oks) = (Cell::new(0u32), Cell::new(0u32));
    TestRunner::new(config())
        .run(&(program(), rows()), |(source, rows)| {
            let ran = render_big_stack(&source, &rows, None, None, false);
            prop_assert!(ran.checked.is_ok(), "{:?}", ran.checked);
            cases.set(cases.get() + 1);
            oks.set(oks.get() + u32::from(ran.ok));
            Ok(())
        })
        .unwrap();
    eprintln!(
        "render: {} of {} programs rendered Ok",
        oks.get(),
        cases.get()
    );
    assert!(
        oks.get() * 100 >= cases.get() * 15,
        "{} of {}",
        oks.get(),
        cases.get()
    );
}

/// Hook calls: it runs in most programs of `hook_program`, and its error and its
/// non-finite box both happen, all through `check_render` on the big stack.
#[test]
fn the_hook_is_exercised_and_the_invariants_hold() {
    use proptest::test_runner::TestRunner;
    use std::cell::Cell;
    let cases = ProptestConfig::default().cases;
    let oks = Cell::new(0u32);
    let (ran_cases, with_calls, bangs, nans, bad_boxes) = (
        Cell::new(0u32),
        Cell::new(0u32),
        Cell::new(0u32),
        Cell::new(0u32),
        Cell::new(0u32),
    );
    let bump = |c: &Cell<u32>, yes: bool| c.set(c.get() + u32::from(yes));
    let mut runner = TestRunner::new(config());
    runner
        .run(&(hook_program(), rows()), |(source, rows)| {
            let ran = render_big_stack(&source, &rows, None, None, true);
            prop_assert!(ran.checked.is_ok(), "{:?}\n{source}", ran.checked);
            bump(&ran_cases, true);
            bump(&oks, ran.ok);
            bump(&with_calls, ran.calls > 0);
            bump(&bangs, ran.bangs > 0);
            bump(&nans, ran.nans > 0);
            bump(&bad_boxes, ran.codes.contains(&"grap.bad-math-box"));
            Ok(())
        })
        .unwrap();
    eprintln!(
        "hook: {}/{} cases called it, {} with its error, {} with a NaN box, {} bad-math-box, {} Ok",
        with_calls.get(),
        ran_cases.get(),
        bangs.get(),
        nans.get(),
        bad_boxes.get(),
        oks.get()
    );
    assert!(ran_cases.get() >= cases);
    assert!(
        with_calls.get() * 10 >= cases * 8,
        "{} of {cases}",
        with_calls.get()
    );
    assert!(bangs.get() > 0 && nans.get() > 0 && bad_boxes.get() > 0);
}

/// The checkers fail on what they check, each of them.
#[test]
fn the_checkers_catch_what_they_check() {
    use grap_svg::{Code, ColourRole, Diagnostic, Origin, Paint, Stroke};
    let at = |origin, start, end| Diagnostic::error(Code("t"), origin, Span { start, end }, "m");
    let source = "é\"";
    assert!(check_located(&at(Origin(0), 0, 2), source).is_ok());
    assert!(check_located(&at(Origin(1), 0, 2), source).is_err());
    assert!(check_located(&at(Origin(0), 0, 4), source).is_err());
    assert!(
        check_located(&at(Origin(0), 1, 2), source).is_err(),
        "inside the é"
    );
    assert!(check_located(&at(Origin(0), 2, 1), source).is_err());
    let mut noisy = at(Origin(0), 0, 0);
    noisy.message = "a\u{1b}[0m".into();
    assert!(check_located(&noisy, source).is_err());

    // Data locations, against rows of 2 and 1 fields.
    let rows = grap_svg::TextRows::from_whitespace("1 2\n3");
    let data = |name: Option<&str>, row, field| {
        let mut d = at(Origin(0), 0, 0);
        d.location = Location::Data {
            name: name.map(Into::into),
            row,
            field,
        };
        d
    };
    assert!(
        check_located(&data(None, 0, 0), source).is_err(),
        "no rows to check it in"
    );
    assert!(check_located_in(&data(None, 0, 1), source, &rows).is_ok());
    assert!(check_located_in(&data(None, 1, 0), source, &rows).is_ok());
    assert!(
        check_located_in(&data(None, 2, 0), source, &rows).is_err(),
        "row"
    );
    assert!(
        check_located_in(&data(None, 1, 1), source, &rows).is_err(),
        "field"
    );
    assert!(
        check_located_in(&data(Some("x"), 0, 0), source, &rows).is_err(),
        "name"
    );
    assert!(check_located_in(&at(Origin(0), 0, 2), source, &rows).is_ok());

    // Spans.
    let sp = |a, b| (Span { start: a, end: b }, TokenClass::Identifier);
    let text = "é ab";
    assert!(check_spans(text, &[sp(0, 2), sp(3, 5)]).is_ok());
    assert!(check_spans(text, &[sp(0, 3), sp(2, 5)]).is_err(), "overlap");
    assert!(check_spans(text, &[sp(3, 5), sp(0, 2)]).is_err(), "order");
    assert!(check_spans(text, &[sp(3, 6)]).is_err(), "range");
    assert!(check_spans(text, &[sp(1, 2)]).is_err(), "mid-char");
    assert!(check_spans(text, &[sp(2, 2)]).is_err(), "empty");
    assert!(check_highlight("a é \"b\" # c\n").is_ok());

    // Scenes: one bad number at a time, in each place a number is.
    let p = |x, y| Point { x, y };
    let pen = |width, dash| Stroke {
        paint: Paint::Role(ColourRole::Foreground),
        width,
        dash,
    };
    let scene = |items| Scene {
        width: 1.0,
        height: 1.0,
        baseline: 0.0,
        items,
    };
    let circle = |r, stroke| Item::Circle {
        c: p(0.0, 0.0),
        r,
        stroke,
        fill: None,
    };
    let line = |stroke| Item::Line {
        a: p(0.0, 0.0),
        b: p(1.0, 1.0),
        stroke,
    };
    let path = |stroke, op| Item::Path {
        ops: vec![op],
        stroke,
        fill: None,
    };
    let move_to = grap_svg::PathOp::Move(p(0.0, 0.0));
    let nan = f64::NAN;
    let good = [
        circle(1.0, Some(pen(1.0, None))),
        line(pen(1.0, Some(vec![1.0, 2.0]))),
        path(Some(pen(1.0, None)), move_to),
    ];
    assert!(check_scene(&scene(good.to_vec())).is_ok());
    let bad = [
        circle(nan, None),
        circle(1.0, Some(pen(nan, None))),
        line(pen(1.0, Some(vec![1.0, f64::INFINITY]))),
        line(pen(f64::INFINITY, None)),
        path(Some(pen(nan, None)), move_to),
        path(
            None,
            grap_svg::PathOp::Cubic(p(0.0, 0.0), p(0.0, nan), p(0.0, 0.0)),
        ),
        Item::Group {
            class: "g",
            items: vec![Item::Group {
                class: "h",
                items: vec![circle(nan, None)],
            }],
        },
        Item::Text {
            at: p(nan, 0.0),
            text: String::new(),
            role: grap_svg::FontRole::Text,
            size: 1.0,
            anchor: grap_svg::Anchor::Start,
            paint: Paint::Role(ColourRole::Foreground),
        },
    ];
    for item in bad {
        assert!(check_scene(&scene(vec![item.clone()])).is_err(), "{item:?}");
    }
    assert!(
        check_scene(&Scene {
            width: nan,
            ..scene(vec![])
        })
        .is_err()
    );

    // check_render itself still passes what is good, with and without the hook.
    let opts = Options::default();
    assert!(check_render("copy thru { next at $1, $2 }", "1 2\n3 \"\"", &opts).is_ok());
    assert!(check_render("frame", "", &opts).is_ok());
    let state = Hook::default();
    let hooked = Options {
        label_math: Some(&state),
        ..Options::default()
    };
    assert!(check_render("\"a\" at 0, 0\nlabel left math \"x^2\"\n", "", &hooked).is_ok());
    assert!(state.calls.get() > 0);
    // With no data at all, as a fuzz input with no NUL has: a `copy` of the default
    // data fails, located in the source, and a program without one passes.
    assert!(check_render_no_data("copy thru { next at $1, $2 }", &opts).is_ok());
    assert!(check_render_no_data("frame\nnext at 1, 2", &opts).is_ok());
    // And a diagnostic located in data, where the checker was told there is none, is
    // refused: here a field that is not a number, checked with no rows.
    struct DefaultRows(grap_svg::TextRows);
    impl grap_svg::DataSource for DefaultRows {
        fn default(&self) -> Option<&dyn grap_svg::Rows> {
            Some(&self.0)
        }
    }
    let data = DefaultRows(grap_svg::TextRows::from_whitespace("1 x"));
    let program = "copy thru { next at $1, $2 }";
    assert!(check_render_over(program, &data, Some(&data.0), &opts).is_ok());
    let refused = check_render_over(program, &data, None, &opts);
    assert!(
        refused
            .as_ref()
            .is_err_and(|e| e.contains("a data location with no rows")),
        "{refused:?}"
    );
}

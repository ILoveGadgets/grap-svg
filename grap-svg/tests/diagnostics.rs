//! Each diagnostic code fires where it says. The table grows with each stage.

use grap_svg::{
    LabelMath, Limits, Location, MathBox, NoData, Options, Outcome, Output, Scene, SvgOptions,
    check, render_svg_with,
};

/// A label hook whose every box is NaN wide.
struct NanBox;

impl LabelMath for NanBox {
    fn layout(&self, _: &str, _: f64) -> Outcome<MathBox> {
        Ok(Output {
            value: MathBox {
                scene: Scene {
                    width: 0.0,
                    height: 0.0,
                    baseline: 0.0,
                    items: Vec::new(),
                },
                width: f64::NAN,
                ascent: 1.0,
                descent: 1.0,
            },
            warnings: Vec::new(),
        })
    }
}

static NAN_BOX: NanBox = NanBox;

/// Source, code and the span the diagnostic is located at.
const CASES: &[(&str, &str, u32, u32)] = &[
    ("x ~ y", "grap.bad-char", 2, 3),
    ("a \\ b", "grap.bad-char", 2, 3),
    ("\"abc", "grap.unclosed-string", 0, 4),
    ("1e+", "grap.bad-number", 0, 3),
    ("1e400", "grap.bad-number", 0, 5),
    ("$0", "grap.bad-dollar", 0, 2),
    ("$x", "grap.bad-dollar", 0, 1),
    ("define a { a }\na", "limit.depth", 15, 16),
    ("define a {", "grap.unclosed-block", 0, 6),
    ("define f { $1 }\nf(1", "grap.unclosed-block", 17, 18),
    ("copy until \"E\"\n1 2", "grap.unclosed-data", 0, 4),
    ("data \"d\"\n1 2\nend d", "grap.unclosed-data", 0, 4),
    ("define m { data \"x\" }\nm", "grap.raw-in-macro", 11, 15),
    ("define frame { }", "grap.bad-define", 7, 12),
    ("copy thru nosuch", "grap.unknown-macro", 10, 16),
    ("frame ht", "grap.syntax", 8, 8),
    ("sh { ls }", "grap.removed", 0, 2),
    (".G1", "grap.removed", 0, 3),
    ("frame\n.G1 x\n", "grap.removed", 6, 11),
    ("bar up 3 wid 0 ht 1", "grap.bad-size", 13, 14),
    ("x = atan2(1)", "grap.bad-call", 4, 12),
    ("ticks left on zz", "grap.undefined-coord", 14, 16),
    ("print y", "grap.undefined-variable", 6, 7),
    ("x = 1/0", "grap.divide-by-zero", 5, 6),
    ("x = 1 % 0", "grap.divide-by-zero", 6, 7),
    ("x = sqrt(-1)", "grap.not-finite", 4, 12),
    ("x = 2^2000", "grap.not-finite", 4, 10),
    ("print sprintf(\"%d %d\", 1)", "grap.format", 14, 21),
    ("print sprintf(\"%g\", 1, 2)", "grap.surplus-args", 6, 25),
    ("srand(1e300)", "grap.bad-seed", 6, 11),
    ("if \"a\" == 1 then { }", "grap.type", 10, 11),
    ("for i from 0 to 1 by 0 do { }", "grap.bad-step", 21, 22),
    ("print 1", "grap.print", 0, 7),
    ("coord x 1, 1", "grap.empty-range", 0, 12),
    ("frame ht 0", "grap.bad-size", 9, 10),
    ("circle at 1,1 radius -1", "grap.bad-size", 21, 23),
    ("\"a\" size -10 at 1,1", "grap.bad-size", 10, 12),
    ("draw dashed 0", "grap.bad-size", 12, 13),
    ("line from 0,0 to 1,1 thickness 0", "grap.bad-size", 31, 32),
    (
        "line from 0,0 to 1,1 color \"#abcd\"",
        "grap.bad-colour",
        27,
        34,
    ),
    ("circle at 1,1 fill 2", "grap.bad-colour", 19, 20),
    ("for i from 1 to 0 by /2 do { }", "grap.bad-step", 22, 23),
    ("coord x 0, 1 log x", "grap.log-nonpositive", 0, 18),
    (
        "for i from 1 to 1e9 do { circle at i, i }",
        "limit.items",
        0,
        41,
    ),
    (
        "copy until \"E\" thru { next at $1, $2 }\n1\nE",
        "grap.missing-field",
        34,
        36,
    ),
    (
        "copy until \"E\" thru { plot math $1 at 1,1 }\nx\nE",
        "grap.data-in-math",
        32,
        34,
    ),
    ("copy", "grap.no-data", 0, 4),
    ("copy \"zz\"", "grap.unknown-data", 5, 9),
    (
        "data \"e\"\nend \"e\"\ncopy \"e\"",
        "grap.empty-data",
        17,
        25,
    ),
    (
        "copy until \"E\" thru { next at $1, 1 }\nabc\nE",
        "grap.data-not-number",
        38,
        41,
    ),
    ("copy until \"E\"\n\"\" 1\nE", "grap.data-empty", 15, 17),
    ("-1.7e308 1\n1.7e308 1", "grap.range-overflow", 0, 8),
    ("coord log x\n5e-324 1", "grap.range-overflow", 12, 18),
    ("coord x -1e308, 1e308", "grap.range-overflow", 0, 21),
    ("coord log y\n1 0", "grap.log-nonpositive", 14, 15),
    (
        "coord x 0,1 y 0,1\n\"a\" at 2, 2",
        "grap.clipped-text",
        18,
        29,
    ),
    ("for i from 1 to 1e9 do { x = i }", "limit.steps", 0, 32),
    (
        "define a { 1 1 1 1 1 1 1 1 1 1 }\ndefine b { a a a a a a a a a a }\n\
         define c { b b b b b b b b b b }\ndefine d { c c c c c c c c c c }\n\
         define e { d d d d d d d d d d }\ne e",
        "limit.tokens",
        165,
        166,
    ),
];

/// A case run with options other than the defaults: the source, the options, the code
/// and the span.
type OptionCase = (
    &'static str,
    fn() -> Options<'static>,
    &'static str,
    u32,
    u32,
);

/// The cases that need options other than the defaults, for `render_svg_with`.
const OPTION_CASES: &[OptionCase] = &[
    (
        "label bot math \"x\"",
        || Options {
            label_math: Some(&NAN_BOX),
            ..Options::default()
        },
        "grap.bad-math-box",
        10,
        18,
    ),
    (
        "frame",
        || Options {
            font_size: 0.0,
            ..Options::default()
        },
        "grap.bad-font-size",
        0,
        0,
    ),
    (
        "frame",
        || Options {
            variables: &[("frame", 1.0)],
            ..Options::default()
        },
        "grap.bad-variable",
        0,
        0,
    ),
    (
        "frame",
        || Options {
            limits: Limits {
                max_output_bytes: 10,
                ..Limits::default()
            },
            ..Options::default()
        },
        "limit.output",
        0,
        5,
    ),
    (
        "frame # long",
        || Options {
            limits: Limits {
                max_input_bytes: 5,
                ..Limits::default()
            },
            ..Options::default()
        },
        "limit.input",
        5,
        12,
    ),
];

#[test]
fn each_option_case_fires() {
    for &(source, opts, code, start, end) in OPTION_CASES {
        let found =
            render_svg_with(source, &NoData, &SvgOptions::default(), &opts()).expect_err(source);
        let hit = found.iter().any(|d| {
            d.code.0 == code
                && matches!(&d.location, Location::Source { span, .. }
                    if (span.start, span.end) == (start, end))
        });
        assert!(
            hit,
            "{source:?} should give {code} at {start}..{end}: {found:?}"
        );
    }
}

#[test]
fn every_catalogued_code_has_a_case() {
    let cased: Vec<&str> = CASES
        .iter()
        .map(|c| c.1)
        .chain(OPTION_CASES.iter().map(|c| c.2))
        .collect();
    let missing: Vec<&str> = grap_svg::codes::ALL
        .iter()
        .map(|c| c.0)
        .filter(|c| !cased.contains(c))
        .collect();
    assert!(missing.is_empty(), "no case for {missing:?}");
}

/// The cases skipped under Miri, which `tools/check_platforms.py` runs this test under.
/// Each runs to a default limit of 100,000 or more (items, steps, tokens): natively a
/// moment, under Miri most of an hour, and on a 32-bit target the million steps of
/// `limit.steps` run Miri out of address space (it does not reuse freed addresses
/// dependably). They still run natively; the limits do not depend on the target.
const MIRI_SKIPS: &[&str] = &["limit.items", "limit.steps", "limit.tokens"];

#[test]
fn each_case_fires() {
    for &(source, code, start, end) in CASES {
        if cfg!(miri) && MIRI_SKIPS.contains(&code) {
            continue;
        }
        let found = check(source);
        let hit = found.iter().any(|d| {
            d.code.0 == code
                && matches!(&d.location, Location::Source { span, .. }
                    if (span.start, span.end) == (start, end))
        });
        assert!(
            hit,
            "{source:?} should give {code} at {start}..{end}: {found:?}"
        );
    }
}

#[test]
fn deep_nesting_is_limit_depth() {
    // 300 nested `(`: the 257th crosses the default depth of 256.
    let source = format!("x = {}1{}", "(".repeat(300), ")".repeat(300));
    let found = check(&source);
    assert!(
        found.iter().any(|d| d.code.0 == "limit.depth"
            && matches!(&d.location, Location::Source { span, .. }
                if (span.start, span.end) == (260, 261))),
        "{found:?}"
    );
}

#[test]
fn oversized_source_is_limit_input() {
    let max = Limits::default().max_input_bytes as usize;
    let source = "#".repeat(max + 3);
    let found = check(&source);
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!(found[0].code.0, "limit.input");
    assert!(
        matches!(&found[0].location, Location::Source { span, .. }
            if (span.start as usize, span.end as usize) == (max, max + 3)),
        "{found:?}"
    );
}

#[test]
fn catalogue_is_sorted_and_unique() {
    let names: Vec<_> = grap_svg::codes::ALL.iter().map(|c| c.0).collect();
    assert!(names.windows(2).all(|w| w[0] < w[1]), "{names:?}");
}

#[test]
fn every_code_is_in_the_catalogue() {
    for code in CASES
        .iter()
        .map(|c| c.1)
        .chain(OPTION_CASES.iter().map(|c| c.2))
    {
        assert!(grap_svg::codes::ALL.iter().any(|c| c.0 == code), "{code}");
    }
}

#[test]
fn clean_source_has_no_diagnostics() {
    assert!(check("frame ht 2\nnext at 1, 2 # ok\n").is_empty());
}

#[test]
fn raw_data_lines_are_not_lexed() {
    assert!(check("data \"r\"\n1 ~ $0 \"a\nend \"r\"\n").is_empty());
    assert!(check("copy until \"E\" thru { plot \"$1\" at 1, $2 }\n1e+ 2\nE\n").is_empty());
}

#[test]
fn check_reads_raw_lines_as_the_expander_does() {
    // A pattern in a brace closed on its line is disarmed: both errors are lexical.
    let found = check("define m { data \"x\" }\nframe ~ ht\nnext ~");
    assert_eq!(found.len(), 2, "{found:?}");
    // An empty macro between `copy` and `until`: the expander reads raw lines.
    // The `~` is read as a field, which is not a number, not as a bad character.
    let found = check("define z { }\ncopy z until \"E\"\n1 ~\nE\n");
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!(found[0].code.0, "grap.data-not-number");
    // A terminator line that is itself `data "q"` starts nothing.
    let found = check("copy until \"data\"\n1\ndata \"q\"\nframe ~\nx ~");
    assert_eq!(found.len(), 2, "{found:?}");
}

#[test]
fn retired_codes_stay_catalogued_and_are_never_raised() {
    let retired: Vec<&str> = grap_svg::codes::RETIRED.iter().map(|c| c.0).collect();
    assert!(retired.windows(2).all(|w| w[0] < w[1]), "{retired:?}");
    // The code keeps its name, and a retired code needs no case since it never fires.
    assert!(retired.contains(&"grap.unsupported"), "{retired:?}");
    for c in &retired {
        assert!(!grap_svg::codes::ALL.iter().any(|a| a.0 == *c), "{c}");
    }
    // `bar` was the one construct that gave grap.unsupported.
    assert!(
        check("bar up 1 ht 1").is_empty(),
        "{:?}",
        check("bar up 1 ht 1")
    );
}

//! The interpreter: values, built-ins, loops, lines, ticks and the model it builds.

use figure_base::format::{Arg, sprintf};
use figure_base::rand::SplitMix64;
use grap_svg::{Diagnostic, NoData, model_debug};

/// The model of `source` with no data, printed compactly.
fn model(source: &str) -> String {
    model_debug(source, &NoData).unwrap_or_else(|d| panic!("{source:?}: {d:?}"))
}

/// The errors of `source`.
fn errors(source: &str) -> Vec<Diagnostic> {
    match model_debug(source, &NoData) {
        Ok(m) => panic!("{source:?} should fail, but gave\n{m}"),
        Err(d) => d,
    }
}

/// The messages of the `print` notes, in order.
fn prints(source: &str) -> Vec<String> {
    model(source)
        .lines()
        .filter_map(|l| l.strip_prefix("note grap.print "))
        .map(|l| l.split_once(": ").expect("a message").1.to_string())
        .collect()
}

fn g(v: f64) -> String {
    sprintf("%g", &[Arg::Num(v)]).unwrap()
}

/// The lines of the model that start with `prefix`.
fn lines_with(source: &str, prefix: &str) -> Vec<String> {
    model(source)
        .lines()
        .filter(|l| l.starts_with(prefix))
        .map(String::from)
        .collect()
}

#[test]
fn arith_builtins() {
    let source = "x = log(1000) + exp(2) + int(-3.7) + eexp(0) + ln(1)\nprint x";
    assert_eq!(prints(source), [g(3.0 + 100.0 - 3.0 + 1.0 + 0.0)]);
    assert_eq!(prints(source), ["101"]);
}

#[test]
fn rand_seeded() {
    let mut r = SplitMix64::new(0);
    let (a, b) = (r.next_f64(), r.next_f64());
    assert_eq!(prints("print rand()\nprint rand()"), [g(a), g(b)]);
    let five = SplitMix64::new(5).next_f64();
    assert_eq!(prints("srand(5)\nprint rand()"), [g(five)]);
    let max = SplitMix64::new(u64::MAX).next_f64();
    assert_eq!(prints("srand(-1)\nprint rand()"), [g(max)]);
    // Each run starts again from 0.
    assert_eq!(prints("print rand()"), [g(a)]);
}

#[test]
fn for_exact() {
    let source = "n = 0\nfor i from 0 to 1 by 0.1 do { n = n + 1 }\nprint n";
    assert_eq!(prints(source), ["11"]);
    let source = "n = 0\nfor i from 2 to 32 by *2 do { n = n + 1 }\nprint n";
    assert_eq!(prints(source), ["5"]);
    let source = "n = 0\nfor i from 32 to 2 by /2 do { n = n + 1 }\nprint n\nprint i";
    assert_eq!(prints(source), ["5", "2"]);
    let source = "n = 0\nfor i = 5 to 1 by -2 do { n = n + 1 }\nprint n\nprint i";
    assert_eq!(prints(source), ["3", "1"]);
}

#[test]
fn bad_steps() {
    for source in [
        "for i from 0 to 1 by 0 do { }",
        "for i from 1 to 8 by *1 do { }",
        "for i from 0 to 8 by *2 do { }",
        "for i from 8 to 1 by -0 do { }",
    ] {
        let found = errors(source);
        assert_eq!(found[0].code.0, "grap.bad-step", "{source:?}: {found:?}");
    }
    let found = errors("for i from 0 to 1 by 0 do { }");
    assert_eq!(found[0].location, src(21, 22));
    let source = "n = 0\nfor i from 3 to 1 do { n = n + 1 }\nprint n";
    assert_eq!(prints(source), ["0"]);
}

#[test]
fn draw_rules() {
    let m = lines_with(
        "draw a solid\nnext a at 1,1\ndraw a\nnext a at 2,2\nnext b at 1,1",
        "line ",
    );
    assert_eq!(
        m,
        [
            "line 0 solid nomarker: 1,1",
            "line 0 solid nomarker: 2,2",
            "line 1 invis bullet: 1,1",
        ]
    );
    // A later draw keeps the marker unless it gives one; "" removes it.
    let m = lines_with(
        "draw a dashed \"x\"\nnext a at 1,1\ndraw a\nnext a at 2,2\ndraw a \"\"\nnext a at 3,3",
        "line ",
    );
    assert_eq!(
        m,
        [
            "line 0 dashed marker \"x\" 10pt: 1,1",
            "line 0 dashed marker \"x\" 10pt: 2,2",
            "line 0 dashed nomarker: 3,3",
        ]
    );
    // The unnamed line; and a next with a desc is a piece of its own.
    let m = lines_with("next at 1,1\nnext at 2,2 dashed\nnext at 3,3", "line ");
    assert_eq!(
        m,
        [
            "line 0 invis bullet: 1,1",
            "line 0 dashed nomarker: 1,1 2,2",
            "line 0 invis bullet: 2,2 3,3",
        ]
    );
}

#[test]
fn one_marker_per_point() {
    // The styled step has no marker; its end is marked once, in the piece that
    // starts there, even when no point follows.
    let m = lines_with("next at 1,1\nnext at 2,2 dashed", "line ");
    assert_eq!(
        m,
        [
            "line 0 invis bullet: 1,1",
            "line 0 dashed nomarker: 1,1 2,2",
            "line 0 invis bullet: 2,2",
        ]
    );
    let m = lines_with("next at 1,1 dashed\nnext at 2,2 solid", "line ");
    assert_eq!(
        m,
        [
            "line 0 dashed nomarker: 1,1",
            "line 0 invis bullet: 1,1",
            "line 0 solid nomarker: 1,1 2,2",
            "line 0 invis bullet: 2,2",
        ]
    );
}

#[test]
fn numbers() {
    assert_eq!(
        lines_with("1 2 3", "line "),
        ["line 0 invis bullet: 1,2 1,3"]
    );
    // A line of one number is a y, at x = how many number lines came before it in the
    // graph, from 0, as in Faber's grap (B3: example.ms plots a column of times so).
    assert_eq!(lines_with("1", "line "), ["line 0 invis bullet: 0,1"]);
    let points: Vec<String> = lines_with("draw solid\n1\n2\n5 10\nnew dashed\n3\n3", "line ")
        .into_iter()
        .map(|l| l.split_once(": ").unwrap().1.to_string())
        .collect();
    assert_eq!(points, ["0,1 1,2 5,10", "3,3 4,3"]);
    // Rows that copy reads without thru count the same way.
    assert_eq!(
        lines_with("7\ncopy until \"E\"\n8\n9 4\n10\nE", "line "),
        ["line 0 invis bullet: 0,7 1,8 9,4 3,10"]
    );
}

#[test]
fn ticks_model() {
    let m = model("ticks left off");
    assert!(m.contains("\nticks left off len 0.125 shift 0,0\n"), "{m}");
    assert!(
        m.contains("\nticks bot auto 0 len 0.125 shift 0,0\n"),
        "{m}"
    );
    let m = model("ticks bot out 0.2 at 1 \"a\", 2");
    assert!(
        m.contains(
            "\nticks bot off len 0.2 shift 0,0: 1 \"a\" 10pt len 0.2, 2 \"2\" 10pt len 0.2\n"
        ),
        "{m}"
    );
    let m = model("ticks left from 0 to 4 by 2");
    assert!(
        m.contains("\nticks left off len 0.125 shift 0,0: 0 \"0\" 10pt len 0.125, 2 \"2\" 10pt len 0.125, 4 \"4\" 10pt len 0.125\n"),
        "{m}"
    );
}

#[test]
fn ticks_off_clears_explicit_ticks() {
    let m = model("ticks left from 0 to 4 by 2\nticks left off");
    assert!(m.contains("\nticks left off len 0.125 shift 0,0\n"), "{m}");
    assert!(!m.contains("ticks left off len 0.125 shift 0,0:"), "{m}");
    let m = model("ticks left at 1 \"a\"\nticks left off");
    assert!(m.contains("\nticks left off len 0.125 shift 0,0\n"), "{m}");
}

#[test]
fn tick_labels_are_formats_or_text() {
    let m = model("ticks bot at 1 \"a\", 2 \"%.1f\", 3 \"\", 4");
    assert!(
        m.contains("\nticks bot off len 0.125 shift 0,0: 1 \"a\" 10pt len 0.125, 2 \"2.0\" 10pt len 0.125, 3 len 0.125, 4 \"4\" 10pt len 0.125\n"),
        "{m}"
    );
    let m = model("ticks left from 1 to 2 \"x\"");
    assert!(
        m.contains(": 1 \"x\" 10pt len 0.125, 2 \"x\" 10pt len 0.125\n"),
        "{m}"
    );
    let m = model("ticks left from 1 to 2 \"%.2f s\"");
    assert!(
        m.contains(": 1 \"1.00 s\" 10pt len 0.125, 2 \"2.00 s\" 10pt len 0.125\n"),
        "{m}"
    );
    let m = model("grid left at 1 \"%g%%\", 2 \"two\", 3 \"\"");
    assert!(
        m.contains("\ngrid left off: 1 dotted \"1%\" 10pt, 2 dotted \"two\" 10pt, 3 dotted\n"),
        "{m}"
    );
    // A `sprintf` is formatted once, by its author: its `%` is text.
    let m = model("ticks left at 1 sprintf(\"%g%%\", 5)");
    assert!(m.contains(": 1 \"5%\" 10pt len 0.125\n"), "{m}");
    let found = errors("ticks bot at 1 \"%q\"");
    assert_eq!(found[0].code.0, "grap.format");
    assert_eq!(found[0].location, src(15, 19));
    let found = errors("grid bot from 1 to 2 \"%d %d\"");
    assert_eq!(found[0].code.0, "grap.format");
    assert_eq!(found[0].location, src(21, 28));
}

#[test]
fn grid_keeps_its_shift() {
    let m = model("grid left up 0.1 at 1 \"a\"");
    assert!(
        m.contains("\ngrid left off: 1 dotted \"a\" 10pt shift 0,0.1\n"),
        "{m}"
    );
}

#[test]
fn auto_grid_keeps_its_shift() {
    let m = model("grid left up 0.1");
    assert!(m.contains("\ngrid left auto 0 dotted shift 0,0.1\n"), "{m}");
    let m = model("grid bot ticks off dashed");
    assert!(m.contains("\ngrid bot auto 0 dashed unlabelled\n"), "{m}");
}

#[test]
fn tick_options_with_no_side_reach_every_side() {
    let m = model("ticks out 0.2 at 1");
    for side in ["left auto 0", "right off", "top off"] {
        assert!(
            m.contains(&format!("\nticks {side} len 0.2 shift 0,0\n")),
            "{m}"
        );
    }
    assert!(
        m.contains("\nticks bot off len 0.2 shift 0,0: 1 \"1\" 10pt len 0.2\n"),
        "{m}"
    );
    let m = model("ticks bot at 1\nticks off");
    assert!(m.contains("\nticks bot off len 0.125 shift 0,0\n"), "{m}");
    assert!(m.contains("\nticks left off len 0.125 shift 0,0\n"), "{m}");
}

#[test]
fn halving_towards_zero_is_a_bad_step() {
    let found = errors("for i from 1 to 0 by /2 do { }");
    assert_eq!(found[0].code.0, "grap.bad-step");
    assert_eq!(found[0].location, src(22, 23));
    let found = errors("ticks left from 1 to -1 by /2");
    assert_eq!(found[0].code.0, "grap.bad-step");
    let found = errors("for i from 0 to 8 by *2 do { }");
    assert_eq!(found[0].location, src(22, 23));
}

#[test]
fn sizes_are_checked() {
    for (source, start, end) in [
        ("frame ht 0", 9, 10),
        ("frame wid -1", 10, 12),
        ("circle at 1,1 radius -0.1", 21, 25),
        ("\"a\" size 0 at 1,1", 9, 10),
        ("\"a\" size -10 at 1,1", 10, 12),
        ("draw dashed 0", 12, 13),
        ("line from 0,0 to 1,1 dotted -1", 28, 30),
    ] {
        let found = errors(source);
        assert_eq!(found[0].code.0, "grap.bad-size", "{source:?}");
        assert_eq!(found[0].location, src(start, end), "{source:?}");
    }
    // A radius of 0 is allowed.
    assert!(model("circle at 1,1 radius 0").contains("\ncircle 1,1 r 0 solid\n"));
}

#[test]
fn coord_that_never_ran() {
    let source = "if 0 then { coord c }\nnext at c 1, 1";
    let found = errors(source);
    assert_eq!(found[0].code.0, "grap.undefined-coord");
    assert_eq!(found[0].location, src(22, 36));
}

#[test]
fn edges_of_seeds_and_results() {
    assert_eq!(prints("srand(-9223372036854775808)\nprint 1"), ["1"]);
    // The largest seed is the greatest f64 below 2^63; 2^63 - 1 is not one, and reads as 2^63.
    assert_eq!(prints("srand(9223372036854774784)\nprint 1"), ["1"]);
    let found = errors("srand(9223372036854775807)");
    assert_eq!(found[0].code.0, "grap.bad-seed");
    let found = errors("srand(9223372036854775808)");
    assert_eq!(found[0].code.0, "grap.bad-seed");
    for source in ["x = 0^-1", "x = log(0)"] {
        assert_eq!(errors(source)[0].code.0, "grap.not-finite", "{source:?}");
    }
}

#[test]
fn string_compare() {
    assert_eq!(prints("if \"a\" == \"a\" then { print 1 }"), ["1"]);
    assert_eq!(
        prints("if \"a\" != \"b\" then { print 1 } else { print 2 }"),
        ["1"]
    );
    let found = errors("if \"a\" == 1 then { }");
    assert_eq!(found[0].code.0, "grap.type");
}

#[test]
fn not_binds_below_comparisons() {
    // `a * !b + c` is `a * !(b + c)`.
    assert_eq!(prints("a = 2\nb = 0\nc = 1\nprint a * !b + c"), ["0"]);
    assert_eq!(prints("print !0 && 1"), ["1"]);
}

#[test]
fn strings_and_sprintf() {
    assert_eq!(prints("print strlen(\"héllo\")"), ["5"]);
    assert_eq!(
        prints("print sprintf(\"%05.1f|%s\", 3.14159, \"x\")"),
        ["003.1|x"]
    );
    assert_eq!(prints("print \"a\tb\""), ["a b"]);
    assert_eq!(prints("print min(3, 2) + max(3, 2)"), ["5"]);
    let m = model("print sprintf(\"%g\", 1, 2)");
    assert!(m.contains("\nwarning grap.surplus-args 6..25: "), "{m}");
}

#[test]
fn marks_and_labels() {
    let m = model(
        "frame ht 1 wid 2 dashed 0.1 left invis\n\
         coord c x 0, 10 y 1, 100 log y\n\
         \"a\" ljust size +2, math \"x\" unclipped at c 1, 2\n\
         plot 3 \"%.1f\" at 0, 0\n\
         arrow from 0,0 to 1,1 dotted\n\
         circle at 1,1 radius 0.5\n\
         label left \"y\" \"z\" left 0.2\n\
         grid bot ticks off at 1, 2",
    );
    let want = "frame ht 1 wid 2 left invis right dashed 0.1 top dashed 0.1 bot dashed 0.1\n\
                coord 0 x auto y auto\n\
                coord 1 \"c\" x 0..10 y 1..100 log\n\
                text #1:1,2: \"a\" ljust 12pt, \"x\" math 10pt unclipped\n\
                text 0,0: \"3.0\" 10pt\n\
                arrow 0,0 -> 1,1 dotted\n\
                circle 1,1 r 0.5 solid\n\
                label left shift -0.2,0: \"y\" 10pt, \"z\" 10pt\n";
    assert!(m.starts_with(want), "{m}");
    assert!(m.contains("\ngrid bot off: 1 dotted, 2 dotted\n"), "{m}");
}

#[test]
fn frame_description_evaluated_once() {
    // The description's expressions are evaluated once for all four sides, as B3
    // did: one rand() for the spacing, so the sides agree and the next rand() is the
    // generator's second value.
    let mut r = SplitMix64::new(0);
    let spacing = r.next_f64() * 0.2 + 0.05;
    let next = r.next_f64();
    let source = "frame dotted (rand()*0.2+0.05)\nprint rand()";
    let m = model(source);
    let frame = m.lines().find(|l| l.starts_with("frame ")).unwrap();
    let d = format!("dotted {spacing}");
    assert_eq!(
        frame,
        format!("frame ht 2 wid 3 left {d} right {d} top {d} bot {d}"),
        "{m}"
    );
    assert_eq!(prints(source), [g(next)]);
}

#[test]
fn coord_ranges() {
    let found = errors("coord x 1, 1");
    assert_eq!(found[0].code.0, "grap.empty-range");
    assert_eq!(found[0].location, src(0, 12));
    let found = errors("coord x 0, 10 log x");
    assert_eq!(found[0].code.0, "grap.log-nonpositive");
    // A later coord changes only what it states.
    let m = model("coord x 1, 2\ncoord y 3, 4 log y");
    assert!(m.contains("\ncoord 0 x 1..2 y 3..4 log\n"), "{m}");
}

#[test]
fn deep_trees_run_on_a_small_stack() {
    // Blocks and expressions as deep as the limit allow run on a quarter of the 2 MiB
    // that `Limits::DEPTH_CEILING` is set for, in a debug build too.
    let blocks = format!("{}print 1{}", "if 1 then { ".repeat(255), " }".repeat(255));
    let powers = format!("print {}", vec!["1"; 250].join("^"));
    let negations = format!("print {}1", "-".repeat(254));
    for source in [blocks, powers, negations] {
        let handle = std::thread::Builder::new()
            .stack_size(512 * 1024)
            .spawn(move || prints(&source))
            .unwrap();
        assert_eq!(handle.join().unwrap(), ["1"]);
    }
}

#[test]
fn million_circles_stop_quickly() {
    let source = "for i from 1 to 1e9 do { circle at i, i }";
    let start = std::time::Instant::now();
    let found = errors(source);
    let elapsed = start.elapsed();
    let limit = if cfg!(debug_assertions) { 10.0 } else { 1.0 };
    assert!(elapsed.as_secs_f64() < limit, "{elapsed:?}");
    assert!(
        matches!(found[0].code.0, "limit.steps" | "limit.items"),
        "{found:?}"
    );
    assert_eq!(found[0].location, src(0, source.len() as u32));
}

fn src(start: u32, end: u32) -> grap_svg::Location {
    grap_svg::Location::Source {
        origin: grap_svg::Origin(0),
        span: grap_svg::Span { start, end },
    }
}

#[test]
fn ticks_with_a_side_and_no_list_are_automatic() {
    // Faber's grap(1): `ticks side [in|out [len]]` turns on automatic ticks for the side.
    let m = model("ticks right out\nticks top out 0.2");
    assert!(
        m.contains("\nticks right auto 0 len 0.125 shift 0,0\n"),
        "{m}"
    );
    assert!(m.contains("\nticks top auto 0 len 0.2 shift 0,0\n"), "{m}");
    assert!(
        m.contains("\nticks left auto 0 len 0.125 shift 0,0\n"),
        "{m}"
    );
    let m = model("ticks right");
    assert!(
        m.contains("\nticks right auto 0 len 0.125 shift 0,0\n"),
        "{m}"
    );
    // A side that has ticks in another system keeps that system.
    let m = model("coord b x 0, 1 y 0, 5\nticks right on b\nticks right in");
    assert!(
        m.contains("\nticks right auto 1 len -0.125 shift 0,0\n"),
        "{m}"
    );
    // A list already there stays, and automatic ticks join it, as in Faber.
    let m = model("ticks left at 2\nticks left out");
    assert!(
        m.contains("\nticks left auto 0 len 0.125 shift 0,0: 2 \"2\" 10pt len 0.125\n"),
        "{m}"
    );
}

#[test]
fn ticks_in_or_out_with_no_side_reach_all_four_sides() {
    // The B2 ruling: with no side, `in` and `out` apply to all four sides.
    let m = model("ticks in");
    for side in ["left", "right", "top", "bot"] {
        assert!(
            m.contains(&format!("\nticks {side} auto 0 len -0.125 shift 0,0\n")),
            "{m}"
        );
    }
    // With neither, it is `ticks on`: the bottom and the left.
    let m = model("ticks off\nticks");
    assert!(
        m.contains("\nticks left auto 0 len 0.125 shift 0,0\n"),
        "{m}"
    );
    assert!(
        m.contains("\nticks bot auto 0 len 0.125 shift 0,0\n"),
        "{m}"
    );
    assert!(m.contains("\nticks right off len 0.125 shift 0,0\n"), "{m}");
}

#[test]
fn a_tick_at_minus_zero_is_labelled_zero() {
    // The B2 rule for automatic ticks holds for a list too: a label that would read
    // as -0 reads as 0. Faber's grap prints "-0" here.
    let source = "ticks bot at -1, -0, 1\nticks left at 0 * -1, -0.04 \"%.1f\", -0.04 \"%.0f s\"";
    let m = model(source);
    assert!(!m.contains("\"-0"), "{m}");
    let bot = lines_with(source, "ticks bot");
    assert!(
        bot[0].contains("\"-1\"") && bot[0].contains("\"0\""),
        "{bot:?}"
    );
    let left = lines_with(source, "ticks left");
    assert!(
        left[0].contains("\"0\"") && left[0].contains("\"0.0\"") && left[0].contains("\"0 s\""),
        "{left:?}"
    );
    // A grid line is labelled the same way.
    let m = model("grid bot at -0");
    assert!(!m.contains("\"-0"), "{m}");
}

#[test]
fn percent_is_fmod() {
    assert_eq!(prints("print 7 % 3"), ["1"]);
    assert_eq!(prints("print -7 % 3"), ["-1"]);
    assert_eq!(prints("print 7.5 % 2"), ["1.5"]);
    assert_eq!(prints("print 7 % -3"), ["1"]);
    // At the precedence of `*` and `/`, left to right.
    assert_eq!(prints("print 1 + 7 % 4 * 2"), ["7"]);
    assert_eq!(prints("print 10 / 4 % 2"), ["0.5"]);
}

#[test]
fn percent_by_zero() {
    let d = errors("x = 1 % 0");
    assert_eq!(d[0].code.0, "grap.divide-by-zero");
    assert_eq!(
        d[0].location,
        grap_svg::Location::Source {
            origin: figure_base::Origin(0),
            span: grap_svg::Span { start: 6, end: 7 },
        }
    );
}

/// FNV-1a over the text, to pin a large model without storing it.
fn fnv(s: &str) -> u64 {
    s.bytes().fold(0xcbf2_9ce4_8422_2325, |h, b| {
        (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3)
    })
}

#[test]
fn many_named_lines_match_one_by_one() {
    let mut src = String::new();
    for i in 0..2000 {
        src.push_str(&format!("draw l{i} solid\nnext l{i} at {i},{i}\n"));
    }
    // Then each is extended, in the opposite order, and one is redrawn.
    for i in (0..2000).rev() {
        src.push_str(&format!("next l{i} at {i},{}\n", i + 1));
    }
    src.push_str("draw l7 dashed\nnext l7 at 1,1\nnext at 3,3\n");
    let m = model(&src);
    assert_eq!(fnv(&m), PINNED_NAMED_LINES, "{}", m.lines().count());
}

const PINNED_NAMED_LINES: u64 = 13_193_070_229_253_888_175;

#[test]
fn rad_is_radius() {
    assert_eq!(
        model("circle at 1,1 rad 0.2"),
        model("circle at 1,1 radius 0.2")
    );
    assert!(model("circle at 1,1 rad 0.2").contains("circle 1,1 r 0.2"));
}

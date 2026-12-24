//! The `LabelMath` hook: `math "…"` strings typeset by the caller (spec §3.5).

use core::cell::Cell;
use grap_svg::{
    Anchor, BuiltinMetrics, ColourRole, Diagnostic, FontRole, Item, LabelMath, Limits, Location,
    MathBox, Metrics, NoData, Options, Origin, Outcome, Output, Paint, PathOp, Point, Scene,
    Severity, Span, Stroke, render,
};

const FG: Paint = Paint::Role(ColourRole::Foreground);
const MUTED: Paint = Paint::Role(ColourRole::Muted);

/// A fake hook. Its box is the size the built-in metrics give `source` in the `Text`
/// role, and its scene is that box's outline (a path in the foreground colour) and a
/// nested group holding a muted text at the origin and a foreground circle at the end of
/// the baseline. Some sources select a fault instead:
///
/// - `nan`, `neg`, `infpt`: a box with a NaN width, a width of -1, or a point at
///   infinity;
/// - `many`: 30 circles in nested groups;
/// - a `!` in the source: an error at its byte; a `#`: an error over the byte before it;
///   a `?`: a warning at its byte, and a box;
/// - `nospan`: an error with no span; `far`: an error past the end; `noerr`: an `Err`
///   holding only a warning; `other`: an error in `Origin(1)`, not the content's;
/// - a source starting `θθ`: an error from inside the first θ's bytes to inside the
///   second's.
struct Fake {
    calls: Cell<u32>,
}

fn fake() -> Fake {
    Fake {
        calls: Cell::new(0),
    }
}

fn units(size: f64) -> f64 {
    size * 96.0 / 72.0
}

fn diag(code: &'static str, severity: Severity, start: usize, end: usize) -> Diagnostic {
    let mut d = Diagnostic::error(
        grap_svg::Code(code),
        Origin(0),
        Span {
            start: start as u32,
            end: end as u32,
        },
        "fake",
    );
    d.severity = severity;
    d
}

/// The box the fake gives `source` at `size` points: width, ascent, descent.
fn fake_box(source: &str, size: f64) -> (f64, f64, f64) {
    let m = BuiltinMetrics;
    let s = units(size);
    let f = m.font(FontRole::Text);
    (
        m.advance(FontRole::Text, source) * s,
        f.ascent * s,
        f.descent * s,
    )
}

impl LabelMath for Fake {
    fn layout(&self, source: &str, size: f64) -> Outcome<MathBox> {
        self.calls.set(self.calls.get() + 1);
        if let Some(i) = source.find('!') {
            return Err(vec![diag("eqn.fake", Severity::Error, i, i + 1)]);
        }
        if let Some(i) = source.find('#') {
            return Err(vec![diag("eqn.fake", Severity::Error, i - 1, i)]);
        }
        if source.starts_with('θ') {
            // A span from inside the first θ's two bytes to inside the second's.
            return Err(vec![diag("eqn.fake", Severity::Error, 1, 3)]);
        }
        match source {
            "other" => {
                // A span inside the content, but in another source (an eqn
                // definitions file, say).
                let mut d = diag("eqn.fake", Severity::Error, 1, 3);
                d.location = Location::Source {
                    origin: Origin(1),
                    span: Span { start: 1, end: 3 },
                };
                return Err(vec![d]);
            }
            "nospan" => {
                let mut d = diag("eqn.fake", Severity::Error, 0, 0);
                d.location = Location::Data {
                    name: None,
                    row: 0,
                    field: 0,
                };
                return Err(vec![d]);
            }
            "far" => return Err(vec![diag("eqn.fake", Severity::Error, 100, 101)]),
            "noerr" => return Err(vec![diag("eqn.fake", Severity::Warning, 0, 1)]),
            _ => {}
        }
        let (w, a, d) = fake_box(source, size);
        let p = |x, y| Point { x, y };
        let mut items = vec![
            Item::Path {
                ops: vec![
                    PathOp::Move(p(0.0, -a)),
                    PathOp::Line(p(w, -a)),
                    PathOp::Line(p(w, d)),
                    PathOp::Line(p(0.0, d)),
                    PathOp::Close,
                ],
                stroke: Some(Stroke {
                    paint: FG,
                    width: 0.5,
                    dash: Some(vec![1.0, 2.0]),
                }),
                fill: None,
            },
            Item::Group {
                class: "inner",
                items: vec![
                    Item::Text {
                        at: p(0.0, 0.0),
                        text: String::from(source),
                        role: FontRole::MathItalic,
                        size: units(size),
                        anchor: Anchor::Start,
                        paint: MUTED,
                    },
                    Item::Circle {
                        c: p(w, 0.0),
                        r: 1.0,
                        stroke: None,
                        fill: Some(FG),
                    },
                ],
            },
        ];
        let mut width = w;
        let bad_stroke = |width: f64, dash: Option<Vec<f64>>| Item::Line {
            a: p(0.0, 0.0),
            b: p(1.0, 0.0),
            stroke: Stroke {
                paint: FG,
                width,
                dash,
            },
        };
        if let Some(n) = source.strip_prefix("deep") {
            // A chain of n groups, the innermost holding a circle, built without
            // recursion.
            let mut item = Item::Circle {
                c: p(0.0, 0.0),
                r: 1.0,
                stroke: None,
                fill: Some(FG),
            };
            for _ in 0..n.parse::<u32>().unwrap() {
                item = Item::Group {
                    class: "g",
                    items: vec![item],
                };
            }
            items = vec![item];
        }
        match source {
            "negr" => items.push(Item::Circle {
                c: p(0.0, 0.0),
                r: -1.0,
                stroke: None,
                fill: Some(FG),
            }),
            "negw" => items.push(bad_stroke(-1.0, None)),
            "negdash" => items.push(bad_stroke(1.0, Some(vec![1.0, -1.0]))),
            "nodash" => items.push(bad_stroke(1.0, Some(Vec::new()))),
            "negsize" => items.push(Item::Text {
                at: p(0.0, 0.0),
                text: String::from("x"),
                role: FontRole::Text,
                size: -1.0,
                anchor: Anchor::Start,
                paint: FG,
            }),
            "empties" => {
                items = (0..1000)
                    .map(|_| Item::Group {
                        class: "e",
                        items: Vec::new(),
                    })
                    .collect();
            }
            "nan" => width = f64::NAN,
            "neg" => width = -1.0,
            "infpt" => items.push(Item::Line {
                a: p(0.0, 0.0),
                b: p(f64::INFINITY, 0.0),
                stroke: Stroke {
                    paint: FG,
                    width: 1.0,
                    dash: None,
                },
            }),
            "many" => {
                let circle = Item::Circle {
                    c: p(0.0, 0.0),
                    r: 1.0,
                    stroke: None,
                    fill: Some(FG),
                };
                items = vec![Item::Group {
                    class: "a",
                    items: vec![circle.clone(); 10]
                        .into_iter()
                        .chain([Item::Group {
                            class: "b",
                            items: vec![circle; 20],
                        }])
                        .collect(),
                }];
            }
            _ => {}
        }
        let warnings = match source.find('?') {
            Some(i) => vec![diag("eqn.fake-warning", Severity::Warning, i, i + 1)],
            None => Vec::new(),
        };
        Ok(Output {
            value: MathBox {
                scene: Scene {
                    width: 0.0,
                    height: 0.0,
                    baseline: 0.0,
                    items,
                },
                width,
                ascent: a,
                descent: d,
            },
            warnings,
        })
    }
}

fn with(hook: &Fake) -> Options<'_> {
    Options {
        label_math: Some(hook),
        ..Options::default()
    }
}

fn scene_with(source: &str, hook: &Fake) -> Scene {
    match render(source, &NoData, &with(hook)) {
        Ok(o) => o.value.scene,
        Err(d) => panic!("{source:?}: {d:?}"),
    }
}

fn scene_plain(source: &str) -> Scene {
    match render(source, &NoData, &Options::default()) {
        Ok(o) => o.value.scene,
        Err(d) => panic!("{source:?}: {d:?}"),
    }
}

fn errors_with(source: &str, hook: &Fake) -> Vec<Diagnostic> {
    match render(source, &NoData, &with(hook)) {
        Ok(o) => panic!("{source:?} should fail: {:?}", o.value.scene),
        Err(d) => d,
    }
}

fn span_of(d: &Diagnostic) -> (u32, u32) {
    match &d.location {
        Location::Source { origin, span } => {
            assert_eq!(*origin, Origin(0), "{d:?}");
            (span.start, span.end)
        }
        Location::Data { .. } => panic!("not in the source: {d:?}"),
    }
}

/// The frame's top-left corner in `scene`.
fn frame_origin(scene: &Scene) -> Point {
    let mut o = Point {
        x: f64::INFINITY,
        y: f64::INFINITY,
    };
    for i in group(scene, "frame") {
        if let Item::Line { a, b, .. } = i {
            o.x = o.x.min(a.x).min(b.x);
            o.y = o.y.min(a.y).min(b.y);
        }
    }
    o
}

fn group<'a>(scene: &'a Scene, class: &str) -> &'a [Item] {
    scene
        .items
        .iter()
        .find_map(|i| match i {
            Item::Group { class: c, items } if *c == class => Some(items.as_slice()),
            _ => None,
        })
        .unwrap_or_else(|| panic!("no {class} group in {scene:?}"))
}

/// Every item of `items`, nested ones included, depth first.
fn flatten(items: &[Item]) -> Vec<&Item> {
    let mut out = Vec::new();
    for i in items {
        out.push(i);
        if let Item::Group { items, .. } = i {
            out.extend(flatten(items));
        }
    }
    out
}

/// The math groups of `items`.
fn math_groups(items: &[Item]) -> Vec<&[Item]> {
    flatten(items)
        .into_iter()
        .filter_map(|i| match i {
            Item::Group {
                class: "math",
                items,
            } => Some(items.as_slice()),
            _ => None,
        })
        .collect()
}

/// The baseline origin of a math group: where the fake put its text, relative to `o`.
fn math_origin(items: &[Item], o: Point) -> Point {
    for i in flatten(items) {
        if let Item::Text {
            at,
            role: FontRole::MathItalic,
            ..
        } = i
        {
            return Point {
                x: at.x - o.x,
                y: at.y - o.y,
            };
        }
    }
    panic!("no fake text in {items:?}")
}

/// The first `Text`-role string in `items` with this text: its point relative to `o`,
/// and its anchor.
fn text_at(items: &[Item], text: &str, o: Point) -> (Point, Anchor) {
    for i in flatten(items) {
        if let Item::Text {
            at,
            text: t,
            anchor,
            ..
        } = i
            && t == text
        {
            let p = Point {
                x: at.x - o.x,
                y: at.y - o.y,
            };
            return (p, *anchor);
        }
    }
    panic!("no {text:?} in {items:?}")
}

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-9
}

/// Where a box of width `w` starts, for text anchored at `x` by `anchor`.
fn start_for(x: f64, anchor: Anchor, w: f64) -> f64 {
    match anchor {
        Anchor::Start => x,
        Anchor::Middle => x - w / 2.0,
        Anchor::End => x - w,
    }
}

/// `body` with and without `math` before the string `"ab"`, compared: the math box's
/// baseline origin is where the text would start for its anchor, on its baseline.
fn same_place(body: &str, group_class: &str) {
    let hook = fake();
    let frame = "frame ht 1 wid 1\ncoord x 0, 1 y 0, 1\n";
    let plain_src = format!("{frame}{}", body.replace("MATH", ""));
    let math_src = format!("{frame}{}", body.replace("MATH", "math "));
    let plain = scene_plain(&plain_src);
    let math = scene_with(&math_src, &hook);
    let (at, anchor) = text_at(group(&plain, group_class), "ab", frame_origin(&plain));
    let groups = math_groups(group(&math, group_class));
    assert_eq!(groups.len(), 1, "{math_src:?}: {math:?}");
    let got = math_origin(groups[0], frame_origin(&math));
    let (w, _, _) = fake_box("ab", 10.0);
    assert!(
        close(got.x, start_for(at.x, anchor, w)) && close(got.y, at.y),
        "{body:?}: math at {got:?}, text at {at:?} {anchor:?}"
    );
}

#[test]
fn math_box_replaces_text_box() {
    let hook = fake();
    let source = "frame ht 1 wid 1\ncoord x 0, 1 y 0, 1\nmath \"ab\" at 0.5, 0.5";
    let scene = scene_with(source, &hook);
    let o = frame_origin(&scene);
    let groups = math_groups(group(&scene, "series"));
    assert_eq!(groups.len(), 1, "{scene:?}");
    // The outline, moved: it covers the box, centred on the point, the baseline placed
    // as a text of the same ascent and descent would be.
    let (w, a, d) = fake_box("ab", 10.0);
    let Item::Path { ops, stroke, .. } = &groups[0][0] else {
        panic!("{:?}", groups[0]);
    };
    let PathOp::Move(tl) = ops[0] else { panic!() };
    let PathOp::Line(br) = ops[2] else { panic!() };
    let base = 48.0 + (a - d) / 2.0;
    assert!(close(tl.x - o.x, 48.0 - w / 2.0), "{tl:?}");
    assert!(close(tl.y - o.y, base - a), "{tl:?}");
    assert!(close(br.x - o.x, 48.0 + w / 2.0), "{br:?}");
    assert!(close(br.y - o.y, base + d), "{br:?}");
    // Every field but the coordinates is carried through.
    assert_eq!(
        stroke,
        &Some(Stroke {
            paint: FG,
            width: 0.5,
            dash: Some(vec![1.0, 2.0])
        })
    );
    let Item::Group { class, items } = &groups[0][1] else {
        panic!("{:?}", groups[0]);
    };
    assert_eq!(*class, "inner");
    assert!(
        matches!(&items[0], Item::Text { text, role: FontRole::MathItalic, anchor: Anchor::Start, paint, .. }
            if text == "ab" && *paint == MUTED),
        "{items:?}"
    );
    assert!(
        matches!(&items[1], Item::Circle { c, r, fill: Some(f), .. }
            if close(c.x - o.x, 48.0 + w / 2.0) && close(c.y - o.y, base) && *r == 1.0 && *f == FG),
        "{items:?}"
    );
    // And it is where the plain text of the same width is.
    same_place("MATH\"ab\" at 0.5, 0.5\n", "series");
}

#[test]
fn math_box_anchors() {
    for just in ["ljust", "rjust", "above", "below", ""] {
        same_place(&format!("MATH\"ab\" {just} at 0.5, 0.5\n"), "series");
    }
    // A multi-line label mixes math and plain strings; each line is placed by its box.
    same_place("MATH\"ab\" \"cd\" ljust at 0.5, 0.5\n", "series");
    same_place("\"cd\" rjust MATH\"ab\" at 0.5, 0.5\n", "series");
}

#[test]
fn math_in_label_left_and_bot() {
    same_place("label left MATH\"ab\"\n", "labels");
    same_place("label bot MATH\"ab\"\n", "labels");
    same_place("label bot \"cd\" MATH\"ab\"\n", "labels");
    same_place("ticks left at 0.5 MATH\"ab\"\n", "tick-labels");
    // The label beyond a math tick label is spaced by the box, which has no width slack:
    // it is nearer the frame than beyond the same plain text by that slack.
    let hook = fake();
    let tick = "frame ht 1 wid 1\nticks left at 0.5 MATH\"wwwwwwwwww\"\nlabel left \"L\"\n";
    let plain = scene_plain(&tick.replace("MATH", ""));
    let math = scene_with(&tick.replace("MATH", "math "), &hook);
    let (p, _) = text_at(group(&plain, "labels"), "L", frame_origin(&plain));
    let (m, _) = text_at(group(&math, "labels"), "L", frame_origin(&math));
    let (w, _, _) = fake_box("wwwwwwwwww", 10.0);
    assert!(close(m.x - p.x, 0.3 * w), "plain {p:?}, math {m:?}, w {w}");
    // The math label itself lives in the labels group, wrapped in a math group.
    let s = scene_with("label left math \"ab\" color \"red\"", &hook);
    let groups = math_groups(group(&s, "labels"));
    assert_eq!(groups.len(), 1);
    // A colour reaches the foreground items of the hook's scene, and no others.
    let red = Paint::Rgb(255, 0, 0);
    let paints: Vec<Paint> = flatten(groups[0])
        .into_iter()
        .filter_map(|i| match i {
            Item::Path {
                stroke: Some(s), ..
            } => Some(s.paint),
            Item::Text { paint, .. } => Some(*paint),
            Item::Circle { fill: Some(f), .. } => Some(*f),
            _ => None,
        })
        .collect();
    assert_eq!(paints, [red, MUTED, red]);
}

#[test]
fn hook_diagnostic_rebased() {
    let hook = fake();
    let source = "frame\nlabel bot math \"ab!c\"";
    let errs = errors_with(source, &hook);
    assert_eq!(errs.len(), 1, "{errs:?}");
    assert_eq!(errs[0].code.0, "eqn.fake");
    assert_eq!(errs[0].severity, Severity::Error);
    // The fake reports in Origin(0), the content; grap's source is Origin(0) too.
    assert!(
        matches!(
            errs[0].location,
            Location::Source {
                origin: Origin(0),
                ..
            }
        ),
        "{errs:?}"
    );
    let bang = source.find('!').unwrap() as u32;
    assert_eq!(span_of(&errs[0]), (bang, bang + 1));
    // A warning is rebased too, and the graph is drawn.
    let source = "frame\nlabel bot math \"a?\"";
    let out = render(source, &NoData, &with(&hook)).unwrap();
    let q = source.find('?').unwrap() as u32;
    assert_eq!(out.warnings.len(), 1, "{:?}", out.warnings);
    assert_eq!(out.warnings[0].code.0, "eqn.fake-warning");
    assert_eq!(out.warnings[0].severity, Severity::Warning);
    assert_eq!(span_of(&out.warnings[0]), (q, q + 1));
    // No span, or one past the content: the whole string, `math` to the quote.
    for content in ["nospan", "far"] {
        let source = format!("frame\nlabel bot math \"{content}\" ljust");
        let errs = errors_with(&source, &hook);
        let start = source.find("math").unwrap() as u32;
        let end = source.rfind('"').unwrap() as u32 + 1;
        assert_eq!(span_of(&errs[0]), (start, end), "{content}");
    }
    // An Err with no error in it gains grap.bad-math-box.
    let errs = errors_with("frame\nlabel bot math \"noerr\"", &hook);
    assert!(
        errs.iter()
            .any(|d| d.code.0 == "eqn.fake" && d.severity == Severity::Warning)
    );
    assert!(
        errs.iter()
            .any(|d| d.code.0 == "grap.bad-math-box" && span_of(d) == (16, 28))
    );
    // A string from a macro body is rebased into the body.
    let source = "define m { label bot math \"x!\" }\nframe\nm";
    let errs = errors_with(source, &hook);
    let bang = source.find('!').unwrap() as u32;
    assert_eq!(span_of(&errs[0]), (bang, bang + 1));
}

#[test]
fn hook_diagnostic_other_origin() {
    let hook = fake();
    // A span in another origin is not in the content, though it lies within its
    // length: the whole string.
    let source = "frame\nlabel bot math \"other\" ljust";
    let errs = errors_with(source, &hook);
    assert_eq!(errs.len(), 1, "{errs:?}");
    assert_eq!(errs[0].code.0, "eqn.fake");
    let start = source.find("math").unwrap() as u32;
    let end = source.rfind('"').unwrap() as u32 + 1;
    assert_eq!(span_of(&errs[0]), (start, end));
}

#[test]
fn hook_span_widened_to_char_boundaries() {
    let hook = fake();
    // The hook's span 1..3 starts inside the first θ's two bytes and ends inside the
    // second's: it widens to cover both.
    let source = "frame\nlabel bot math \"θθx\"";
    let errs = errors_with(source, &hook);
    let theta = source.find('θ').unwrap() as u32;
    assert_eq!(span_of(&errs[0]), (theta, theta + 4));
}

#[test]
fn hook_diagnostic_after_escape() {
    let hook = fake();
    // `\"` and `\\` are two source bytes for one content byte.
    for source in [
        "frame\nlabel bot math \"a\\\"!\"",
        "frame\nlabel bot math \"a\\\\!\"",
        "frame\nlabel bot math \"\\\"\\\\x\\\"!\"",
    ] {
        let errs = errors_with(source, &hook);
        let bang = source.find('!').unwrap() as u32;
        assert_eq!(span_of(&errs[0]), (bang, bang + 1), "{source}");
    }
    // A span on an escape's one content byte covers the whole escape.
    let source = "frame\nlabel bot math \"a\\\"#\"";
    let errs = errors_with(source, &hook);
    let esc = source.find("\\\"").unwrap() as u32;
    assert_eq!(span_of(&errs[0]), (esc, esc + 2));
    // A backslash before anything else is itself, one byte.
    let source = "frame\nlabel bot math \"\\a!\"";
    let errs = errors_with(source, &hook);
    let bang = source.find('!').unwrap() as u32;
    assert_eq!(span_of(&errs[0]), (bang, bang + 1));
}

#[test]
fn hook_box_not_finite() {
    let hook = fake();
    for content in [
        "nan", "neg", "infpt", "negr", "negw", "negdash", "nodash", "negsize",
    ] {
        let source = format!("frame\nlabel bot math \"{content}\" size 12");
        let errs = errors_with(&source, &hook);
        let start = source.find("math").unwrap() as u32;
        let end = source.rfind('"').unwrap() as u32 + 1;
        assert!(
            errs.iter()
                .any(|d| d.code.0 == "grap.bad-math-box" && span_of(d) == (start, end)),
            "{content}: {errs:?}"
        );
    }
}

/// The leaf items of `items`, nested ones included.
fn leaves(items: &[Item]) -> u32 {
    items
        .iter()
        .map(|i| match i {
            Item::Group { items, .. } => leaves(items),
            _ => 1,
        })
        .sum()
}

#[test]
fn hook_box_too_many_items() {
    let hook = fake();
    let opts = |max_items| Options {
        label_math: Some(&hook),
        limits: Limits {
            max_items,
            ..Limits::default()
        },
        ..Options::default()
    };
    // The plain label's leaf items are what the graph charges without the hook.
    let plain = leaves(&scene_plain("frame\nlabel bot \"x\"").items);
    // Every item of the hook's scene is charged, groups included, and 1 for the math
    // group, in place of the one text item: `many` is 2 groups and 30 circles, and
    // `empties` 1000 empty groups.
    for (content, charged) in [("many", 33), ("empties", 1001)] {
        let source = format!("frame\nlabel bot math \"{content}\"");
        let max = plain - 1 + charged;
        assert!(render(&source, &NoData, &opts(max)).is_ok(), "{content}");
        let errs = render(&source, &NoData, &opts(max - 1)).unwrap_err();
        // Located at the string whose box is too big, `math` to the closing quote.
        let whole = (
            source.find("math").unwrap() as u32,
            source.rfind('"').unwrap() as u32 + 1,
        );
        assert!(
            errs.iter()
                .any(|d| d.code.0 == "limit.items" && span_of(d) == whole),
            "{content}: {errs:?}"
        );
    }
    // Placed many times, the empty groups are charged each time.
    let source = "coord x 0, 1 y 0, 1\nfor i from 1 to 1000 do { math \"empties\" at 0.5, 0.5 }";
    let errs = render(source, &NoData, &with(&hook)).unwrap_err();
    let whole = (
        source.find("math").unwrap() as u32,
        source.rfind('"').unwrap() as u32 + 1,
    );
    assert!(
        errs.iter()
            .any(|d| d.code.0 == "limit.items" && span_of(d) == whole),
        "{errs:?}"
    );
}

#[test]
fn hook_box_too_deep() {
    let hook = fake();
    // Groups nested as deep as max_depth are taken; one more is limit.depth at the
    // string, found without recursing (a 100 000-deep chain would overflow the stack).
    let ok = format!(
        "frame\nlabel bot math \"deep{}\"",
        Limits::default().max_depth
    );
    assert_eq!(math_groups(&scene_with(&ok, &hook).items).len(), 1);
    for n in [Limits::default().max_depth + 1, 100_000] {
        let source = format!("frame\nlabel bot math \"deep{n}\"");
        let errs = errors_with(&source, &hook);
        let start = source.find("math").unwrap() as u32;
        let end = source.rfind('"').unwrap() as u32 + 1;
        assert!(
            errs.iter()
                .any(|d| d.code.0 == "limit.depth" && span_of(d) == (start, end)),
            "{n}: {errs:?}"
        );
    }
    // max_depth is capped at the ceiling.
    let opts = Options {
        label_math: Some(&hook),
        limits: Limits {
            max_depth: u32::MAX,
            ..Limits::default()
        },
        ..Options::default()
    };
    let source = format!(
        "frame\nlabel bot math \"deep{}\"",
        Limits::DEPTH_CEILING + 1
    );
    let errs = render(&source, &NoData, &opts).unwrap_err();
    assert!(errs.iter().any(|d| d.code.0 == "limit.depth"), "{errs:?}");
}

#[test]
fn math_typeset_once_per_string() {
    let hook = fake();
    let s = scene_with(
        "coord x 0, 4 y 0, 4\nfor i from 1 to 3 do { math \"ab\" at i, i }",
        &hook,
    );
    assert_eq!(hook.calls.get(), 1);
    assert_eq!(math_groups(group(&s, "series")).len(), 3);
}

#[test]
fn no_hook_falls_back() {
    let source = "frame\nlabel bot math \"p_theta\" \"(s)\"\nmath \"x\" at 1, 1";
    let none = Options {
        label_math: None,
        ..Options::default()
    };
    let a = render(source, &NoData, &none).unwrap().value;
    assert!(math_groups(&a.scene.items).is_empty());
    let texts: Vec<(&str, FontRole)> = flatten(&a.scene.items)
        .into_iter()
        .filter_map(|i| match i {
            Item::Text { text, role, .. } => Some((text.as_str(), *role)),
            _ => None,
        })
        .filter(|(t, _)| !t.chars().all(|c| c.is_ascii_digit() || c == '.'))
        .collect();
    assert_eq!(
        texts,
        [
            ("p_theta", FontRole::MathItalic),
            ("(s)", FontRole::Text),
            ("x", FontRole::MathItalic)
        ]
    );
    // A pinned place: B2's fallback centres the source text on its point, in
    // MathItalic at the base size, its baseline set by that role's ascent and descent.
    let s = render(
        "frame ht 1 wid 1\ncoord x 0, 1 y 0, 1\nmath \"x\" at 0.5, 0.25",
        &NoData,
        &none,
    )
    .unwrap()
    .value
    .scene;
    let o = frame_origin(&s);
    let f = BuiltinMetrics.font(FontRole::MathItalic);
    let size = 10.0 * 96.0 / 72.0;
    let want_y = 72.0 + (f.ascent - f.descent) / 2.0 * size;
    let found = flatten(group(&s, "series")).into_iter().any(|i| {
        matches!(i, Item::Text { at, text, role: FontRole::MathItalic, size: sz, anchor: Anchor::Middle, paint }
            if text == "x" && close(at.x - o.x, 48.0) && close(at.y - o.y, want_y)
                && close(*sz, size) && *paint == FG)
    });
    assert!(found, "{s:?}");
}

#[test]
fn data_math_still_refused() {
    let hook = fake();
    let source = "copy until \"E\" thru { plot math $1 at 1,1 }\nx\nE";
    let errs = errors_with(source, &hook);
    assert!(
        errs.iter()
            .any(|d| d.code.0 == "grap.data-in-math" && span_of(d) == (32, 34)),
        "{errs:?}"
    );
    assert_eq!(hook.calls.get(), 0);
}

/// A hook whose every answer carries a message with control characters: an `Err`, or a
/// box with a warning.
struct Noisy;

const NOISY: &str = "a\u{1b}[31mb\u{7}\u{85}\n";

impl LabelMath for Noisy {
    fn layout(&self, source: &str, _size: f64) -> Outcome<MathBox> {
        let mut d = Diagnostic::error(
            grap_svg::Code("eqn.fake"),
            Origin(0),
            Span { start: 0, end: 1 },
            "",
        );
        // Set directly: `Diagnostic::error` would have blanked the control characters.
        d.message = NOISY.to_string();
        if source == "err" {
            return Err(vec![d]);
        }
        d.severity = Severity::Warning;
        Ok(Output {
            value: MathBox {
                scene: Scene {
                    width: 0.0,
                    height: 0.0,
                    baseline: 0.0,
                    items: vec![],
                },
                width: 1.0,
                ascent: 1.0,
                descent: 0.0,
            },
            warnings: vec![d],
        })
    }
}

#[test]
fn hook_message_control_chars_cleaned() {
    // grap cleans a hook's message as figure-base's `terminal::field` does: each
    // control character becomes its picture (U+2400 to U+2421, U+FFFD for C1), one for
    // one, and the visible text is kept.
    let want = "a\u{241b}[31mb\u{2407}\u{fffd}\u{240a}";
    let opts = Options {
        label_math: Some(&Noisy),
        ..Options::default()
    };
    let errs = render("frame\nlabel bot math \"err\"", &NoData, &opts).unwrap_err();
    let warns = render("frame\nlabel bot math \"ok\"", &NoData, &opts)
        .unwrap()
        .warnings;
    for d in errs.iter().chain(&warns) {
        assert!(!d.message.chars().any(char::is_control), "{d:?}");
        assert_eq!(d.message, want);
    }
    assert_eq!((errs.len(), warns.len()), (1, 1));
}

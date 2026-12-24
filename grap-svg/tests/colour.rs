//! Colour (spec §3.3): role words, CSS colour literals, `fill`, `thickness`, and text
//! colour, with what comes from data checked by the same grammar.

use grap_svg::{
    ColourRole, DataSource, Diagnostic, Item, Location, NoData, Options, Paint, Rows, Scene,
    SvgOptions, render, render_svg,
};

fn scene(source: &str) -> Scene {
    match render(source, &NoData, &Options::default()) {
        Ok(out) => out.value.scene,
        Err(d) => panic!("{source:?}: {d:?}"),
    }
}

fn errors(source: &str, data: &dyn DataSource) -> Vec<Diagnostic> {
    match render(source, data, &Options::default()) {
        Ok(out) => panic!("{source:?} should fail: {:?}", out.value.scene),
        Err(d) => d,
    }
}

/// Every leaf item, in drawing order.
fn leaves(items: &[Item]) -> Vec<&Item> {
    let mut out = Vec::new();
    for i in items {
        match i {
            Item::Group { items, .. } => out.extend(leaves(items)),
            leaf => out.push(leaf),
        }
    }
    out
}

/// The group of `scene` with this class; the last, if there are several.
fn group<'a>(scene: &'a Scene, class: &str) -> &'a [Item] {
    scene
        .items
        .iter()
        .rev()
        .find_map(|i| match i {
            Item::Group { class: c, items } if *c == class => Some(items.as_slice()),
            _ => None,
        })
        .unwrap_or_else(|| panic!("no {class} group in {scene:?}"))
}

/// The stroke paint of the one segment `line from 0,0 to 1,1 <desc>` draws.
fn segment_paint(desc: &str) -> Paint {
    let s = scene(&format!("line from 0,0 to 1,1 {desc}"));
    match group(&s, "series") {
        [Item::Line { stroke, .. }] => stroke.paint,
        other => panic!("{desc}: {other:?}"),
    }
}

const fn rgb(r: u8, g: u8, b: u8) -> Paint {
    Paint::Rgb(r, g, b)
}

#[test]
fn colour_roles_and_literals() {
    let role = |r| Paint::Role(r);
    let mut cases = vec![
        ("fg", role(ColourRole::Foreground)),
        ("muted", role(ColourRole::Muted)),
        ("grid", role(ColourRole::Grid)),
        ("\"red\"", rgb(0xff, 0, 0)),
        ("\"RebeccaPurple\"", rgb(0x66, 0x33, 0x99)),
        ("\"#abc\"", rgb(0xaa, 0xbb, 0xcc)),
        ("\"#a1B2c3\"", rgb(0xa1, 0xb2, 0xc3)),
    ];
    let words: Vec<String> = (1..=8).map(|n| format!("series{n}")).collect();
    for (n, w) in words.iter().enumerate() {
        cases.push((w.as_str(), role(ColourRole::Series(n as u8))));
    }
    for (c, want) in cases {
        assert_eq!(segment_paint(&format!("color {c}")), want, "color {c}");
        assert_eq!(segment_paint(&format!("colour {c}")), want, "colour {c}");
    }
    // Without a colour the segment keeps today's foreground.
    assert_eq!(segment_paint("dashed"), role(ColourRole::Foreground));
    // In themeable SVG a role is a class, and a literal a fixed colour.
    let svg = render_svg(
        "line from 0,0 to 1,1 color series3\nline from 0,1 to 1,0 color \"red\"",
        &NoData,
        &SvgOptions::default(),
    )
    .unwrap()
    .value;
    assert!(svg.contains("class=\"stroke-series3\""), "{svg}");
    assert!(svg.contains("stroke=\"#ff0000\""), "{svg}");
}

#[test]
fn bad_colours() {
    for (c, start) in [
        ("\"#abcd\"", 27),
        ("\"rgb(1,2,3)\"", 27),
        ("\"red;x\"", 27),
        ("\"\"", 27),
        ("\"url(#a)\"", 27),
        ("series9", 27),
        ("\"fg\"", 27),
        ("red", 27),
    ] {
        let source = format!("line from 0,0 to 1,1 color {c}");
        let d = errors(&source, &NoData);
        let want = Location::Source {
            origin: grap_svg::Origin(0),
            span: grap_svg::Span {
                start,
                end: start + c.len() as u32,
            },
        };
        assert_eq!(
            d.last().unwrap().code.0,
            "grap.bad-colour",
            "{source}: {d:?}"
        );
        assert_eq!(d.last().unwrap().location, want, "{source}: {d:?}");
    }
    // On text too, and on a fill.
    let d = errors("\"a\" color \"nope\" at 1,1", &NoData);
    assert_eq!(d.last().unwrap().code.0, "grap.bad-colour");
    let d = errors("circle at 1,1 fill series0", &NoData);
    assert_eq!(d.last().unwrap().code.0, "grap.bad-colour");
    // fill is for circles (and bars).
    let d = errors("line from 0,0 to 1,1 fill \"red\"", &NoData);
    assert_eq!(d.last().unwrap().code.0, "grap.syntax");
}

/// Rows of three fields, one row per entry.
struct Table(&'static [[&'static str; 3]]);

impl Rows for Table {
    fn len(&self) -> u32 {
        self.0.len() as u32
    }
    fn width(&self, row: u32) -> u32 {
        if (row as usize) < self.0.len() { 3 } else { 0 }
    }
    fn field(&self, row: u32, col: u32) -> &str {
        self.0
            .get(row as usize)
            .and_then(|r| r.get(col as usize))
            .copied()
            .unwrap_or("")
    }
}

impl DataSource for Table {
    fn default(&self) -> Option<&dyn Rows> {
        Some(self)
    }
}

#[test]
fn data_colour_is_checked_by_the_grammar() {
    // Review Focus 1: a colour cell is a value, checked by the colour grammar, and a
    // bad one is reported at its field with nothing drawn.
    let program = "copy thru { next at $1, $2 color \"$3\" }";
    let bad = Table(&[["1", "2", "red"], ["2", "3", "red;stroke:url(x)"]]);
    let d = errors(program, &bad);
    let last = d.last().unwrap();
    assert_eq!(last.code.0, "grap.bad-colour", "{d:?}");
    assert_eq!(
        last.location,
        Location::Data {
            name: None,
            row: 1,
            field: 2
        }
    );
    assert!(!last.message.contains("url"), "{}", last.message);
    let svg = grap_svg::render_svg(program, &bad, &SvgOptions::default());
    assert!(svg.is_err());
    // The same cells unquoted, and a role word from data, which is not a role.
    for program in [
        "copy thru { next at $1, $2 color $3 }",
        "copy thru { circle at $1, $2 fill $3 }",
    ] {
        let d = errors(program, &bad);
        assert_eq!(d.last().unwrap().code.0, "grap.bad-colour", "{program}");
        assert_eq!(
            d.last().unwrap().location,
            Location::Data {
                name: None,
                row: 1,
                field: 2
            },
            "{program}"
        );
    }
    let d = errors(program, &Table(&[["1", "2", "fg"]]));
    assert_eq!(d.last().unwrap().code.0, "grap.bad-colour");
    // Good cells colour the pieces.
    let good = Table(&[["1", "2", "red"], ["2", "3", "#00f"], ["3", "1", "Teal"]]);
    let out = render(program, &good, &Options::default())
        .unwrap()
        .value
        .scene;
    let paints: Vec<Paint> = leaves(&out.items)
        .into_iter()
        .filter_map(|i| match i {
            Item::Path {
                stroke: Some(s), ..
            } => Some(s.paint),
            _ => None,
        })
        .collect();
    // The first point has no step before it, so its colour draws nothing.
    assert_eq!(paints, [rgb(0, 0, 0xff), rgb(0, 0x80, 0x80)], "{out:?}");
    // A shade from data is a number.
    let shade = Table(&[["1", "2", "0.25"]]);
    let out = render(
        "copy thru { circle at $1, $2 fill $3 }",
        &shade,
        &Options::default(),
    )
    .unwrap()
    .value
    .scene;
    assert!(
        leaves(&out.items)
            .iter()
            .any(|i| matches!(i, Item::Circle { fill: Some(p), .. } if *p == rgb(191, 191, 191))),
        "{out:?}"
    );
}

/// The fill of the one circle `source` draws.
fn circle_fill(source: &str) -> Option<Paint> {
    let s = scene(source);
    match group(&s, "series") {
        [Item::Circle { fill, .. }] => *fill,
        other => panic!("{source}: {other:?}"),
    }
}

#[test]
fn fill_number_is_grey() {
    assert_eq!(
        circle_fill("circle at 1,1 fill 0.25"),
        Some(rgb(191, 191, 191))
    );
    assert_eq!(
        circle_fill("circle at 1,1 fillcolor 0"),
        Some(rgb(255, 255, 255))
    );
    assert_eq!(circle_fill("circle at 1,1 fill 1"), Some(rgb(0, 0, 0)));
    assert_eq!(
        circle_fill("circle at 1,1 fill 0.5"),
        Some(rgb(128, 128, 128))
    );
    assert_eq!(
        circle_fill("k = 0.25\ncircle at 1,1 fill (k)"),
        Some(rgb(191, 191, 191))
    );
    assert_eq!(
        circle_fill("circle at 1,1 fill series2"),
        Some(Paint::Role(ColourRole::Series(1)))
    );
    assert_eq!(
        circle_fill("circle at 1,1 fill \"navy\""),
        Some(rgb(0, 0, 0x80))
    );
    assert_eq!(circle_fill("circle at 1,1"), None);
    // An invisible circle with a fill is the fill alone.
    let s = scene("circle at 1,1 invis fill 0.5 radius 0.1");
    assert!(
        matches!(
            group(&s, "series"),
            [Item::Circle {
                stroke: None,
                fill: Some(_),
                ..
            }]
        ),
        "{s:?}"
    );
    for bad in ["circle at 1,1 fill 1.5", "circle at 1,1 fill -0.1"] {
        let d = errors(bad, &NoData);
        assert_eq!(d.last().unwrap().code.0, "grap.bad-colour", "{bad}");
    }
}

#[test]
fn fill_variable_says_parenthesise() {
    // A bare word after `fill` is a role, so a variable is refused, and the message
    // says how to write a shade from one.
    for bad in [
        "k = 0.25\ncircle at 1,1 fill k",
        "k = 0.25\ncircle at 1,1 fillcolor k",
        "k = 0.25\nbar up 3 ht 2 fill k",
    ] {
        let d = errors(bad, &NoData);
        let last = d.last().unwrap();
        assert_eq!(last.code.0, "grap.bad-colour", "{bad}");
        assert!(
            last.message
                .contains("a shade from a variable is written `fill (k)`"),
            "{bad}: {}",
            last.message
        );
    }
    // After `color`, where no shade is possible, the message does not say it.
    let d = errors("line from 0,0 to 1,1 color k", &NoData);
    assert!(!d.last().unwrap().message.contains("shade"), "{d:?}");
}

#[test]
fn thickness_in_points() {
    let s = scene("line from 0,0 to 1,1 thickness 1.5");
    let [Item::Line { stroke, .. }] = group(&s, "series") else {
        panic!("{s:?}")
    };
    assert_eq!(stroke.width, 2.0);
    // With the style, in any order, and on the frame and a line.
    let s = scene("frame thickness 3 dashed\ndraw solid color \"red\" thickness 0.75\n1 1\n2 2");
    let [Item::Line { stroke, .. }, ..] = group(&s, "frame") else {
        panic!("{s:?}")
    };
    assert_eq!(stroke.width, 4.0);
    assert!(stroke.dash.is_some());
    let path = leaves(&s.items)
        .into_iter()
        .find_map(|i| match i {
            Item::Path {
                stroke: Some(s), ..
            } => Some(s.clone()),
            _ => None,
        })
        .unwrap();
    assert_eq!((path.width, path.paint), (1.0, rgb(0xff, 0, 0)));
    // A thick dotted line has dots as long as it is wide.
    let s = scene("line from 0,0 to 1,1 dotted 0.1 thickness 3");
    let [Item::Line { stroke, .. }] = group(&s, "series") else {
        panic!("{s:?}")
    };
    let dash = stroke.dash.clone().unwrap();
    assert!(dash[0] == 4.0 && (dash[1] - 9.6).abs() < 1e-9, "{dash:?}");
    for bad in [
        "line from 0,0 to 1,1 thickness 0",
        "line from 0,0 to 1,1 thickness -1",
    ] {
        let d = errors(bad, &NoData);
        assert_eq!(d.last().unwrap().code.0, "grap.bad-size", "{bad}");
    }
    let d = errors("line from 0,0 to 1,1 thickness 1/0", &NoData);
    assert_eq!(d.last().unwrap().code.0, "grap.divide-by-zero");
}

#[test]
fn text_colour() {
    let s = scene("label left \"y\" color series2\nlabel bot \"x\"");
    let texts: Vec<(String, Paint)> = group(&s, "labels")
        .iter()
        .filter_map(|i| match i {
            Item::Text { text, paint, .. } => Some((text.clone(), *paint)),
            _ => None,
        })
        .collect();
    assert!(texts.contains(&("y".into(), Paint::Role(ColourRole::Series(1)))));
    assert!(texts.contains(&("x".into(), Paint::Role(ColourRole::Foreground))));
    // A plotted string, a tick label and a marker.
    let s = scene(
        "\"p\" color \"green\" at 1,1\nticks bot at 1 \"one\" colour muted\n\
         draw solid \"m\" color \"#123\"\nnext at 2,2",
    );
    let all: Vec<(String, Paint)> = leaves(&s.items)
        .into_iter()
        .filter_map(|i| match i {
            Item::Text { text, paint, .. } => Some((text.clone(), *paint)),
            _ => None,
        })
        .collect();
    for want in [
        ("p", rgb(0, 0x80, 0)),
        ("one", Paint::Role(ColourRole::Muted)),
        ("m", rgb(0x11, 0x22, 0x33)),
    ] {
        assert!(
            all.contains(&(want.0.into(), want.1)),
            "{want:?} in {all:?}"
        );
    }
    let svg = render_svg(
        "\"p\" color series2 at 1,1",
        &NoData,
        &SvgOptions::default(),
    )
    .unwrap()
    .value;
    assert!(svg.contains("class=\"fill-series2\">p</text>"), "{svg}");
}

#[test]
fn line_colour_reaches_arrowheads_and_pieces() {
    // A `next` with only a colour draws its step solid, in the line's style otherwise.
    let s = scene(
        "next at 1,1\nnext at 2,2 color series4\ndraw d dashed\nnext d at 1,2\nnext d at 2,1 color \"red\"",
    );
    let strokes: Vec<(Paint, bool)> = leaves(&s.items)
        .into_iter()
        .filter_map(|i| match i {
            Item::Path {
                stroke: Some(st), ..
            } => Some((st.paint, st.dash.is_some())),
            _ => None,
        })
        .collect();
    assert_eq!(
        strokes,
        [
            (Paint::Role(ColourRole::Series(3)), false),
            (rgb(0xff, 0, 0), true)
        ],
        "{s:?}"
    );
    let s = scene("arrow from 0,0 to 1,1 color \"red\"");
    assert!(
        leaves(&s.items)
            .iter()
            .any(|i| matches!(i, Item::Path { fill: Some(p), .. } if *p == rgb(0xff, 0, 0))),
        "{s:?}"
    );
}

#[test]
fn draw_colour_without_style_is_solid() {
    // A colour or thickness with no style word over a new (invisible) line draws it
    // solid; a style word still wins.
    let strokes = |source: &str| -> Vec<(Paint, f64, bool)> {
        leaves(&scene(source).items)
            .into_iter()
            .filter_map(|i| match i {
                Item::Path {
                    stroke: Some(st), ..
                } => Some((st.paint, st.width, st.dash.is_some())),
                _ => None,
            })
            .collect()
    };
    assert_eq!(
        strokes("draw color \"red\"\nnext at 1,1\nnext at 2,2"),
        [(rgb(0xff, 0, 0), 1.0, false)]
    );
    assert_eq!(
        strokes("draw color series1\nnext at 1,1\nnext at 2,2"),
        [(Paint::Role(ColourRole::Series(0)), 1.0, false)]
    );
    assert_eq!(
        strokes("draw thickness 3\nnext at 1,1\nnext at 2,2"),
        [(Paint::Role(ColourRole::Foreground), 4.0, false)]
    );
    assert_eq!(
        strokes("draw dashed\ndraw color \"red\"\nnext at 1,1\nnext at 2,2"),
        [(rgb(0xff, 0, 0), 1.0, true)]
    );
    assert!(strokes("draw invis color \"red\"\nnext at 1,1\nnext at 2,2").is_empty());
    assert!(strokes("draw\nnext at 1,1\nnext at 2,2").is_empty());
}

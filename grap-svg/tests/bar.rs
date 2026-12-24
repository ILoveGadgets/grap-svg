//! `bar`: both forms, defaults, styles, clipping, auto ranges, log axes and charging.

use grap_svg::{
    Diagnostic, Graph, Item, Limits, NoData, Options, Paint, PathOp, Point, model_debug, render,
};

fn model(source: &str) -> String {
    model_debug(source, &NoData).unwrap_or_else(|d| panic!("{source:?}: {d:?}"))
}

fn bars(source: &str) -> Vec<String> {
    model(source)
        .lines()
        .filter(|l| l.starts_with("bar "))
        .map(String::from)
        .collect()
}

fn errors(source: &str) -> Vec<Diagnostic> {
    match render(source, &NoData, &Options::default()) {
        Ok(_) => panic!("{source:?} should fail"),
        Err(d) => d,
    }
}

fn graph(source: &str) -> Graph {
    render(source, &NoData, &Options::default())
        .unwrap_or_else(|d| panic!("{source:?}: {d:?}"))
        .value
}

type PathInfo = (Vec<Point>, bool, Option<Paint>);

/// Every path in the groups of the scene, with whether it is stroked, and its fill.
fn paths(items: &[Item], out: &mut Vec<PathInfo>) {
    for i in items {
        match i {
            Item::Group { items, .. } => paths(items, out),
            Item::Path { ops, stroke, fill } => {
                let pts = ops
                    .iter()
                    .filter_map(|o| match o {
                        PathOp::Move(p) | PathOp::Line(p) => Some(*p),
                        _ => None,
                    })
                    .collect();
                out.push((pts, stroke.is_some(), *fill));
            }
            _ => {}
        }
    }
}

fn all_paths(source: &str) -> Vec<PathInfo> {
    let mut out = Vec::new();
    paths(&graph(source).scene.items, &mut out);
    out
}

/// A frame 96 units square over 0..10 on both axes.
const FRAME: &str = "frame ht 1 wid 1\ncoord x 0, 10 y 0, 10\n";

/// The frame's box in scene units: (left, top, right, bottom).
fn frame_box(g: &Graph) -> (f64, f64, f64, f64) {
    fn lines(items: &[Item], out: &mut Vec<(f64, f64)>) {
        for i in items {
            if let Item::Group { class, items } = i {
                if *class == "frame" {
                    for i in items {
                        if let Item::Line { a, b, .. } = i {
                            out.push((a.x, a.y));
                            out.push((b.x, b.y));
                        }
                    }
                } else {
                    lines(items, out);
                }
            }
        }
    }
    let mut pts = Vec::new();
    lines(&g.scene.items, &mut pts);
    let xs = || pts.iter().map(|p| p.0);
    let ys = || pts.iter().map(|p| p.1);
    (
        xs().fold(f64::MAX, f64::min),
        ys().fold(f64::MAX, f64::min),
        xs().fold(f64::MIN, f64::max),
        ys().fold(f64::MIN, f64::max),
    )
}

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-6
}

#[test]
fn bar_up_corners() {
    // Faber's example: the width is 1 and the base 0.
    assert_eq!(bars("bar up 3 ht 2"), ["bar 2.5,0 3.5,2 solid"]);
    assert_eq!(
        bars("bar up 3 ht 2 wid 0.5 base 1"),
        ["bar 2.75,1 3.25,3 solid"]
    );
}

#[test]
fn bar_right_corners() {
    assert_eq!(bars("bar right 3 ht 2"), ["bar 0,2.5 2,3.5 solid"]);
    assert_eq!(
        bars("bar right 3 ht 2 wid 2 base -1"),
        ["bar -1,2 1,4 solid"]
    );
}

#[test]
fn bar_box_form() {
    assert_eq!(bars("bar 1, 2, 3, 5"), ["bar 1,2 3,5 solid"]);
    assert_eq!(
        bars("coord c x 0, 1 y 0, 1\nbar c 1, 2, c 3, 5 dashed"),
        ["bar #1:1,2 #1:3,5 dashed"]
    );
    assert_eq!(
        bars("coord c x 0, 1 y 0, 1\nbar up c 3 ht 2"),
        ["bar #1:2.5,0 #1:3.5,2 solid"]
    );
}

#[test]
fn bar_fill_and_style() {
    let m = bars("bar up 3 ht 2 fill series2 color series3 thickness 2 dashed");
    assert_eq!(m.len(), 1);
    assert!(
        m[0].contains("dashed color series3 width 2.6666"),
        "{}",
        m[0]
    );
    assert!(m[0].ends_with(" fill series2"), "{}", m[0]);
    let p = all_paths(&format!("{FRAME}bar up 3 ht 2 fill 0.5 invis"));
    assert_eq!(p.len(), 1);
    assert!(!p[0].1, "invisible stroke");
    assert!(p[0].2.is_some());
    // Invisible and unfilled draws nothing.
    assert!(all_paths(&format!("{FRAME}bar up 3 ht 2 invis")).is_empty());
    // A default bar is stroked and unfilled.
    let p = all_paths(&format!("{FRAME}bar up 3 ht 2"));
    assert!(p[0].1 && p[0].2.is_none());
    assert_eq!(p[0].0.len(), 4);
}

#[test]
fn bar_clipped_to_frame() {
    let src = format!("{FRAME}bar 4, 2, 12, 5");
    let g = graph(&src);
    let (l, t, r, b) = frame_box(&g);
    let p = all_paths(&src);
    let pts = &p[0].0;
    assert!(close(pts[0].x, l + 0.4 * (r - l)), "{pts:?}");
    assert!(close(pts[1].x, r), "clipped at the right edge: {pts:?}");
    assert!(close(pts[0].y, b - 0.2 * (b - t)));
    assert!(close(pts[2].y, b - 0.5 * (b - t)));
    // Wholly outside: dropped.
    assert!(all_paths(&format!("{FRAME}bar 11, 2, 12, 5")).is_empty());
    assert!(all_paths(&format!("{FRAME}bar 1, -5, 2, -1")).is_empty());
    // One across the whole frame is the frame's rectangle.
    let p = all_paths(&format!("{FRAME}bar -3, -3, 13, 13"));
    assert_eq!(p[0].0.len(), 4);
    assert!(close(p[0].0[0].x, l) && close(p[0].0[2].x, r) && close(p[0].0[0].y, b));
}

#[test]
fn bar_counts_in_auto_range() {
    // Both corners count, the base too: the frame holds the whole bar, so it is not
    // clipped, and the range reaches past 0 and 3 and past 4 and 6.
    let g = graph("bar up 5 ht 3 wid 2");
    let (l, t, r, b) = frame_box(&g);
    let mut p = Vec::new();
    paths(&g.scene.items, &mut p);
    assert_eq!(p.len(), 1);
    let pts = &p[0].0;
    for q in pts {
        assert!(q.x > l && q.x < r, "{pts:?} in {l} {r}");
        assert!(q.y >= t - 1e-6 && q.y <= b + 1e-6);
    }
    // The base is a corner: a bar from 2 to 5 on y gives a range that holds both.
    let g = graph("bar up 5 ht 3 base 2");
    let (_, t, _, b) = frame_box(&g);
    let mut p = Vec::new();
    paths(&g.scene.items, &mut p);
    assert!(p[0].0.iter().all(|q| q.y >= t - 1e-6 && q.y <= b + 1e-6));
}

#[test]
fn bar_degenerate_and_log() {
    // Height 0: the path of a line, no error.
    let p = all_paths(&format!("{FRAME}bar up 5 ht 0"));
    assert_eq!(p.len(), 1);
    assert!(close(p[0].0[0].y, p[0].0[2].y));
    // Width above 0.
    let d = errors("bar up 3 wid 0 ht 1");
    assert_eq!(d[0].code.0, "grap.bad-size");
    // Log axis: a corner at or below 0 is located at the statement (at the data
    // field, when the offset or the height came from data).
    let src = "coord x 1, 10 y 1, 10 log x\nbar up 0.5 ht 2";
    let d = errors(src);
    assert_eq!(d[0].code.0, "grap.log-nonpositive", "{d:?}");
    let loc = format!("{:?}", d[0].location);
    assert!(loc.contains("start: 28, end: 43"), "{loc}");
    // And on y, a base of 0.
    let d = errors("coord x 1, 10 y 1, 10 log y\nbar up 3 ht 2");
    assert_eq!(d[0].code.0, "grap.log-nonpositive", "{d:?}");
    // A positive bar on a log axis is fine.
    graph("coord x 1, 10 y 1, 10 log y\nbar up 3 ht 2 base 1");
}

#[test]
fn bar_charges_items() {
    // The program without bars fits in `base` items; two bars push it over a limit of
    // base + 1, and only the second does.
    let items = |src: &str, max: u32| {
        let opts = Options {
            limits: Limits {
                max_items: max,
                ..Limits::default()
            },
            ..Options::default()
        };
        render(src, &NoData, &opts)
    };
    let plain = "frame ht 1 wid 1\ncoord x 0, 10 y 0, 10\n";
    let base = (1..200u32)
        .find(|&m| items(plain, m).is_ok())
        .expect("a limit that fits");
    assert!(items(&format!("{plain}bar up 1 ht 1\n"), base + 1).is_ok());
    let two = format!("{plain}bar up 1 ht 1\nbar up 3 ht 1\n");
    let errs = items(&two, base + 1).unwrap_err();
    assert_eq!(errs[0].code.0, "limit.items", "{errs:?}");
    // `limit.items` is located at 0..0 of the main source (render.rs documents it).
    assert_eq!(
        errs[0].location,
        grap_svg::Location::Source {
            origin: grap_svg::Origin(0),
            span: grap_svg::Span { start: 0, end: 0 }
        }
    );
    assert!(items(&two, base + 2).is_ok());
}

#[test]
fn bar_needs_a_height() {
    let d = errors("bar up 3");
    assert_eq!(d[0].code.0, "grap.syntax");
    let d = errors("bar 1, 2");
    assert_eq!(d[0].code.0, "grap.syntax");
}

struct Rows1(grap_svg::TextRows);

impl grap_svg::DataSource for Rows1 {
    fn default(&self) -> Option<&dyn grap_svg::Rows> {
        Some(&self.0)
    }

    fn named(&self, _: &str) -> Option<&dyn grap_svg::Rows> {
        None
    }
}

#[test]
fn bar_log_error_is_located_at_the_data_field() {
    let data = Rows1(grap_svg::TextRows::from_whitespace("3 1\n4 0\n"));
    let src = "coord x 1, 10 y 1, 10 log y\ncopy thru { bar up $1 ht 1 base $2 }";
    let d = render(src, &data, &Options::default()).unwrap_err();
    assert_eq!(d[0].code.0, "grap.log-nonpositive", "{d:?}");
    assert_eq!(
        d[0].location,
        grap_svg::Location::Data {
            name: None,
            row: 1,
            field: 1
        }
    );
}

#[test]
fn bar_negative_height() {
    assert_eq!(bars("bar up 3 ht -2"), ["bar 2.5,0 3.5,-2 solid"]);
    // Wholly below the frame's range: dropped.
    assert!(all_paths(&format!("{FRAME}bar up 3 ht -2 base -1")).is_empty());
    let p = all_paths("coord x 0, 10 y -5, 5\nbar up 3 ht -2");
    assert_eq!(p.len(), 1);
    assert!(p[0].0[2].y > p[0].0[0].y, "grows downward: {:?}", p[0].0);
}

#[test]
fn bar_auto_range_includes_base_and_margin() {
    // All-positive bars, no coord: the y range starts below 0 by the margin rule.
    let g = graph("bar up 1 ht 4\nbar up 2 ht 8");
    let low = grap_svg::layout_probe::auto_range(0.0, 8.0, false).unwrap();
    let mut p = Vec::new();
    paths(&g.scene.items, &mut p);
    let (_, t, _, b) = frame_box(&g);
    // The base (y = 0) sits at fraction (0 - lo) / (hi - lo) up the frame.
    let frac = (0.0 - low.0) / (low.1 - low.0);
    let base_y = p[0].0[0].y;
    assert!(
        close(base_y, b - frac * (b - t)),
        "{base_y} vs {frac} in {t}..{b}"
    );
    assert!(low.0 < 0.0, "{low:?}");
}

#[test]
fn bars_drawn_beneath_everything_in_program_order() {
    // Every group's leaf items in drawing order, as "bar" for a filled path.
    let kinds = |src: &str| -> Vec<String> {
        fn walk(items: &[Item], out: &mut Vec<String>) {
            for i in items {
                match i {
                    Item::Group { class, items } if *class == "series" => walk(items, out),
                    Item::Path {
                        fill: Some(Paint::Role(_)),
                        ..
                    } => out.push("bar".into()),
                    Item::Path { .. } => out.push("line".into()),
                    Item::Circle { .. } => out.push("circle".into()),
                    Item::Line { .. } => out.push("segment".into()),
                    _ => {}
                }
            }
        }
        let mut out = Vec::new();
        walk(&graph(src).scene.items, &mut out);
        out
    };
    let a = kinds(&format!(
        "{FRAME}circle at 1, 1 radius 0.1\nbar up 5 ht 3 fill series2\nline from 0,0 to 9,9\nbar up 7 ht 3 fill series3\n"
    ));
    assert_eq!(a, ["bar", "bar", "circle", "segment"], "{a:?}");
    let b = kinds(&format!(
        "{FRAME}draw solid\n0 1\n5 6\nbar up 5 ht 3 fill series2\n"
    ));
    assert_eq!(b, ["bar", "line"], "{b:?}");
    // Their own source order: the second bar is the later item.
    let p = all_paths(&format!(
        "{FRAME}bar up 7 ht 3 fill series3\nbar up 2 ht 3 fill series2\n"
    ));
    assert!(p[0].0[0].x > p[1].0[0].x, "{p:?}");
}

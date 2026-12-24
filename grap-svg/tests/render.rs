//! Layout and the scene: the frame, ticks, marks, labels and the public entry points.

use grap_svg::layout_probe::{auto_range, log_ticks, tick_label};
use grap_svg::{
    Anchor, Diagnostic, Graph, Item, Limits, Location, NoData, Options, Paint, PathOp, Scene,
    Severity, SvgOptions, render, render_svg, render_svg_with,
};

/// The graph of `source` with no data, under the default options.
fn graph(source: &str) -> (Graph, Vec<Diagnostic>) {
    match render(source, &NoData, &Options::default()) {
        Ok(out) => (out.value, out.warnings),
        Err(d) => panic!("{source:?}: {d:?}"),
    }
}

/// The errors of `source`.
fn errors(source: &str) -> Vec<Diagnostic> {
    match render(source, &NoData, &Options::default()) {
        Ok(out) => panic!("{source:?} should fail: {:?}", out.value.scene),
        Err(d) => d,
    }
}

/// Every top-level group of `scene` with this class, in order.
fn groups<'a>(scene: &'a Scene, class: &str) -> Vec<&'a [Item]> {
    scene
        .items
        .iter()
        .filter_map(|i| match i {
            Item::Group { class: c, items } if *c == class => Some(items.as_slice()),
            _ => None,
        })
        .collect()
}

/// The one group of `scene` with this class.
fn group<'a>(scene: &'a Scene, class: &str) -> &'a [Item] {
    let all = groups(scene, class);
    assert_eq!(all.len(), 1, "one {class} group in {scene:?}");
    all[0]
}

fn lines(items: &[Item]) -> Vec<(f64, f64, f64, f64)> {
    items
        .iter()
        .filter_map(|i| match i {
            Item::Line { a, b, .. } => Some((a.x, a.y, b.x, b.y)),
            _ => None,
        })
        .collect()
}

fn texts(items: &[Item]) -> Vec<(String, f64, f64, Anchor)> {
    items
        .iter()
        .filter_map(|i| match i {
            Item::Text {
                text, at, anchor, ..
            } => Some((text.clone(), at.x, at.y, *anchor)),
            _ => None,
        })
        .collect()
}

/// The left, top, right and bottom of the frame.
fn frame_box(scene: &Scene) -> (f64, f64, f64, f64) {
    let l = lines(group(scene, "frame"));
    let xs = l.iter().flat_map(|l| [l.0, l.2]);
    let ys = l.iter().flat_map(|l| [l.1, l.3]);
    (
        xs.clone().fold(f64::INFINITY, f64::min),
        ys.clone().fold(f64::INFINITY, f64::min),
        xs.fold(f64::NEG_INFINITY, f64::max),
        ys.fold(f64::NEG_INFINITY, f64::max),
    )
}

fn has_code(all: &[Diagnostic], code: &str, start: u32, end: u32) -> bool {
    all.iter().any(|d| {
        d.code.0 == code
            && matches!(&d.location, Location::Source { span, .. }
                if (span.start, span.end) == (start, end))
    })
}

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-9
}

#[test]
fn empty_frame() {
    let (g, warnings) = graph("frame ht 1 wid 1");
    assert!(warnings.is_empty(), "{warnings:?}");
    let frame = lines(group(&g.scene, "frame"));
    assert_eq!(frame.len(), 4);
    let (l, t, r, b) = frame_box(&g.scene);
    assert!(close(r - l, 96.0) && close(b - t, 96.0), "{frame:?}");
    for (x0, y0, x1, y1) in &frame {
        assert!(x0 == x1 || y0 == y1, "a side is straight");
    }
    // On a frame 1 in wide, "0.2", "0.4" … would run together along x, so the bottom
    // steps by 0.5; the left keeps 0.2.
    let ticks = lines(group(&g.scene, "ticks"));
    assert_eq!(ticks.len(), 9, "{ticks:?}");
    let bottom = ticks.iter().filter(|t| t.0 == t.2).count();
    let left = ticks.iter().filter(|t| t.1 == t.3).count();
    assert_eq!((bottom, left), (3, 6));
    for t in &ticks {
        assert!(close((t.2 - t.0).abs() + (t.3 - t.1).abs(), 12.0), "{t:?}");
    }
    let labels: Vec<String> = texts(group(&g.scene, "tick-labels"))
        .into_iter()
        .map(|t| t.0)
        .collect();
    assert_eq!(labels.len(), 9, "{labels:?}");
    for (want, n) in [
        ("0", 2),
        ("0.2", 1),
        ("0.4", 1),
        ("0.5", 1),
        ("0.6", 1),
        ("0.8", 1),
        ("1", 2),
    ] {
        assert_eq!(
            labels.iter().filter(|l| *l == want).count(),
            n,
            "{labels:?}"
        );
    }
    assert_eq!(g.scene.width, g.width);
    assert_eq!(g.scene.height, g.height);
    assert_eq!(g.scene.baseline, g.height);
    assert!(!g.used_default_data);
}

#[test]
fn points_mapped() {
    let (g, _) = graph("frame ht 2 wid 3\n1 2\n3 4");
    let series = group(&g.scene, "series");
    let circles: Vec<(f64, f64)> = series
        .iter()
        .filter_map(|i| match i {
            Item::Circle {
                c, fill: Some(_), ..
            } => Some((c.x, c.y)),
            _ => None,
        })
        .collect();
    assert_eq!(circles.len(), 2, "{series:?}");
    let (left, _, _, bottom) = frame_box(&g.scene);
    let (xlo, xhi) = auto_range(1.0, 3.0, false).unwrap();
    let (ylo, yhi) = auto_range(2.0, 4.0, false).unwrap();
    for (&(x, y), (dx, dy)) in circles.iter().zip([(1.0, 2.0), (3.0, 4.0)]) {
        assert!(close(x, left + (dx - xlo) / (xhi - xlo) * 288.0), "{x}");
        assert!(close(y, bottom - (dy - ylo) / (yhi - ylo) * 192.0), "{y}");
    }
}

#[test]
fn log_axis() {
    let (g, _) = graph("coord log x\n1 1\n100 2");
    let (_, _, _, bottom) = frame_box(&g.scene);
    let (lo, hi) = auto_range(1.0, 100.0, true).unwrap();
    let want: Vec<String> = log_ticks(lo, hi)
        .iter()
        .map(|&v| tick_label("%g", v).unwrap())
        .collect();
    assert_eq!(want, ["1", "10", "100"]);
    let below: Vec<String> = texts(group(&g.scene, "tick-labels"))
        .into_iter()
        .filter(|t| t.2 > bottom)
        .map(|t| t.0)
        .collect();
    assert_eq!(below, want);
    let mut xs: Vec<f64> = lines(group(&g.scene, "ticks"))
        .into_iter()
        .filter(|t| t.0 == t.2)
        .map(|t| t.0)
        .collect();
    xs.sort_by(f64::total_cmp);
    assert_eq!(xs.len(), 3);
    let centres: Vec<f64> = group(&g.scene, "series")
        .iter()
        .filter_map(|i| match i {
            Item::Circle { c, .. } => Some(c.x),
            _ => None,
        })
        .collect();
    assert!(
        close(xs[1], (centres[0] + centres[1]) / 2.0),
        "{xs:?} {centres:?}"
    );
}

#[test]
fn log_nonpositive() {
    let found = errors("coord log y\n1 0");
    assert!(
        has_code(&found, "grap.log-nonpositive", 14, 15),
        "{found:?}"
    );
}

#[test]
fn clipped_text() {
    let (g, warnings) = graph("coord x 0,1 y 0,1\n\"a\" at 2, 2");
    assert!(
        warnings
            .iter()
            .any(|d| d.code.0 == "grap.clipped-text" && d.severity == Severity::Warning),
        "{warnings:?}"
    );
    let all: Vec<_> = g.scene.items.iter().collect();
    assert!(
        !format!("{all:?}").contains("text: \"a\""),
        "the clipped text is dropped"
    );
    let (g, warnings) = graph("coord x 0,1 y 0,1\n\"a\" unclipped at 2, 2");
    assert!(warnings.is_empty(), "{warnings:?}");
    let series = group(&g.scene, "series");
    assert_eq!(texts(series).len(), 1);
    // On the edge is inside.
    let (_, warnings) = graph("coord x 0,1 y 0,1\n\"a\" at 1, 0");
    assert!(warnings.is_empty(), "{warnings:?}");
}

#[test]
fn labels_and_arrow() {
    let (g, _) = graph("label left \"y\"\nlabel bot \"x\"\narrow from 0,0 to 1,1");
    let labels = texts(group(&g.scene, "labels"));
    assert_eq!(labels.len(), 2, "{labels:?}");
    let y = labels.iter().find(|t| t.0 == "y").unwrap();
    assert_eq!(y.3, Anchor::End);
    let (left, top, right, bottom) = frame_box(&g.scene);
    assert!(y.1 < left && y.2 > top && y.2 < bottom);
    let x = labels.iter().find(|t| t.0 == "x").unwrap();
    assert!(x.2 > bottom && x.1 > left && x.1 < right);
    let series = group(&g.scene, "series");
    assert_eq!(lines(series).len(), 1, "{series:?}");
    let heads: Vec<&Vec<PathOp>> = series
        .iter()
        .filter_map(|i| match i {
            Item::Path {
                ops,
                fill: Some(Paint::Role(_)),
                ..
            } => Some(ops),
            _ => None,
        })
        .collect();
    assert_eq!(heads.len(), 1, "{series:?}");
    let points = heads[0]
        .iter()
        .filter(|op| matches!(op, PathOp::Move(_) | PathOp::Line(_)))
        .count();
    assert_eq!(points, 3);
    // The tip is at the `to` point, the line's end.
    let (_, _, x1, y1) = lines(series)[0];
    assert!(matches!(heads[0][0], PathOp::Move(p) if close(p.x, x1) && close(p.y, y1)));
}

const LONG: &str = "frame ht 2 wid 3 top invis right invis
coord x 0, 10 y 1, 1000 log y
label left \"Latency\" \"(us)\"
label bot \"Size\"
ticks left out
ticks bot at 0 \"zero\", 5, 10 \"ten\"
grid left from 1 to 1000 by *10
draw a solid
draw b dashed
for i from 1 to 9 do {
  next a at i, i * i
  next b at i, i * 10
}
circle at 5, 50 radius 0.1
line from 1, 1 to 9, 900 dotted
arrow from 2, 2 to 3, 30
\"note\" ljust at 6, 6
\"above\" above at 7, 7
\"below\" below at 8, 8
x = 3
y = x * 2
if y > 5 then {
  \"big\" at 4, 40
} else {
  \"small\" at 4, 40
}
copy until \"E\" thru { next at $1, $2 }
1 10
2 20
E
";

#[test]
fn deterministic() {
    assert_eq!(LONG.lines().count(), 30);
    let a = graph(LONG).0;
    let b = graph(LONG).0;
    assert_eq!(a.scene, b.scene);
    let opts = SvgOptions::default();
    let s1 = render_svg(LONG, &NoData, &opts).unwrap().value;
    let s2 = render_svg(LONG, &NoData, &opts).unwrap().value;
    assert_eq!(s1, s2);
    assert!(s1.starts_with("<svg"));
}

#[test]
fn output_limit() {
    let opts = Options {
        limits: Limits {
            max_output_bytes: 1,
            ..Limits::default()
        },
        ..Options::default()
    };
    let source = "frame ht 1 wid 1";
    let errs = render_svg_with(source, &NoData, &SvgOptions::default(), &opts).unwrap_err();
    assert!(
        has_code(&errs, "limit.output", 0, source.len() as u32),
        "{errs:?}"
    );
}

#[test]
fn bad_font_size() {
    for size in [0.0, -1.0, f64::NAN, f64::INFINITY] {
        let opts = Options {
            font_size: size,
            ..Options::default()
        };
        let errs = render("frame", &NoData, &opts).unwrap_err();
        assert!(
            has_code(&errs, "grap.bad-font-size", 0, 0),
            "{size}: {errs:?}"
        );
    }
}

#[test]
fn items_limit_counts_the_scene() {
    let opts = Options {
        limits: Limits {
            max_items: 5,
            ..Limits::default()
        },
        ..Options::default()
    };
    let errs = render("frame", &NoData, &opts).unwrap_err();
    assert!(has_code(&errs, "limit.items", 0, 0), "{errs:?}");
}

#[test]
fn input_limit_comes_first() {
    let opts = Options {
        font_size: 0.0,
        limits: Limits {
            max_input_bytes: 2,
            ..Limits::default()
        },
        ..Options::default()
    };
    let errs = render("frame", &NoData, &opts).unwrap_err();
    assert_eq!(errs.len(), 1);
    assert_eq!(errs[0].code.0, "limit.input");
}

#[test]
fn log_underflow_is_range_overflow() {
    let found = errors("coord log x\n5e-324 1");
    assert!(has_code(&found, "grap.range-overflow", 12, 18), "{found:?}");
}

#[test]
fn layout_is_translated_to_the_margin() {
    let (g, _) = graph("frame ht 1 wid 1");
    let (l, _, _, _) = frame_box(&g.scene);
    // Left of the frame are the left tick labels, which start at 2.
    let leftmost = texts(group(&g.scene, "tick-labels"))
        .iter()
        .map(|t| t.1)
        .fold(f64::INFINITY, f64::min);
    assert!(leftmost < l);
    assert!(g.width > 96.0 + 4.0 && g.height > 96.0 + 4.0);
}

#[test]
fn variables_are_preset() {
    let opts = Options {
        variables: &[("k", 4.0)],
        ..Options::default()
    };
    let out = render("next at k, k", &NoData, &opts).unwrap();
    assert!(!groups(&out.value.scene, "series").is_empty());
}

#[test]
fn grid_and_tick_lines_are_crisp() {
    let svg = render_svg(
        "frame ht 1 wid 1\ngrid bot at 0.5",
        &NoData,
        &SvgOptions::default(),
    )
    .unwrap()
    .value;
    let crisp_lines = |class: &str| {
        let start = svg
            .find(&format!("<g class=\"{class}\">"))
            .unwrap_or_else(|| panic!("a {class} group in {svg}"));
        let body = &svg[start..start + svg[start..].find("</g>").unwrap()];
        body.matches("<line").count() > 0
            && body.matches("<line").count() == body.matches("crispEdges").count()
    };
    assert!(crisp_lines("grid"), "{svg}");
    assert!(crisp_lines("ticks"), "{svg}");
}

#[test]
fn text_slack_at_the_scene_edge() {
    use grap_svg::{BuiltinMetrics, FontRole, Metrics};
    // A face up to 30% wider than the width table cannot reach past the scene: the box
    // takes the slack on a string's far side, half each side for a centred one. DejaVu
    // Serif, the owner's chosen face, measured up to 27% wider in the B3 corpus ("1e+06").
    let (g, _) = graph(
        "frame ht 1 wid 1\nlabel left \"Speed (m/s)\"\nlabel right \"Rainfall\"\n\
         label bot \"a very long bottom label indeed\"\n0 0\n1 1",
    );
    let labels = group(&g.scene, "labels");
    let mut seen = 0;
    for item in labels {
        let Item::Text {
            at,
            text,
            size,
            anchor,
            role,
            ..
        } = item
        else {
            continue;
        };
        assert_eq!(*role, FontRole::Text);
        let w = BuiltinMetrics.advance(FontRole::Text, text) * size;
        let (lo, hi) = match anchor {
            Anchor::End => (at.x - 1.3 * w, at.x),
            Anchor::Start => (at.x, at.x + 1.3 * w),
            Anchor::Middle => (at.x - 0.65 * w, at.x + 0.65 * w),
        };
        assert!(
            lo >= 0.0 && hi <= g.width,
            "{text:?}: {lo}..{hi} in 0..{}",
            g.width
        );
        seen += 1;
    }
    assert_eq!(seen, 3);
    // The text is not moved: the label ends where the slack begins, 1.3 widths in.
    let left = labels
        .iter()
        .find_map(|i| match i {
            Item::Text { at, text, size, .. } if text == "Speed (m/s)" => Some((at.x, *size)),
            _ => None,
        })
        .unwrap();
    let w = BuiltinMetrics.advance(FontRole::Text, "Speed (m/s)") * left.1;
    assert!(close(left.0 - 1.3 * w, 2.0), "{} {w}", left.0);
}

/// The subpaths of every stroked path in `items`, each as its points.
fn subpaths(items: &[Item]) -> Vec<Vec<(f64, f64)>> {
    let mut out: Vec<Vec<(f64, f64)>> = Vec::new();
    for item in items {
        if let Item::Path {
            ops,
            stroke: Some(_),
            ..
        } = item
        {
            for op in ops {
                match op {
                    PathOp::Move(p) => out.push(vec![(p.x, p.y)]),
                    PathOp::Line(p) => out.last_mut().unwrap().push((p.x, p.y)),
                    _ => {}
                }
            }
        }
    }
    out
}

#[test]
fn lines_are_clipped_at_the_frame() {
    // A line that leaves the frame is cut where it crosses the frame, as Faber's grap
    // does: 2i - 4 for i = 0..14 in 0..10 runs from (2, 0) to (7, 10).
    let (g, _) =
        graph("coord x 0, 10 y 0, 10\ndraw solid\nfor i = 0 to 14 do { next at i, 2 * i - 4 }");
    let (left, top, right, bottom) = frame_box(&g.scene);
    let (sx, sy) = ((right - left) / 10.0, (bottom - top) / 10.0);
    let at = |x: f64, y: f64| (left + x * sx, bottom - y * sy);
    let paths = subpaths(group(&g.scene, "series"));
    assert_eq!(paths.len(), 1, "{paths:?}");
    let p = &paths[0];
    let near = |a: (f64, f64), b: (f64, f64)| (a.0 - b.0).abs() < 1e-6 && (a.1 - b.1).abs() < 1e-6;
    assert!(near(p[0], at(2.0, 0.0)), "{p:?}");
    assert!(near(*p.last().unwrap(), at(7.0, 10.0)), "{p:?}");
    assert_eq!(p.len(), 6, "{p:?}");
    // The scene is no larger than the frame and its ticks need.
    let (g2, _) = graph("coord x 0, 10 y 0, 10\ndraw solid\nnext at 0, 0\nnext at 10, 10");
    assert_eq!((g.width, g.height), (g2.width, g2.height));

    // A line that leaves and comes back is two pieces.
    let (g, _) =
        graph("coord x 0, 10 y 0, 10\ndraw solid\nnext at 1, 1\nnext at 5, 15\nnext at 9, 1");
    let paths = subpaths(group(&g.scene, "series"));
    assert_eq!(paths.len(), 2, "{paths:?}");
    let (left, top, _, bottom) = frame_box(&g.scene);
    let at = |x: f64, y: f64| (left + x * sx, bottom - y * sy);
    assert!(
        near(paths[0][1], at(1.0 + 4.0 * 9.0 / 14.0, 10.0)),
        "{paths:?}"
    );
    assert!(
        near(paths[1][0], at(9.0 - 4.0 * 9.0 / 14.0, 10.0)),
        "{paths:?}"
    );
    let _ = top;

    // `line` and `arrow` are clipped too; an arrow whose tip is cut off has no head.
    let (g, _) =
        graph("coord x 0, 10 y 0, 10\nline from -5, 2 to 15, 2\narrow from 5, -5 to 5, 15");
    let (left, top, right, bottom) = frame_box(&g.scene);
    let series = group(&g.scene, "series");
    let segs = lines(series);
    assert_eq!(segs.len(), 2, "{series:?}");
    let y2 = bottom - 2.0 * sy;
    assert!(
        close(segs[0].0, left) && close(segs[0].2, right) && close(segs[0].1, y2),
        "{segs:?}"
    );
    let x5 = left + 5.0 * sx;
    assert!(
        close(segs[1].0, x5) && close(segs[1].1, bottom) && close(segs[1].3, top),
        "{segs:?}"
    );
    assert!(
        !series.iter().any(|i| matches!(i, Item::Path { .. })),
        "no arrowhead: {series:?}"
    );
    // A tip inside keeps its head.
    let (g, _) = graph("coord x 0, 10 y 0, 10\narrow from 5, -5 to 5, 5");
    assert!(
        group(&g.scene, "series")
            .iter()
            .any(|i| matches!(i, Item::Path { .. }))
    );

    // Wholly outside: nothing is drawn.
    let (g, _) = graph("coord x 0, 10 y 0, 10\nline from 11, 11 to 12, 12\nnext at 11, 11");
    assert!(groups(&g.scene, "series").is_empty(), "{:?}", g.scene);

    // A marker outside the frame is dropped, as a clipped string is.
    let (g, _) = graph("coord x 0, 10 y 0, 10\nnext at 5, 5\nnext at 12, 5\nnext at 10, 10");
    let dots = group(&g.scene, "series")
        .iter()
        .filter(|i| matches!(i, Item::Circle { fill: Some(_), .. }))
        .count();
    assert_eq!(dots, 2, "on the edge is inside");
}

/// WCAG's relative luminance of an sRGB colour.
fn luminance((r, g, b): (u8, u8, u8)) -> f64 {
    let lin = |c: u8| {
        let c = f64::from(c) / 255.0;
        if c <= 0.03928 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * lin(r) + 0.7152 * lin(g) + 0.0722 * lin(b)
}

#[test]
fn grid_lines_use_grid_role() {
    // B3 drew them in Muted while the Grid default was too faint; B4 restores the role.
    let svg = render_svg(
        "frame ht 1 wid 1\ngrid bot at 0.5\ngrid left dotted at 0.5",
        &NoData,
        &SvgOptions::default(),
    )
    .unwrap()
    .value;
    let start = svg.find("<g class=\"grid\">").expect("a grid group");
    let body = &svg[start..start + svg[start..].find("</g>").unwrap()];
    assert_eq!(body.matches("class=\"stroke-grid\"").count(), 2, "{body}");
    assert!(!body.contains("muted"), "{body}");
}

#[test]
fn grid_lines_are_legible() {
    // Grid lines are dotted or dashed, one unit wide: on screen they need at least the
    // 3:1 contrast WCAG asks of graphics (1.4.11), or a dotted grid all but vanishes.
    // They stay lighter than the frame and the data.
    use figure_base::svg::{ColourMode, Palette};
    let p = Palette::default();
    let opts = SvgOptions {
        colours: ColourMode::Resolved(p.clone()),
        ..SvgOptions::default()
    };
    let svg = render_svg("frame ht 1 wid 1\ngrid bot at 0.5", &NoData, &opts)
        .unwrap()
        .value;
    let start = svg.find("<g class=\"grid\">").expect("a grid group");
    let body = &svg[start..start + svg[start..].find("</g>").unwrap()];
    let hex = body
        .split("stroke=\"#")
        .nth(1)
        .and_then(|r| r.get(..6))
        .unwrap_or_else(|| panic!("{body}"));
    let byte = |i: usize| u8::from_str_radix(&hex[i..i + 2], 16).unwrap();
    let grid = (byte(0), byte(2), byte(4));
    let (fg, bg) = (luminance(grid), luminance(p.background));
    let contrast = (fg.max(bg) + 0.05) / (fg.min(bg) + 0.05);
    assert!(
        contrast >= 3.0,
        "grid {grid:?} on {:?}: {contrast:.2}:1",
        p.background
    );
    assert!(luminance(grid) > luminance(p.foreground), "{grid:?}");
}

#[test]
fn side_label_gap_survives_a_wider_face() {
    // The 0.1 in gap from a side's tick labels to its label is kept for a face up to
    // 30% wider than the width table: in DejaVu Serif "100  Rainfall (mm)" all but
    // touched (coord-two-systems).
    use grap_svg::{BuiltinMetrics, FontRole, Metrics};
    let (g, _) =
        graph("ticks right out\nlabel right \"Rainfall (mm)\"\nlabel left \"Temp\"\n0 0\n1 200");
    let width = |t: &str, size: f64| BuiltinMetrics.advance(FontRole::Text, t) * size;
    let ticks = group(&g.scene, "tick-labels");
    let (_, _, right, _) = frame_box(&g.scene);
    let (left, _, _, _) = frame_box(&g.scene);
    let mut far_right = f64::NEG_INFINITY;
    let mut far_left = f64::INFINITY;
    for item in ticks {
        if let Item::Text {
            at,
            text,
            size,
            anchor,
            ..
        } = item
        {
            let w = width(text, *size);
            match anchor {
                Anchor::Start if at.x > right => far_right = far_right.max(at.x + 1.3 * w),
                Anchor::End if at.x < left => far_left = far_left.min(at.x - 1.3 * w),
                _ => {}
            }
        }
    }
    let labels = texts(group(&g.scene, "labels"));
    let r = labels.iter().find(|t| t.0 == "Rainfall (mm)").unwrap();
    assert!(
        r.1 >= far_right + 9.6 - 1e-9,
        "{} < {} + 9.6",
        r.1,
        far_right
    );
    let l = labels.iter().find(|t| t.0 == "Temp").unwrap();
    assert!(l.1 <= far_left - 9.6 + 1e-9, "{} > {} - 9.6", l.1, far_left);
}

#[test]
fn automatic_x_tick_labels_do_not_run_together() {
    // 0 to 1e6 by 2e5 put "200000 400000 …" 54 units apart, which ran together in
    // DejaVu Serif (degenerate-many-decades-linear). Automatic labels along x keep
    // 0.05 in between them in a face up to 30% wider than the width table.
    use grap_svg::{BuiltinMetrics, FontRole, Metrics};
    for source in ["1e-3 1\n1e6 2", "frame wid 1\n0 0\n1000 1", "0 0\n10 1"] {
        let (g, _) = graph(source);
        let (_, _, _, bottom) = frame_box(&g.scene);
        let mut below: Vec<(f64, f64)> = group(&g.scene, "tick-labels")
            .iter()
            .filter_map(|i| match i {
                Item::Text { at, text, size, .. } if at.y > bottom => {
                    Some((at.x, BuiltinMetrics.advance(FontRole::Text, text) * size))
                }
                _ => None,
            })
            .collect();
        below.sort_by(|a, b| a.0.total_cmp(&b.0));
        assert!(below.len() >= 2, "{source:?}: {below:?}");
        for p in below.windows(2) {
            let room = p[1].0 - p[0].0 - 0.65 * (p[0].1 + p[1].1);
            assert!(room >= 4.8 - 1e-9, "{source:?}: {below:?}");
        }
    }
    // An axis with room keeps the usual step: 0 to 10 by 2.
    let (g, _) = graph("0 0\n10 1");
    let labels: Vec<String> = texts(group(&g.scene, "tick-labels"))
        .into_iter()
        .map(|t| t.0)
        .collect();
    assert!(labels.iter().any(|l| l == "8"), "{labels:?}");
}

/// Every circle in `items`, however deep, as (stroked, centre).
fn all_circles(items: &[Item], out: &mut Vec<(bool, f64, f64)>) {
    for i in items {
        match i {
            Item::Circle { c, stroke, .. } => out.push((stroke.is_some(), c.x, c.y)),
            Item::Group { items, .. } => all_circles(items, out),
            _ => {}
        }
    }
}

#[test]
fn circle_outside_frame_dropped() {
    let src = |at: &str| format!("frame ht 2 wid 3\ncoord x 0, 10 y 0, 10\ncircle at {at}");
    let count = |at: &str| {
        let (g, w) = graph(&src(at));
        assert!(w.is_empty(), "{w:?}");
        let mut v = Vec::new();
        all_circles(&g.scene.items, &mut v);
        v.iter().filter(|c| c.0).count()
    };
    assert_eq!(count("5, 5"), 1);
    assert_eq!(count("10, 0"), 1, "on the edge stays");
    assert_eq!(count("11, 5"), 0);
    assert_eq!(count("5, -1"), 0);
}

#[test]
fn below_text_clears_tick_labels() {
    use grap_svg::{BuiltinMetrics, Metrics};
    let boxes = |items: &[Item]| -> Vec<(String, f64, f64, f64, f64)> {
        items
            .iter()
            .filter_map(|i| match i {
                Item::Text {
                    at,
                    text,
                    role,
                    size,
                    anchor,
                    ..
                } => {
                    let w = BuiltinMetrics.advance(*role, text) * size;
                    let f = BuiltinMetrics.font(*role);
                    let (l, r) = match anchor {
                        Anchor::Start => (at.x, at.x + w),
                        Anchor::Middle => (at.x - w / 2.0, at.x + w / 2.0),
                        Anchor::End => (at.x - w, at.x),
                    };
                    Some((
                        text.clone(),
                        l,
                        at.y - f.ascent * size,
                        r,
                        at.y + f.descent * size,
                    ))
                }
                _ => None,
            })
            .collect()
    };
    let (g, _) = graph(
        "frame ht 2 wid 3\ncoord x 0, 10 y 0, 10\n\"hello\" below at 5, 0\n\"top\" above at 5, 10",
    );
    let ticks = boxes(group(&g.scene, "tick-labels"));
    let gap = 0.05 * 96.0;
    let mut seen = 0;
    for item in groups(&g.scene, "series").concat() {
        for t in boxes(std::slice::from_ref(&item)) {
            let (name, l, top, r, bot) = t;
            for k in &ticks {
                if k.3 <= l || k.1 >= r {
                    continue;
                }
                if name == "hello" {
                    assert!(
                        top >= k.4 + gap - 1e-9,
                        "{t:?} vs {k:?}",
                        t = (&name, top),
                        k = k
                    );
                } else {
                    assert!(bot <= k.2 - gap + 1e-9, "{name} {bot} vs {k:?}");
                }
            }
            seen += 1;
        }
    }
    assert_eq!(seen, 2);
}

/// Every text of the series group, as (text, baseline y, left, right, top of its box),
/// with the edges taken from the anchor and the built-in metrics.
fn series_texts(g: &Graph) -> Vec<(String, f64, f64, f64, f64)> {
    use grap_svg::{BuiltinMetrics, Metrics};
    groups(&g.scene, "series")
        .concat()
        .iter()
        .filter_map(|i| match i {
            Item::Text {
                at,
                text,
                role,
                size,
                anchor,
                ..
            } => {
                let w = BuiltinMetrics.advance(*role, text) * size;
                let (l, r) = match anchor {
                    Anchor::Start => (at.x, at.x + w),
                    Anchor::Middle => (at.x - w / 2.0, at.x + w / 2.0),
                    Anchor::End => (at.x - w, at.x),
                };
                Some((
                    text.clone(),
                    at.y,
                    l,
                    r,
                    at.y - BuiltinMetrics.font(*role).ascent * size,
                ))
            }
            _ => None,
        })
        .collect()
}

#[test]
fn stacked_below_text_moves_as_one_block() {
    use grap_svg::{BuiltinMetrics, Metrics};
    let (g, _) =
        graph("frame ht 2 wid 3\ncoord x 0, 10 y 0, 10\n\"one\" \"two\" \"three\" below at 4, 0");
    let seen = series_texts(&g);
    assert_eq!(seen.len(), 3, "{seen:?}");
    // The lowest tick-label bottom that the block's horizontal extent meets.
    let mut ticks_bottom = f64::NEG_INFINITY;
    for i in group(&g.scene, "tick-labels") {
        if let Item::Text {
            at,
            text,
            role,
            size,
            anchor,
            ..
        } = i
        {
            let w = BuiltinMetrics.advance(*role, text) * size;
            let (l, r) = match anchor {
                Anchor::Start => (at.x, at.x + w),
                Anchor::Middle => (at.x - w / 2.0, at.x + w / 2.0),
                Anchor::End => (at.x - w, at.x),
            };
            if seen.iter().any(|t| t.2 < r && t.3 > l) {
                ticks_bottom = ticks_bottom.max(at.y + BuiltinMetrics.font(*role).descent * size);
            }
        }
    }
    assert!(ticks_bottom.is_finite(), "some tick label is met");
    let top = seen.iter().map(|t| t.4).fold(f64::INFINITY, f64::min);
    assert!(
        top >= ticks_bottom + 0.05 * 96.0 - 1e-9,
        "{seen:?} vs {ticks_bottom}"
    );
    // The lines keep their spacing: the block moved whole.
    let ys: Vec<f64> = seen.iter().map(|t| t.1).collect();
    let step = ys[1] - ys[0];
    assert!(step > 0.0 && (ys[2] - ys[1] - step).abs() < 1e-9, "{ys:?}");
}

#[test]
fn below_text_stays_put_without_tick_labels() {
    let y = |at: &str| {
        let (g, _) = graph(&format!(
            "frame ht 2 wid 3\ncoord x 0, 10 y 0, 10\nticks off\n\"hello\" below at {at}"
        ));
        let seen = series_texts(&g);
        assert_eq!(seen.len(), 1, "{seen:?}");
        seen[0].1
    };
    // 5 data units are 1 inch = 96 units of the frame; nothing moves the text.
    assert!((y("5, 0") - y("5, 5") - 96.0).abs() < 1e-9);
}

#[test]
fn layout_error_keeps_earlier_warnings() {
    // The text at 2,2 is clipped (a warning); the lines after it take the scene over
    // the item limit (an error). The error comes first, then the warning.
    let opts = Options {
        limits: Limits {
            max_items: 102,
            ..Limits::default()
        },
        ..Options::default()
    };
    let mut src = String::from("coord x 0,1 y 0,1\nticks off\n\"a\" at 2, 2\n");
    for i in 0..100 {
        src.push_str(&format!("{} 0.5\n", f64::from(i) / 100.0));
    }
    let all = render(&src, &NoData, &opts).expect_err("the limit is hit");
    let sev: Vec<_> = all.iter().map(|d| (d.code.0, d.severity)).collect();
    assert_eq!(sev[0], ("limit.items", Severity::Error), "{sev:?}");
    assert!(
        sev.contains(&("grap.clipped-text", Severity::Warning)),
        "{sev:?}"
    );
    let first_warning = sev.iter().position(|s| s.1 == Severity::Warning).unwrap();
    assert!(
        sev[..first_warning].iter().all(|s| s.1 == Severity::Error),
        "{sev:?}"
    );
}

#[test]
fn many_grid_labels_dedupe() {
    let mut ticks = String::from("coord x 0,300 y 0,300\n");
    let mut both = ticks.clone();
    for i in 1..=300 {
        ticks.push_str(&format!("tick left at {i}\n"));
        both.push_str(&format!("tick left at {i}\ngrid left at {i}\n"));
    }
    let svg = |s: &str| {
        render_svg(s, &NoData, &SvgOptions::default())
            .unwrap()
            .value
    };
    let (a, b) = (svg(&ticks), svg(&both));
    assert_eq!(a.matches("<text").count(), b.matches("<text").count());
    assert!(b.matches("<text").count() >= 300);
    // A grid label that differs from every tick label is drawn: exactly one more text.
    let odd = format!("{both}grid left at 150.5 \"g\"\n");
    let c = svg(&odd);
    assert_eq!(c.matches("<text").count(), b.matches("<text").count() + 1);
    assert!(c.contains(">g</text>") && !b.contains(">g</text>"));
}

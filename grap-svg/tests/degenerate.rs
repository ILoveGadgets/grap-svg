//! The degenerate cases of spec §6, each with the range and the ticks its scene shows.
//!
//! An axis's range is read back from the scene: the ticks on its side and their labels
//! fix the map from values to positions, which gives the values at the frame's two
//! edges.

use figure_base::math;
use grap_svg::{
    Anchor, DataSource, Diagnostic, Graph, Item, Location, NoData, Options, Rows, Scene, Severity,
    TextRows, render,
};

/// A default data source of whitespace rows.
struct Default(TextRows);

impl DataSource for Default {
    fn default(&self) -> Option<&dyn Rows> {
        Some(&self.0)
    }
}

fn graph(source: &str, data: &dyn DataSource) -> (Graph, Vec<Diagnostic>) {
    match render(source, data, &Options::default()) {
        Ok(out) => (out.value, out.warnings),
        Err(d) => panic!("{source:?}: {d:?}"),
    }
}

fn errors(source: &str, data: &dyn DataSource) -> Vec<Diagnostic> {
    match render(source, data, &Options::default()) {
        Ok(out) => panic!("{source:?} should fail: {:?}", out.value.scene),
        Err(d) => d,
    }
}

fn group<'a>(scene: &'a Scene, class: &str) -> Option<&'a [Item]> {
    scene.items.iter().find_map(|i| match i {
        Item::Group { class: c, items } if *c == class => Some(items.as_slice()),
        _ => None,
    })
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

/// The left, top, right and bottom of the frame.
fn frame_box(scene: &Scene) -> (f64, f64, f64, f64) {
    let l = lines(group(scene, "frame").expect("a frame"));
    let xs = l.iter().flat_map(|l| [l.0, l.2]);
    let ys = l.iter().flat_map(|l| [l.1, l.3]);
    (
        xs.clone().fold(f64::INFINITY, f64::min),
        ys.clone().fold(f64::INFINITY, f64::min),
        xs.fold(f64::NEG_INFINITY, f64::max),
        ys.fold(f64::NEG_INFINITY, f64::max),
    )
}

/// What the scene shows of one axis: its range, low end first, and its tick labels.
#[derive(Debug)]
struct Shown {
    lo: f64,
    hi: f64,
    labels: Vec<String>,
}

/// The x axis (from the bottom ticks) or the y axis (from the left ticks). On a log
/// axis the map is fitted to the logarithms of the tick values.
fn axis(scene: &Scene, y: bool, log: bool) -> Shown {
    let (l, t, r, b) = frame_box(scene);
    let ticks = lines(group(scene, "ticks").unwrap_or(&[]));
    // A left tick is level and ends at the frame's left; a bottom one is upright.
    let positions: Vec<f64> = ticks
        .iter()
        .filter(|k| {
            if y {
                k.1 == k.3 && k.0.max(k.2) <= l + 1e-9
            } else {
                k.0 == k.2 && k.1.min(k.3) >= b - 1e-9
            }
        })
        .map(|k| if y { k.1 } else { k.0 })
        .collect();
    let want = if y { Anchor::End } else { Anchor::Middle };
    let labels: Vec<String> = group(scene, "tick-labels")
        .unwrap_or(&[])
        .iter()
        .filter_map(|i| match i {
            Item::Text { text, anchor, .. } if *anchor == want => Some(text.clone()),
            _ => None,
        })
        .collect();
    assert_eq!(positions.len(), labels.len(), "{positions:?} {labels:?}");
    assert!(
        labels.len() >= 2,
        "too few ticks to read a range: {labels:?}"
    );
    let scale = |v: f64| if log { math::log10(v) } else { v };
    let (v1, v2) = (
        scale(labels[0].parse().unwrap()),
        scale(labels[labels.len() - 1].parse().unwrap()),
    );
    let (p1, p2) = (positions[0], positions[positions.len() - 1]);
    let at = |p: f64| {
        let v = v1 + (p - p1) * (v2 - v1) / (p2 - p1);
        if log { math::pow(10.0, v) } else { v }
    };
    let (lo, hi) = if y { (at(b), at(t)) } else { (at(l), at(r)) };
    Shown { lo, hi, labels }
}

/// Whether `a` is within a millionth of `b`, relative to the larger.
fn near(a: f64, b: f64) -> bool {
    (a - b).abs() <= 1e-6 * a.abs().max(b.abs()).max(1e-300)
}

fn assert_range(shown: &Shown, lo: f64, hi: f64) {
    assert!(
        near(shown.lo, lo) && near(shown.hi, hi),
        "range {}..{}, want {lo}..{hi}",
        shown.lo,
        shown.hi
    );
}

fn strs(labels: &[&str]) -> Vec<String> {
    labels.iter().map(|s| s.to_string()).collect()
}

/// The positions of the circles of the series: the points plotted.
fn plotted(scene: &Scene) -> usize {
    group(scene, "series").map_or(0, |items| {
        items
            .iter()
            .filter(|i| matches!(i, Item::Circle { .. }))
            .count()
    })
}

#[test]
fn all_equal() {
    // v ± max(|v|/10, 1) with no margin: 4 to 6.
    let (g, w) = graph("1 5\n2 5\n3 5", &NoData);
    assert!(w.is_empty(), "{w:?}");
    let y = axis(&g.scene, true, false);
    assert_range(&y, 4.0, 6.0);
    assert_eq!(y.labels, strs(&["4", "4.5", "5", "5.5", "6"]));
    // And all-equal x: the three points in one column.
    let (g, _) = graph("5 1\n5 2\n5 3", &NoData);
    let x = axis(&g.scene, false, false);
    assert_range(&x, 4.0, 6.0);
    assert_eq!(plotted(&g.scene), 3);
}

#[test]
fn all_equal_on_a_log_axis() {
    // v/10 to 10v: two decades, under three, so the 1, 2, 5 ticks.
    let (g, w) = graph("coord log y\n1 5\n2 5\n3 5", &NoData);
    assert!(w.is_empty(), "{w:?}");
    let y = axis(&g.scene, true, true);
    assert_range(&y, 0.5, 50.0);
    assert_eq!(y.labels, strs(&["0.5", "1", "2", "5", "10", "20", "50"]));
}

#[test]
fn all_equal_x_labels() {
    // The x labels of a column of points, and of a single repeated point.
    let (g, w) = graph("5 1\n5 2\n5 3", &NoData);
    assert!(w.is_empty(), "{w:?}");
    let x = axis(&g.scene, false, false);
    assert_range(&x, 4.0, 6.0);
    assert_eq!(x.labels, strs(&["4", "4.5", "5", "5.5", "6"]));
    let (g, _) = graph("5 5\n5 5\n5 5", &NoData);
    for y in [false, true] {
        let a = axis(&g.scene, y, false);
        assert_range(&a, 4.0, 6.0);
        assert_eq!(a.labels, strs(&["4", "4.5", "5", "5.5", "6"]));
    }
}

#[test]
fn single_point() {
    // Each axis is all-equal, and max(|v|/10, 1) is 1 for both.
    let (g, w) = graph("1 2", &NoData);
    assert!(w.is_empty(), "{w:?}");
    let x = axis(&g.scene, false, false);
    let y = axis(&g.scene, true, false);
    assert_range(&x, 0.0, 2.0);
    assert_range(&y, 1.0, 3.0);
    assert_eq!(x.labels, strs(&["0", "0.5", "1", "1.5", "2"]));
    assert_eq!(y.labels, strs(&["1", "1.5", "2", "2.5", "3"]));
    // A large value: v ± v/10.
    let (g, _) = graph("50 1", &NoData);
    let x = axis(&g.scene, false, false);
    assert_range(&x, 45.0, 55.0);
    assert_eq!(x.labels, strs(&["46", "48", "50", "52", "54"]));
    assert_eq!(plotted(&g.scene), 1);
}

#[test]
fn all_zero() {
    let (g, w) = graph("0 0\n0 0", &NoData);
    assert!(w.is_empty(), "{w:?}");
    for y in [false, true] {
        let a = axis(&g.scene, y, false);
        assert_range(&a, -1.0, 1.0);
        assert_eq!(a.labels, strs(&["-1", "-0.5", "0", "0.5", "1"]));
    }
}

#[test]
fn many_decades_linear() {
    // A 7% margin of the span each way. The step 2e5 gives under 6 intervals, but
    // "200000" and its neighbours would run together in a face 30% wider than the
    // width table (DejaVu Serif), so the labels along x step by 5e5.
    let (g, w) = graph("1e-3 1\n1e6 2", &NoData);
    assert!(w.is_empty(), "{w:?}");
    let x = axis(&g.scene, false, false);
    let r = 1e6 - 1e-3;
    assert_range(&x, 1e-3 - 0.07 * r, 1e6 + 0.07 * r);
    assert_eq!(x.labels, strs(&["0", "500000", "1e+06"]));
}

#[test]
fn many_decades_log() {
    // A margin of the ratio's 0.07th power each way, and every decade but thinned
    // to at most 7: the decades -3 to 6 are 10, so every second one.
    let (g, w) = graph("coord log y\n1 1e-3\n2 1e6", &NoData);
    assert!(w.is_empty(), "{w:?}");
    let y = axis(&g.scene, true, true);
    let f = math::pow(1e9, 0.07);
    assert_range(&y, 1e-3 / f, 1e6 * f);
    assert_eq!(y.labels, strs(&["0.01", "1", "100", "10000", "1e+06"]));
}

#[test]
fn log_nonpositive_in_the_source() {
    // The first such value in program order, at its number.
    for (source, start, end) in [
        ("coord log y\n1 0", 14, 15),
        ("coord log y\n1 5\n2 -3\n3 0", 18, 20),
        ("coord log x\n0 1", 12, 13),
    ] {
        let d = errors(source, &NoData);
        let last = d.last().unwrap();
        assert_eq!(last.code.0, "grap.log-nonpositive", "{source:?}: {d:?}");
        assert!(
            matches!(&last.location, Location::Source { span, .. }
                if (span.start, span.end) == (start, end)),
            "{source:?}: {d:?}"
        );
    }
}

#[test]
fn log_nonpositive_in_the_data() {
    let rows = Default(TextRows::from_whitespace("1 5\n2 0\n3 -1\n"));
    for source in [
        "coord log y\ncopy",
        "coord log y\ncopy thru { next at $1, $2 }",
    ] {
        let d = errors(source, &rows);
        let last = d.last().unwrap();
        assert_eq!(last.code.0, "grap.log-nonpositive", "{source:?}: {d:?}");
        assert_eq!(
            last.location,
            Location::Data {
                name: None,
                row: 1,
                field: 1
            },
            "{source:?}"
        );
    }
}

#[test]
fn empty_data_source() {
    let rows = Default(TextRows::from_whitespace(""));
    let (g, w) = graph("copy thru { next at $1, $2 }", &rows);
    assert!(group(&g.scene, "frame").is_some());
    assert!(group(&g.scene, "series").is_none(), "{:?}", g.scene);
    assert_eq!(w.len(), 1, "{w:?}");
    assert_eq!(w[0].code.0, "grap.empty-data");
    assert_eq!(w[0].severity, Severity::Warning);
    assert!(
        matches!(&w[0].location, Location::Source { span, .. }
            if (span.start, span.end) == (0, 28)),
        "{w:?}"
    );
    // The frame keeps the axes of no data, 0 to 1.
    for y in [false, true] {
        assert_range(&axis(&g.scene, y, false), 0.0, 1.0);
    }
    // `copy` without `thru`, too.
    let (g, w) = graph("copy", &rows);
    assert!(group(&g.scene, "series").is_none());
    assert_eq!(w[0].code.0, "grap.empty-data");
}

//! The standard macro library: names, glyphs and sizes, override, location and cost.

use TokenClass::Identifier;
use figure_base::Location;
use grap_svg::{Diagnostic, Item, Limits, NoData, Options, Scene, TokenClass, highlight, render};

/// Each library name, with its glyph and its absolute size.
const LIBRARY: &[(&str, &str, u32)] = &[
    ("bullet", "•", 9),
    ("delta", "Δ", 8),
    ("vtick", "|", 8),
    ("square", "□", 8),
    ("box", "■", 8),
    ("times", "×", 8),
    ("htick", "—", 8),
    ("plus", "+", 8),
    ("star", "∗", 8),
    ("dot", "·", 8),
];

fn scene(source: &str) -> Scene {
    render(source, &NoData, &Options::default())
        .unwrap_or_else(|d| panic!("{source:?}: {d:?}"))
        .value
        .scene
}

fn errors(source: &str, opts: &Options<'_>) -> Vec<Diagnostic> {
    match render(source, &NoData, opts) {
        Ok(_) => panic!("{source:?} should fail"),
        Err(d) => d,
    }
}

/// Every leaf item, in drawing order.
fn leaves(items: &[Item], out: &mut Vec<Item>) {
    for i in items {
        match i {
            Item::Group { items, .. } => leaves(items, out),
            other => out.push(other.clone()),
        }
    }
}

/// The texts of a scene, with sizes and positions.
fn texts(source: &str) -> Vec<(String, f64, f64, f64)> {
    let mut all = Vec::new();
    leaves(&scene(source).items, &mut all);
    all.into_iter()
        .filter_map(|i| match i {
            Item::Text { text, size, at, .. } => Some((text, size, at.x, at.y)),
            _ => None,
        })
        .collect()
}

const FRAME: &str = "frame ht 1 wid 1\ncoord x 0, 10 y 0, 10\n";

#[test]
fn every_library_macro_renders() {
    for &(name, glyph, size) in LIBRARY {
        // As a plotted string, equal to writing the string out at its size.
        let by_name = texts(&format!("{FRAME}{name} at 1, 2\n"));
        let written = texts(&format!("{FRAME}\"{glyph}\" size {size} at 1, 2\n"));
        assert_eq!(by_name, written, "{name} at");
        assert!(
            by_name.iter().any(|t| t.0 == glyph),
            "{name}: {glyph} in {by_name:?}"
        );
        // As the marker of a line.
        let by_name = texts(&format!(
            "{FRAME}draw solid {name}\nnext at 1, 2\nnext at 3, 4\n"
        ));
        let written = texts(&format!(
            "{FRAME}draw solid \"{glyph}\" size {size}\nnext at 1, 2\nnext at 3, 4\n"
        ));
        assert_eq!(by_name, written, "{name} draw");
        assert_eq!(
            by_name.iter().filter(|t| t.0 == glyph).count(),
            2,
            "{name}: two markers in {by_name:?}"
        );
    }
    // The sizes differ: bullet is 9, the rest 8.
    let bullet = texts(&format!("{FRAME}bullet at 1, 1\ndelta at 1, 1\n"));
    let size = |g: &str| bullet.iter().find(|t| t.0 == g).unwrap().1;
    assert!(size("•") > size("Δ"));
}

#[test]
fn user_define_overrides_library() {
    let own = texts(&format!(
        "{FRAME}define delta {{ \"D\" size 12 }}\ndelta at 1, 2\n"
    ));
    let direct = texts(&format!("{FRAME}\"D\" size 12 at 1, 2\n"));
    assert_eq!(own, direct);
    assert!(own.iter().all(|t| t.0 != "Δ"));
    // Other library names stay, and an undefine takes the name away entirely.
    let both = texts(&format!("{FRAME}define delta {{ \"D\" }}\nbox at 1, 1\n"));
    assert!(both.iter().any(|t| t.0 == "■"));
    let gone = errors(
        &format!("{FRAME}undefine delta\ndelta at 1, 1\n"),
        &Options::default(),
    );
    assert_eq!(gone.len(), 1, "{gone:?}");
    assert_eq!(gone[0].code.0, "grap.syntax", "{gone:?}");
}

/// The span of a diagnostic in the source, which must exist.
fn span_of(d: &Diagnostic) -> (u32, u32) {
    match &d.location {
        Location::Source { span, .. } => (span.start, span.end),
        other => panic!("not located in the source: {other:?}"),
    }
}

#[test]
fn library_never_located() {
    // `box(1)` has too many arguments and is simply ignored, as any macro's are.
    texts(&format!("{FRAME}box(1) at 1, 1\n"));
    // A bad use of a library macro's string is located at the call.
    for (source, call) in [
        ("x = delta\n", "delta"),
        ("x = 1 + bullet\n", "bullet"),
        ("frame ht box\n", "box"),
        ("xx = vtick(1)\nprint xx\n", "vtick"),
    ] {
        let d = errors(source, &Options::default());
        let at = source.find(call).unwrap() as u32;
        for d in &d {
            let (start, end) = span_of(d);
            assert!(end as usize <= source.len(), "{source:?}: {d:?}");
            assert!(
                start <= at && end >= at + call.len() as u32,
                "{source:?}: {d:?}"
            );
        }
    }
    // A limit crossed anywhere in the expansion is located in the user's own text too.
    let source = "draw solid delta\nnext at 1, 1\nbox at 2, 2\n";
    for max_tokens in 0..120 {
        let opts = Options {
            limits: Limits {
                max_tokens,
                ..Limits::default()
            },
            ..Options::default()
        };
        if let Err(ds) = render(source, &NoData, &opts) {
            for d in &ds {
                let (start, end) = span_of(d);
                assert!(
                    start <= end && end as usize <= source.len(),
                    "{max_tokens}: {d:?}"
                );
            }
        }
    }
}

#[test]
fn library_cost_is_constant() {
    let fits = |source: &str, max_tokens: u32| {
        let opts = Options {
            limits: Limits {
                max_tokens,
                ..Limits::default()
            },
            ..Options::default()
        };
        render(source, &NoData, &opts).is_ok()
    };
    let least = |source: &str| {
        (0..400u32)
            .find(|&m| fits(source, m))
            .expect("a limit that fits")
    };
    let empty = least("");
    assert!(empty < 200, "the library costs {empty} tokens");
    // The cost does not depend on the program or on which macros it calls: only the
    // call's own body adds, a little (the call, its body, and the body's tokens).
    let plain = least("x = 1\n");
    let called = least("x = 1\nbox at 1, 1\n");
    assert!(plain - empty <= 4, "{plain} vs {empty}");
    assert!(called - plain <= 20, "{called} vs {plain}");
    // Pinned: the library's own cost.
    assert_eq!(
        empty, EMPTY_COST,
        "update the pin and the design §8 if the library changes"
    );
}

/// The tokens that the library charges: the least `max_tokens` that renders `""`.
const EMPTY_COST: u32 = 26;

#[test]
fn library_names_highlight_as_macro_calls() {
    // Highlighting is lexical: a macro call, library or user, is an identifier.
    for &(name, _, _) in LIBRARY {
        let user = highlight(&format!("define {name} {{ \"x\" }}\n{name} at 1, 1"));
        let lib = highlight(&format!("{name} at 1, 1"));
        assert_eq!(lib[0].1, Identifier, "{name}");
        assert_eq!(user[user.len() - 5].1, Identifier, "{name}");
    }
    assert_eq!(highlight("draw solid delta")[2].1, Identifier);
}

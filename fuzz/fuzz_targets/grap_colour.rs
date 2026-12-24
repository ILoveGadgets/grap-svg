//! A colour from data: `render` and `render_svg_with` of one of `COLOUR_PROGRAMS`
//! (`copy thru { next at $1, $2 color "$3" }`, the same unquoted, and a circle's `fill`
//! unquoted and quoted) over two rows whose third field is the fuzzed cell. Input: a
//! form byte (modulo 4), then the cell, UTF-8.
//!
//! What it asserts, since a valid literal reaches the SVG as a paint (`red` as an RGB
//! triple, not the word) and so "no byte of the cell" cannot be checked byte by byte:
//!
//! - an `Ok` cell has a colour's shape (`colour_shape`: `#` and 3 or 6 hex digits, 3 to
//!   20 ASCII letters, or for the unquoted `fill` a number), so a cell with `;`, `(`,
//!   `<`, `"`, `:`, a space, `url(…)` or any other character never renders;
//! - an `Ok` draws the cell's colour as an RGB paint, and its SVG is balanced XML;
//! - `render` and `render_svg_with` agree, and are deterministic;
//! - every diagnostic is located in the program or at a field of the rows, and no
//!   message contains a cell holding `<` or `url(`.
//!
//! With `GRAP_FUZZ_STATS` set, it prints the share of its inputs that render `Ok`.
#![no_main]

use grap_fuzz::grap::{COLOUR_PROGRAMS, ColourRows, colour_located, colour_shape};
use grap_fuzz::invariants::{check_scene, check_xml_balanced};
use grap_fuzz::tally;
use grap_svg::{Item, Options, Paint, SvgOptions, render, render_svg_with};
use libfuzzer_sys::fuzz_target;

fn has_rgb(items: &[Item]) -> bool {
    items.iter().any(|i| match i {
        Item::Group { items, .. } => has_rgb(items),
        Item::Line { stroke, .. } => matches!(stroke.paint, Paint::Rgb(..)),
        Item::Path { stroke, fill, .. } | Item::Circle { stroke, fill, .. } => {
            stroke.iter().any(|s| matches!(s.paint, Paint::Rgb(..)))
                || matches!(fill, Some(Paint::Rgb(..)))
        }
        Item::Text { .. } => false,
    })
}

fuzz_target!(|data: &[u8]| {
    let Some((&form, cell)) = data.split_first() else {
        return;
    };
    let Ok(cell) = core::str::from_utf8(cell) else {
        return;
    };
    let program = COLOUR_PROGRAMS[usize::from(form % 4)];
    let rows = ColourRows(cell);
    let opts = Options::default();
    let out = render(program, &rows, &opts);
    tally(|| out.is_ok());
    let svg = render_svg_with(program, &rows, &SvgOptions::default(), &opts);
    assert_eq!(
        out.is_ok(),
        svg.is_ok(),
        "{cell:?}: render and render_svg_with differ"
    );
    assert_eq!(
        svg,
        render_svg_with(program, &rows, &SvgOptions::default(), &opts),
        "not deterministic"
    );
    let diagnostics = match (&out, &svg) {
        (Ok(o), Ok(s)) => {
            assert!(
                colour_shape(cell, form),
                "{program} rendered the cell {cell:?}"
            );
            if let Err(e) = check_scene(&o.value.scene) {
                panic!("{cell:?}: {e}");
            }
            assert!(
                has_rgb(&o.value.scene.items),
                "{cell:?}: no RGB paint drawn"
            );
            if let Err(e) = check_xml_balanced(&s.value) {
                panic!("{cell:?}: {e}");
            }
            o.warnings.iter().chain(&s.warnings).collect::<Vec<_>>()
        }
        (Err(a), Err(b)) => a.iter().chain(b).collect(),
        _ => unreachable!(),
    };
    let hostile = cell.contains('<') || cell.contains("url(");
    for d in diagnostics {
        if let Err(e) = colour_located(d, program) {
            panic!("{cell:?}: {e}");
        }
        assert!(!(hostile && d.message.contains(cell)), "{cell:?} in {d:?}");
    }
});

// libFuzzer's mutation, then the cell mended to UTF-8. The cell is a data field, never
// lexed, so no character of it is grap's to mend.
libfuzzer_sys::fuzz_mutator!(|data: &mut [u8], size: usize, max_size: usize, seed: u32| {
    grap_fuzz::mutate_with(data, size, max_size, seed, 1, |_, size, _| size)
});

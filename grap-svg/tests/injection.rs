//! Data injection (spec §5.2 and §10.3): cells holding braces, keywords, newlines,
//! quotes and grap statements, in each position a field can take in a `copy … thru`
//! template. Each gives the model of the same program with that one value, string or
//! name in place, or an error located at the field.

use grap_svg::{DataSource, Location, NoData, Rows, model_debug};

/// Spec §10.3's cells, and a plain name, so that one substitution in a name's
/// position succeeds.
const CELLS: &[&str] = &[
    "}",
    "{",
    "frame invis",
    "copy",
    "define",
    "sh",
    "print 1",
    "1; 2",
    "1 } frame invis {",
    "\"",
    "\\\"",
    "$1",
    "$$",
    "a\nb",
    "\r",
    "\x1b[31m",
    "#",
    "1e999",
    "\u{2212}3",
    ".5",
    "p50",
];

/// The cells that are numbers by the field grammar, as grap source writes them.
const NUMBERS: &[(&str, &str)] = &[("\u{2212}3", "-3"), (".5", "0.5")];

/// One row of one field, as a CSV reader would give it.
struct Cell(&'static str);

impl Rows for Cell {
    fn len(&self) -> u32 {
        1
    }

    fn width(&self, row: u32) -> u32 {
        u32::from(row == 0)
    }

    fn field(&self, row: u32, col: u32) -> &str {
        if (row, col) == (0, 0) { self.0 } else { "" }
    }
}

impl DataSource for Cell {
    fn default(&self) -> Option<&dyn Rows> {
        Some(self)
    }
}

/// A position: the template, and the program it must equal with the cell in place,
/// if the cell can stand there.
struct Position {
    name: &'static str,
    template: &'static str,
    reference: fn(&str) -> Option<String>,
}

const POSITIONS: &[Position] = &[
    Position {
        name: "$1 as a number",
        template: "copy thru { next at $1, 2 }",
        reference: |cell| {
            NUMBERS
                .iter()
                .find(|(c, _)| *c == cell)
                .map(|(_, n)| format!("next at {n}, 2"))
        },
    },
    Position {
        name: "$1 as a line name",
        // Only the plain name is a name that is not a keyword.
        template: "copy thru { next $1 at 1, 2 }",
        reference: |cell| (cell == "p50").then(|| String::from("next p50 at 1, 2")),
    },
    Position {
        name: "\"$1\" in a string",
        template: "copy thru { plot \"v=$1\" at 1, 1 }",
        reference: |_| Some(String::from("plot \"X\" at 1, 1")),
    },
    Position {
        name: "\"$1\" as a colour",
        // No cell is a colour, so each is grap.bad-colour at its field.
        template: "copy thru { line from 0,0 to 1,1 color \"$1\" }",
        reference: |_| None,
    },
    Position {
        name: "$1 as a colour",
        template: "copy thru { line from 0,0 to 1,1 color $1 }",
        reference: |_| None,
    },
    Position {
        name: "$1 as a fill",
        // A number is a shade, and only 0.5 is one in [0, 1].
        template: "copy thru { circle at 1, 1 fill $1 }",
        reference: |cell| (cell == ".5").then(|| String::from("circle at 1, 1 fill 0.5")),
    },
    Position {
        name: "math \"$1\"",
        template: "copy thru { plot math \"$1\" at 1, 1 }",
        reference: |_| Some(String::from("plot math \"$1\" at 1, 1")),
    },
];

const FIELD: Location = Location::Data {
    name: None,
    row: 0,
    field: 0,
};

#[test]
fn each_cell_in_each_position() {
    for p in POSITIONS {
        for &cell in CELLS {
            let what = format!("{cell:?} in {}", p.name);
            match (model_debug(p.template, &Cell(cell)), (p.reference)(cell)) {
                (Ok(m), Some(reference)) => {
                    let mut want = model_debug(&reference, &NoData)
                        .unwrap_or_else(|d| panic!("{reference:?}: {d:?}"));
                    // In a string the cell is the value, after the template's text.
                    want = want.replace("\"X\"", &format!("{:?}", format!("v={cell}")));
                    want.push_str("used default data\n");
                    assert_eq!(m, want, "{what}");
                }
                (Ok(m), None) => panic!("{what} should be an error, but gave\n{m}"),
                (Err(d), Some(_)) => panic!("{what} should give a model: {d:?}"),
                (Err(d), None) => {
                    let last = d.last().unwrap();
                    assert_eq!(last.location, FIELD, "{what}: {d:?}");
                    if p.name.contains("colour") || p.name.contains("fill") {
                        // A colour value is checked by the colour grammar alone.
                        assert_eq!(last.code.0, "grap.bad-colour", "{what}: {d:?}");
                    }
                    assert!(
                        [
                            "grap.data-not-number",
                            "grap.syntax",
                            "grap.not-finite",
                            "grap.data-empty",
                            "grap.bad-colour"
                        ]
                        .contains(&last.code.0),
                        "{what}: {d:?}"
                    );
                }
            }
        }
    }
}

/// The cells that a raw row of the source can hold as one field: no space, tab,
/// quote or line break, and not the terminator.
fn raw_cells() -> impl Iterator<Item = &'static str> {
    CELLS
        .iter()
        .copied()
        .filter(|c| !c.contains([' ', '\t', '"', '\n', '\r']) && *c != "E")
}

#[test]
fn raw_rows_follow_the_same_rules() {
    // The lines after a `copy until`, and an inline block: an error is at the field's
    // span in the source, and a value gives the same model as from a data source.
    for p in POSITIONS {
        let body = p.template.strip_prefix("copy ").unwrap();
        for cell in raw_cells() {
            let what = format!("raw {cell:?} in {}", p.name);
            for source in [
                format!("copy until \"E\" {body}\n{cell}\nE\n"),
                format!("data \"r\"\n{cell}\nend \"r\"\ncopy \"r\" {body}\n"),
            ] {
                let sourced = model_debug(p.template, &Cell(cell));
                match (model_debug(&source, &NoData), sourced) {
                    (Ok(m), Ok(s)) => {
                        assert_eq!(m, s.replace("used default data\n", ""), "{what}")
                    }
                    (Err(d), Err(_)) => {
                        let start = source.find(&format!("\n{cell}\n")).unwrap() as u32 + 1;
                        let last = d.last().unwrap();
                        assert!(
                            matches!(&last.location, Location::Source { span, .. }
                                if (span.start, span.end) == (start, start + cell.len() as u32)),
                            "{what}: {source:?}: {d:?}"
                        );
                    }
                    (m, s) => panic!("{what}: {source:?} gave {m:?}, the data source {s:?}"),
                }
            }
        }
    }
}

#[test]
fn a_cell_never_adds_a_statement() {
    // Even where the program fails, nothing in the cell ran: no `print` note, no frame
    // change, no definition.
    for &cell in CELLS {
        for p in POSITIONS {
            if let Ok(m) = model_debug(p.template, &Cell(cell)) {
                assert!(!m.contains("note grap.print"), "{cell:?}: {m}");
                assert!(m.starts_with("frame ht 2 wid 3 "), "{cell:?}: {m}");
                assert!(!m.contains("invis left"), "{cell:?}: {m}");
            }
        }
    }
}

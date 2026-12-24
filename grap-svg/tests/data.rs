//! Data: `copy`, inline blocks, and the substitution of fields by value (spec §5).

use grap_svg::{
    DataSource, Diagnostic, Location, NoData, Origin, Rows, Severity, Span, TextRows, model_debug,
};

/// Rows given field by field, as a CSV reader would give them.
struct Cells(Vec<Vec<String>>);

impl Cells {
    fn new(rows: &[&[&str]]) -> Cells {
        Cells(
            rows.iter()
                .map(|r| r.iter().map(|f| String::from(*f)).collect())
                .collect(),
        )
    }
}

impl Rows for Cells {
    fn len(&self) -> u32 {
        self.0.len() as u32
    }

    fn width(&self, row: u32) -> u32 {
        self.0.get(row as usize).map_or(0, |r| r.len() as u32)
    }

    fn field(&self, row: u32, col: u32) -> &str {
        self.0
            .get(row as usize)
            .and_then(|r| r.get(col as usize))
            .map_or("", String::as_str)
    }
}

/// A default source and named ones.
struct Source {
    default: Option<Box<dyn Rows>>,
    named: Vec<(&'static str, Box<dyn Rows>)>,
}

impl Source {
    fn text(rows: &str) -> Source {
        Source {
            default: Some(Box::new(TextRows::from_whitespace(rows))),
            named: Vec::new(),
        }
    }

    fn cells(rows: &[&[&str]]) -> Source {
        Source {
            default: Some(Box::new(Cells::new(rows))),
            named: Vec::new(),
        }
    }

    fn named(name: &'static str, rows: &str) -> Source {
        Source {
            default: None,
            named: vec![(name, Box::new(TextRows::from_whitespace(rows)))],
        }
    }
}

impl DataSource for Source {
    fn default(&self) -> Option<&dyn Rows> {
        self.default.as_deref()
    }

    fn named(&self, name: &str) -> Option<&dyn Rows> {
        self.named
            .iter()
            .find(|(n, _)| *n == name)
            .map(|(_, r)| r.as_ref())
    }
}

fn model(source: &str, data: &dyn DataSource) -> String {
    model_debug(source, data).unwrap_or_else(|d| panic!("{source:?}: {d:?}"))
}

fn errors(source: &str, data: &dyn DataSource) -> Vec<Diagnostic> {
    match model_debug(source, data) {
        Ok(m) => panic!("{source:?} should fail, but gave\n{m}"),
        Err(d) => d,
    }
}

/// The lines of the model that are marks.
fn marks(m: &str) -> Vec<&str> {
    m.lines()
        .filter(|l| l.starts_with("line ") || l.starts_with("text "))
        .collect()
}

fn field(row: u32, field: u32) -> Location {
    Location::Data {
        name: None,
        row,
        field,
    }
}

#[test]
fn default_copy() {
    let m = model("copy thru { next at $1, $2 }", &Source::text("1 2\n3 4\n"));
    assert_eq!(marks(&m), ["line 0 invis bullet: 1,2 3,4"]);
    assert!(m.contains("used default data\n"), "{m}");
}

#[test]
fn series_by_name() {
    let m = model(
        "draw a solid\ncopy thru { next $1 at $2, $3 }",
        &Source::text("a 1 2\nb 3 4\n"),
    );
    assert_eq!(
        marks(&m),
        ["line 0 solid nomarker: 1,2", "line 1 invis bullet: 3,4"]
    );
}

#[test]
fn inline_block() {
    let m = model(
        "data \"r\"\n1 2\nend \"r\"\ncopy \"r\" thru { next at $1,$2 }",
        &NoData,
    );
    assert_eq!(marks(&m), ["line 0 invis bullet: 1,2"]);
    assert!(!m.contains("used default data"), "{m}");
}

#[test]
fn inline_block_wins_over_named() {
    let source = "data \"n\"\n5 6\nend \"n\"\ncopy \"n\" thru { next at $1,$2 }";
    let m = model(source, &Source::named("n", "1 2"));
    assert_eq!(marks(&m), ["line 0 invis bullet: 5,6"]);
    // Before the block has run, the name is the source's.
    let m = model(
        "copy \"n\" thru { next at $1,$2 }\ndata \"n\"\n5 6\nend \"n\"",
        &Source::named("n", "1 2"),
    );
    assert_eq!(marks(&m), ["line 0 invis bullet: 1,2"]);
    assert!(!m.contains("used default data"), "{m}");
}

#[test]
fn copy_no_thru() {
    let m = model("copy", &Source::text("1 2 3\n"));
    assert_eq!(marks(&m), ["line 0 invis bullet: 1,2 1,3"]);
    let m = model("copy until \"E\"\n1 \u{2212}2\n3 4\nE\n", &NoData);
    assert_eq!(marks(&m), ["line 0 invis bullet: 1,-2 3,4"]);
}

#[test]
fn until_named() {
    let m = model(
        "copy \"n\" until \"STOP\" thru { next at $1, $2 }",
        &Source::named("n", "1 1\n2 2\nSTOP\n3 3\n"),
    );
    assert_eq!(marks(&m), ["line 0 invis bullet: 1,1 2,2"]);
}

#[test]
fn until_raw_rows() {
    let m = model(
        "copy until \"E\" thru { next at $1, $2 }\n1 2\n3 4\nE\nnext at 5, 6",
        &NoData,
    );
    assert_eq!(marks(&m), ["line 0 invis bullet: 1,2 3,4 5,6"]);
}

#[test]
fn injection() {
    let template = "copy thru { plot \"$1\" at 1, 1 }";
    let plain = model("plot \"X\" at 1, 1", &NoData);
    for cell in [
        "1 } frame invis {",
        "\"",
        "a\nb",
        "copy",
        "$2",
        "define x { }",
        "math \"y\"",
    ] {
        let m = model(template, &Source::cells(&[&[cell, "2"]]));
        let want = plain.replace("\"X\"", &format!("{cell:?}")) + "used default data\n";
        assert_eq!(m, want, "{cell:?}");
    }
}

#[test]
fn bare_field_is_one_token() {
    // A field that would be code, used bare, is one string token, and refused as a
    // value rather than run.
    let d = errors(
        "copy thru { next at 1, $1 }",
        &Source::cells(&[&["1 } frame invis {"]]),
    );
    assert_eq!(d.last().unwrap().code.0, "grap.data-not-number", "{d:?}");
    assert_eq!(d.last().unwrap().location, field(0, 0));
    // A keyword in a field is a string, not the keyword.
    let d = errors(
        "copy thru { next $1 at 1, 1 }",
        &Source::cells(&[&["frame"]]),
    );
    assert_eq!(d.last().unwrap().location, field(0, 0), "{d:?}");
}

#[test]
fn word_field_names_a_variable() {
    let m = model(
        "k = 7\ncopy thru { next at $1, $2 }",
        &Source::text("k 2\n"),
    );
    assert_eq!(marks(&m), ["line 0 invis bullet: 7,2"]);
    let d = errors("copy thru { next at $1, $2 }", &Source::text("1 2\nzz 3\n"));
    assert_eq!(d.last().unwrap().code.0, "grap.data-not-number", "{d:?}");
    assert_eq!(d.last().unwrap().location, field(1, 0));
}

#[test]
fn string_in_numeric() {
    let d = errors("copy thru { next at $1, 1 }", &Source::text("abc\n"));
    let last = d.last().unwrap();
    assert_eq!(last.code.0, "grap.data-not-number", "{d:?}");
    assert_eq!(last.location, field(0, 0));
    // In arithmetic, too.
    let d = errors("copy thru { next at $1 + 1, 1 }", &Source::text("abc\n"));
    assert_eq!(d.last().unwrap().code.0, "grap.data-not-number", "{d:?}");
    // And in a number line.
    let d = errors("copy", &Source::text("1 abc\n"));
    assert_eq!(d.last().unwrap().code.0, "grap.data-not-number", "{d:?}");
    assert_eq!(d.last().unwrap().location, field(0, 1));
}

#[test]
fn empty_field() {
    let d = errors(
        "copy thru { next at $1, $2 }",
        &Source::cells(&[&["1", "2"], &["", "3"]]),
    );
    let last = d.last().unwrap();
    assert_eq!(last.code.0, "grap.data-empty", "{d:?}");
    assert_eq!(last.location, field(1, 0));
    let d = errors("copy", &Source::cells(&[&["1", " "]]));
    assert_eq!(d.last().unwrap().code.0, "grap.data-empty", "{d:?}");
    assert_eq!(d.last().unwrap().location, field(0, 1));
}

#[test]
fn math_field() {
    let m = model(
        "copy thru { plot math \"$1\" at 1,1 }",
        &Source::text("x^2\n"),
    );
    assert_eq!(marks(&m), ["text 1,1: \"$1\" math 10pt"]);
}

#[test]
fn errors_in_a_row_are_at_the_field() {
    // A parse error at a data token is at its field.
    let d = errors("copy thru { next at $1 $2 }", &Source::text("1 2\n"));
    assert_eq!(d.last().unwrap().code.0, "grap.syntax", "{d:?}");
    assert_eq!(d.last().unwrap().location, field(0, 1));
    // A missing field is at the `$n`.
    let d = errors("copy thru { next at $1, $3 }", &Source::text("1 2\n"));
    assert_eq!(d.last().unwrap().code.0, "grap.missing-field", "{d:?}");
    // A row of one field is a y at x = its count (Faber's grap); a bad field is still
    // at its place.
    let m = model("copy", &Source::text("1\n4\n"));
    assert_eq!(marks(&m), ["line 0 invis bullet: 0,1 1,4"]);
    let d = errors("copy", &Source::text("1\nx\n"));
    assert_eq!(d.last().unwrap().code.0, "grap.data-not-number", "{d:?}");
    assert_eq!(d.last().unwrap().location, field(1, 0));
}

#[test]
fn coord_names_in_rows() {
    let m = model(
        "coord c x 0, 10\ncopy thru { next at c $1, $2 }",
        &Source::text("1 2\n"),
    );
    assert_eq!(marks(&m), ["line 0 invis bullet: #1:1,2"]);
}

#[test]
fn nested_copy() {
    let m = model(
        "copy thru { copy thru { next at $1, 9 } }",
        &Source::text("1\n2\n"),
    );
    // The inner template's `$1` is the outer row's field, and the inner copy reads the
    // default rows again.
    assert_eq!(marks(&m), ["line 0 invis bullet: 1,9 1,9 2,9 2,9"]);
}

#[test]
fn empty_copy_warns() {
    let m = model("copy thru { next at $1, $2 }", &Source::text(""));
    assert!(
        m.lines()
            .any(|l| l.starts_with("warning grap.empty-data 0..28")),
        "{m}"
    );
    let d = Source::text("");
    let found = model_debug("copy\ncopy", &d).unwrap();
    assert_eq!(found.matches("grap.empty-data").count(), 2, "{found}");
}

#[test]
fn resolution_errors() {
    let d = errors("frame\ncopy", &NoData);
    assert_eq!(d.last().unwrap().code.0, "grap.no-data", "{d:?}");
    let d = errors("copy \"zz\" thru { }", &Source::text("1 2"));
    assert_eq!(d.last().unwrap().code.0, "grap.unknown-data", "{d:?}");
    assert_eq!(d.last().unwrap().severity, Severity::Error);
}

#[test]
fn later_block_replaces_earlier() {
    let m = model(
        "data \"n\"\n1 1\nend \"n\"\ndata \"n\"\n2 2\nend \"n\"\ncopy \"n\"",
        &NoData,
    );
    assert_eq!(marks(&m), ["line 0 invis bullet: 2,2"]);
    let m = model(
        "for i from 1 to 3 do {\ndata \"r\"\n1 2\nend \"r\"\n}\ncopy \"r\"",
        &NoData,
    );
    assert_eq!(marks(&m), ["line 0 invis bullet: 1,2"]);
}

fn at(start: usize, end: usize) -> Location {
    Location::Source {
        origin: Origin(0),
        span: Span {
            start: start as u32,
            end: end as u32,
        },
    }
}

#[test]
fn raw_fields_are_data() {
    // From an inline block and from `copy until` lines, a field that the field grammar
    // makes a string is refused as a value at its span, as one from a data source is.
    for (cell, code) in [
        ("\"\"", "grap.data-empty"),
        ("1e+", "grap.data-not-number"),
        ("~", "grap.data-not-number"),
        ("a-b", "grap.data-not-number"),
    ] {
        for source in [
            format!("data \"r\"\n{cell} 2\nend \"r\"\ncopy \"r\" thru {{ next at $1, $2 }}"),
            format!("copy until \"E\" thru {{ next at $1, $2 }}\n{cell} 2\nE"),
        ] {
            let d = errors(&source, &NoData);
            let start = source.find(&format!("\n{cell} ")).unwrap() + 1;
            let last = d.last().unwrap();
            assert_eq!(last.code.0, code, "{source:?}: {d:?}");
            assert_eq!(last.location, at(start, start + cell.len()), "{source:?}");
        }
    }
}

#[test]
fn raw_word_is_only_a_name() {
    // `sin` from a raw row is a name, not a call, just as from a data source.
    let raw = errors(
        "copy until \"E\" thru { next at $1(1), 1 }\nsin\nE",
        &NoData,
    );
    let sourced = errors("copy thru { next at $1(1), 1 }", &Source::text("sin"));
    assert_eq!(raw.last().unwrap().code.0, "grap.syntax", "{raw:?}");
    assert_eq!(raw.last().unwrap().code, sourced.last().unwrap().code);
    assert_eq!(raw.last().unwrap().message, sourced.last().unwrap().message);
}

#[test]
fn data_word_is_never_a_coordinate_system() {
    let template = "coord c x 0, 10\ncopy thru { next at $1 - 1, 2 }";
    // `c` is `Sub(Var c, 1)`, not the system `c` with x = -1.
    let d = errors(template, &Source::text("c\n"));
    assert_eq!(d.last().unwrap().code.0, "grap.data-not-number", "{d:?}");
    assert_eq!(d.last().unwrap().location, field(0, 0));
    let m = model(&format!("c = 5\n{template}"), &Source::text("c\n"));
    assert_eq!(marks(&m), ["line 0 invis bullet: 4,2"]);
}

#[test]
fn named_source_locations() {
    let d = errors(
        "copy \"n\" thru { next at $1, $2 }",
        &Source::named("n", "1 2\n3 x\n"),
    );
    assert_eq!(
        d.last().unwrap().location,
        Location::Data {
            name: Some(String::from("n")),
            row: 1,
            field: 1,
        },
        "{d:?}"
    );
}

#[test]
fn until_on_an_inline_block() {
    let m = model(
        "data \"b\"\n1 1\nSTOP\n2 2\nend \"b\"\ncopy \"b\" until \"STOP\"",
        &NoData,
    );
    assert_eq!(marks(&m), ["line 0 invis bullet: 1,1"]);
}

#[test]
fn wide_row_is_bounded_by_the_template() {
    // One row of 100,000 fields, copied again and again through a template that reads
    // none of them: each row costs what the template does, so the loop reaches
    // `limit.steps` quickly. Measured: 0.04 s in release and 0.3 s in debug.
    let width = 100_000;
    let row: Vec<String> = (0..width).map(|i| i.to_string()).collect();
    let data = Source {
        default: Some(Box::new(Cells(vec![row]))),
        named: Vec::new(),
    };
    let start = std::time::Instant::now();
    let d = errors("for i from 1 to 1e9 do { copy thru { } }", &data);
    let elapsed = start.elapsed();
    assert_eq!(d.last().unwrap().code.0, "limit.steps", "{d:?}");
    let bound = if cfg!(debug_assertions) { 5.0 } else { 2.0 };
    assert!(elapsed.as_secs_f64() < bound, "{elapsed:?}");
}

#[test]
fn wide_row_without_thru_counts_items() {
    let row: Vec<String> = (0..200_000).map(|i| i.to_string()).collect();
    let data = Source {
        default: Some(Box::new(Cells(vec![row]))),
        named: Vec::new(),
    };
    let d = errors("copy", &data);
    assert_eq!(d.last().unwrap().code.0, "limit.items", "{d:?}");
}

#[test]
fn same_named_blocks_in_a_loop() {
    let source = "for i from 1 to 3 do {\ndata \"a\"\n1 1\nend \"a\"\ndata \"a\"\n2 2\nend \"a\"\ncopy \"a\"\n}";
    let m = model(source, &NoData);
    assert_eq!(marks(&m), ["line 0 invis bullet: 2,2 2,2 2,2"]);
}

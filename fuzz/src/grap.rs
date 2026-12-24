//! What the grap targets share: the decoding of their inputs, the mending of grap's
//! bad characters, the limits `grap_limits` reads, and `grap_colour`'s programs and
//! the oracle of what cell may render.

use crate::invariants::{check_render, check_render_no_data};
use crate::limits_from;
use grap_svg::{DataSource, Diagnostic, Limits, Location, NoData, Options, Origin, Rows, TextRows};

/// A grap pipeline input: UTF-8, the source, then a NUL and the rows of the default data
/// source in grap's whitespace format. With no NUL there is no data source at all.
pub struct GrapInput<'a> {
    /// The program, `Origin(0)`.
    pub source: &'a str,
    /// The default data's text, if there is a data source.
    pub rows: Option<&'a str>,
}

impl<'a> GrapInput<'a> {
    /// `data` decoded, or `None` if it is not UTF-8.
    pub fn decode(data: &'a [u8]) -> Option<GrapInput<'a>> {
        let text = core::str::from_utf8(data).ok()?;
        Some(match text.split_once('\0') {
            Some((source, rows)) => GrapInput {
                source,
                rows: Some(rows),
            },
            None => GrapInput {
                source: text,
                rows: None,
            },
        })
    }

    /// `f` of the data source: the rows as the default one, or [`NoData`] with none.
    pub fn with_data<R>(&self, f: impl FnOnce(&dyn DataSource) -> R) -> R {
        match self.rows {
            Some(rows) => f(&DefaultRows(TextRows::from_whitespace(rows))),
            None => f(&NoData),
        }
    }

    /// `check_render` of the source over the rows, or `check_render_no_data` with none.
    pub fn check(&self, opts: &Options) -> Result<(), String> {
        match self.rows {
            Some(rows) => check_render(self.source, rows, opts),
            None => check_render_no_data(self.source, opts),
        }
    }
}

/// A data source of the default rows alone.
pub struct DefaultRows(pub TextRows);

impl DataSource for DefaultRows {
    fn default(&self) -> Option<&dyn Rows> {
        Some(&self.0)
    }
}

/// What stands in for a character grap's lexer refuses, chosen by the character.
const GRAP_MENDS: &[u8] = b"abxyz0123+-*/=(),{} ";

/// Whether grap's lexer refuses `c` as `grap.bad-char` wherever it stands outside a
/// string and a comment. Names are ASCII, so every other character is refused. `\`,
/// `.`, `$`, `&` and `|` are taken here, though on their own they are refused, since in
/// `\` at a line's end, a number, `$1`, `&&` and `||` they are grap.
pub fn is_grap_bad_char(c: char) -> bool {
    !(c.is_ascii_alphanumeric() || "_ \t\r\n#;\"$.\\+-*/%^=<>!(),{}&|".contains(c))
}

/// Replaces each character after `header` that grap's lexer refuses with one it takes,
/// chosen by the character, and returns the new size, which is never larger. Only the
/// program is mended: the rows after its first NUL are data, which take any character.
/// A string (from a quote to the next unescaped quote, or to the line's end) and a
/// comment (`#` to the line's end) are left alone, since the lexer takes any character
/// there. A `\` outside a string is mended unless it ends its line.
pub fn mend_grap_bad_chars(data: &mut [u8], size: usize, header: usize) -> usize {
    #[derive(PartialEq)]
    enum At {
        Code,
        Str,
        Comment,
    }
    let head = header.min(size);
    let Ok(text) = core::str::from_utf8(&data[head..size]) else {
        return size;
    };
    let (program, rest) = text.split_at(text.find('\0').unwrap_or(text.len()));
    let mut out = Vec::with_capacity(text.len());
    let mut at = At::Code;
    let mut chars = program.char_indices().peekable();
    let keep = |out: &mut Vec<u8>, c: char| {
        let mut buf = [0; 4];
        out.extend_from_slice(c.encode_utf8(&mut buf).as_bytes());
    };
    while let Some((i, c)) = chars.next() {
        match at {
            At::Str => {
                keep(&mut out, c);
                match c {
                    '\\' if matches!(chars.peek(), Some((_, '"' | '\\'))) => {
                        let (_, e) = chars.next().unwrap_or_default();
                        keep(&mut out, e);
                    }
                    '"' | '\n' | '\r' => at = At::Code,
                    _ => {}
                }
            }
            At::Comment => {
                keep(&mut out, c);
                if c == '\n' {
                    at = At::Code;
                }
            }
            At::Code => {
                let after = &program[i + c.len_utf8()..];
                let ends_line = after.starts_with('\n') || after.starts_with("\r\n");
                let bad = is_grap_bad_char(c) || (c == '\\' && !ends_line);
                if bad {
                    out.push(GRAP_MENDS[(c as usize) % GRAP_MENDS.len()]);
                } else {
                    keep(&mut out, c);
                    match c {
                        '"' => at = At::Str,
                        '#' => at = At::Comment,
                        _ => {}
                    }
                }
            }
        }
    }
    out.extend_from_slice(rest.as_bytes());
    data[head..head + out.len()].copy_from_slice(&out);
    head + out.len()
}

/// The limits `grap_limits` reads: [`limits_from`]'s, with `max_steps` too taken
/// modulo one more than its default, since grap, unlike eqn, reads it. A loop that a
/// caller allows four billion steps runs four billion times, which is the caller's
/// choice and not a defect, and would only time the fuzzer out.
pub fn grap_limits_from(data: &[u8]) -> Option<(Limits, &[u8])> {
    let (mut limits, rest) = limits_from(data)?;
    limits.max_steps %= Limits::default().max_steps + 1;
    Some((limits, rest))
}

/// `grap_colour`'s programs, by its form byte (modulo 4): the cell as a quoted
/// `color`, an unquoted one, an unquoted `fill` and a quoted `fill`.
pub const COLOUR_PROGRAMS: [&str; 4] = [
    "copy thru { next at $1, $2 color \"$3\" }",
    "copy thru { next at $1, $2 color $3 }",
    "copy thru { circle at $1, $2 fill $3 }",
    "copy thru { circle at $1, $2 fill \"$3\" }",
];

/// The default data of `grap_colour`: two rows, `1 2 CELL` and `2 3 CELL`, so that the
/// second point's step is drawn in the cell's colour. Its own [`Rows`], so that the
/// cell is one field, whatever it holds.
pub struct ColourRows<'a>(pub &'a str);

impl Rows for ColourRows<'_> {
    fn len(&self) -> u32 {
        2
    }

    fn width(&self, row: u32) -> u32 {
        if row < 2 { 3 } else { 0 }
    }

    fn field(&self, row: u32, col: u32) -> &str {
        match (row, col) {
            (0, 0) => "1",
            (0, 1) | (1, 0) => "2",
            (1, 1) => "3",
            (0 | 1, 2) => self.0,
            _ => "",
        }
    }
}

impl DataSource for ColourRows<'_> {
    fn default(&self) -> Option<&dyn Rows> {
        Some(self)
    }
}

/// Whether `cell` has the shape of a colour for `form`'s program, an oracle wider than
/// the grammar and independent of it: `#` and three or six hex digits, or 3 to 20 ASCII
/// letters (the CSS names are 3 to 20 letters long), or for the unquoted `fill` a
/// number, of digits, `.`, `e`, `E`, signs and U+2212; for the unquoted forms, after
/// the spaces and tabs at its ends, which grap trims from a field that is not in a
/// string. A cell `render` takes must have it, so no other character reaches the
/// output.
pub fn colour_shape(cell: &str, form: u8) -> bool {
    // An unquoted field is trimmed of spaces and tabs (`expand::field_token`).
    let cell = if matches!(form % 4, 1 | 2) {
        cell.trim_matches([' ', '\t'])
    } else {
        cell
    };
    let b = cell.as_bytes();
    let hex = matches!(b, [b'#', rest @ ..]
        if (rest.len() == 3 || rest.len() == 6) && rest.iter().all(u8::is_ascii_hexdigit));
    let name = (3..=20).contains(&b.len()) && b.iter().all(u8::is_ascii_alphabetic);
    let number = form % 4 == 2
        && !cell.is_empty()
        && cell
            .chars()
            .all(|c| c.is_ascii_digit() || ".eE+-\u{2212}".contains(c));
    hex || name || number
}

/// A diagnostic of `grap_colour`'s render: located in the program, on its char
/// boundaries, or at a field of [`ColourRows`]; and with no control character in its
/// message.
pub fn colour_located(d: &Diagnostic, program: &str) -> Result<(), String> {
    if d.message.chars().any(char::is_control) {
        return Err(format!("a control character in the message of {d:?}"));
    }
    match &d.location {
        Location::Source { origin, span } => {
            let (s, e) = (span.start as usize, span.end as usize);
            let ok = *origin == Origin(0)
                && s <= e
                && e <= program.len()
                && program.is_char_boundary(s)
                && program.is_char_boundary(e);
            if ok {
                Ok(())
            } else {
                Err(format!("badly located in the program: {d:?}"))
            }
        }
        Location::Data { name, row, field } => {
            if name.is_none() && *row < 2 && *field < 3 {
                Ok(())
            } else {
                Err(format!("not at a field of the data: {d:?}"))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use grap_svg::{Item, Paint, SvgOptions, check, highlight, render, render_svg_with};

    #[test]
    fn a_grap_input_splits_at_the_first_nul() {
        let g = GrapInput::decode(b"copy thru { next at $1, $2 }\x001 2\x003").unwrap();
        assert_eq!(g.source, "copy thru { next at $1, $2 }");
        assert_eq!(g.rows, Some("1 2\x003"));
        let g = GrapInput::decode(b"frame").unwrap();
        assert_eq!((g.source, g.rows), ("frame", None));
        assert!(GrapInput::decode(b"\xff").is_none());
        assert!(g.check(&Options::default()).is_ok());
    }

    #[test]
    fn the_bad_char_predicate_is_the_lexers() {
        // Every character but those that are grap only beside another.
        for c in (0u8..0x80)
            .map(char::from)
            .chain(['é', '☃', '\u{2212}', '\u{feff}'])
        {
            if "\"\\.$&|".contains(c) {
                continue;
            }
            let error = highlight(&c.to_string())
                .first()
                .is_some_and(|(_, k)| *k == grap_svg::TokenClass::Error);
            assert_eq!(is_grap_bad_char(c), error, "{c:?}");
        }
    }

    #[test]
    fn grap_mending_replaces_only_bad_characters() {
        let input = "\u{1}frame ~ \u{2603} @ \\x \"q~\\\"@\" # c~@\nnext at 1, 2 ` \"s~\n\
                     line from 0,0 to 1,1 \\\n\0rows ~ \u{2603}";
        let mut data = input.as_bytes().to_vec();
        let len = data.len();
        let n = mend_grap_bad_chars(&mut data, len, 1);
        let text = core::str::from_utf8(&data[1..n]).unwrap();
        assert_eq!(data[0], 1);
        let (program, rows) = text.split_once('\0').unwrap();
        // The rows are data, left as they are.
        assert_eq!(rows, "rows ~ \u{2603}");
        assert!(
            check(program).iter().all(|d| d.code.0 != "grap.bad-char"),
            "{program:?}: {:?}",
            check(program)
        );
        // In a string (an escaped quote does not end it), in a comment, and in a string
        // left open to the line's end, a character is left as it is.
        assert!(program.contains("\"q~\\\"@\""), "{program:?}");
        assert!(program.contains("# c~@\n"), "{program:?}");
        assert!(program.contains("\"s~\n"), "{program:?}");
        // A continuation is kept.
        assert!(program.ends_with("1,1 \\\n"), "{program:?}");
        assert!(!program.starts_with("frame ~"), "{program:?}");
    }

    #[test]
    fn the_grap_dictionary_has_every_keyword() {
        let dict = include_str!("../grap.dict");
        for k in grap_svg::lex::KEYWORDS {
            assert!(
                dict.lines().any(|l| l == format!("\"{k}\"")),
                "{k} is not in fuzz/grap.dict: run python3 -I fuzz/seed.py"
            );
        }
    }

    #[test]
    fn grap_limits_bound_the_steps() {
        let mut data = Vec::new();
        for v in [7u32, u32::MAX, u32::MAX, 5, 100, 9] {
            data.extend(v.to_le_bytes());
        }
        let (l, rest) = grap_limits_from(&data).unwrap();
        assert!(rest.is_empty());
        let d = Limits::default();
        assert_eq!(l.max_steps, u64::from(u32::MAX) % (d.max_steps + 1));
        assert!(l.max_steps <= d.max_steps);
        assert_eq!(
            (l.max_tokens, l.max_depth, l.max_input_bytes),
            (7, u32::MAX, 9)
        );
    }

    /// Every leaf paint of a scene's items, strokes and fills.
    fn rgb_leaves(items: &[Item], out: &mut Vec<Paint>) {
        for i in items {
            match i {
                Item::Group { items, .. } => rgb_leaves(items, out),
                Item::Line { stroke, .. } => out.push(stroke.paint),
                Item::Path { stroke, fill, .. } | Item::Circle { stroke, fill, .. } => {
                    out.extend(stroke.iter().map(|s| s.paint));
                    out.extend(*fill);
                }
                Item::Text { .. } => {}
            }
        }
    }

    #[test]
    fn colour_programs_render_a_valid_cell_and_refuse_the_rest() {
        let opts = Options::default();
        for (form, program) in COLOUR_PROGRAMS.iter().enumerate() {
            let form = form as u8;
            let mut good = vec!["red", "#abc", "#A1b2C3", "LightGoldenrodYellow"];
            if form == 2 {
                good.push("0.25");
            }
            for cell in good {
                assert!(colour_shape(cell, form), "{cell}");
                let rows = ColourRows(cell);
                let out = render(program, &rows, &opts)
                    .unwrap_or_else(|e| panic!("{program} {cell}: {e:?}"));
                let mut paints = Vec::new();
                rgb_leaves(&out.value.scene.items, &mut paints);
                assert!(
                    paints.iter().any(|p| matches!(p, Paint::Rgb(..))),
                    "{program} {cell}: {paints:?}"
                );
                assert!(render_svg_with(program, &rows, &SvgOptions::default(), &opts).is_ok());
            }
            for cell in [
                "red;stroke:url(x)",
                "url(#x)",
                "<b>",
                "re\"d",
                "r ed",
                "",
                "#abcd",
                "notacolour",
                "fg",
            ] {
                let errs = render(program, &ColourRows(cell), &opts)
                    .err()
                    .unwrap_or_else(|| panic!("{program} {cell:?} rendered"));
                for d in &errs {
                    colour_located(d, program).unwrap();
                }
            }
        }
        assert!(!colour_shape("0.25", 0) && !colour_shape("0.25", 3));
        // Unquoted, a field is trimmed of spaces and tabs; in a string, it is not.
        for (form, ok) in [(0, false), (1, true), (2, true), (3, false)] {
            let cell = " red\t";
            assert_eq!(colour_shape(cell, form), ok);
            let rows = ColourRows(cell);
            let out = render(COLOUR_PROGRAMS[usize::from(form)], &rows, &opts);
            assert_eq!(out.is_ok(), ok, "{form}: {out:?}");
        }
    }
}

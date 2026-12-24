//! The data a grap program reads: rows of text fields, by number, from the default
//! source or a named one.

use alloc::string::String;
use alloc::vec::Vec;

/// A table of rows of text fields, counted from zero.
pub trait Rows {
    /// The number of rows.
    fn len(&self) -> u32;

    /// Whether there are no rows.
    fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// The number of fields in `row`; 0 for a row that does not exist.
    fn width(&self, row: u32) -> u32;

    /// The field at `row` and `col`; `""` when either is out of range.
    fn field(&self, row: u32, col: u32) -> &str;
}

/// Where a program's data comes from: the default source, and any named ones.
pub trait DataSource {
    /// The default data, or `None` if there is none.
    fn default(&self) -> Option<&dyn Rows>;

    /// The data called `name`, or `None` if there is none. The default answer is none.
    fn named(&self, _name: &str) -> Option<&dyn Rows> {
        None
    }
}

/// A [`DataSource`] with no data at all.
#[derive(Debug, Clone, Copy)]
pub struct NoData;

impl DataSource for NoData {
    fn default(&self) -> Option<&dyn Rows> {
        None
    }
}

/// Rows read from text in grap's traditional format.
///
/// Each line is a row and empty lines are skipped. A field is a run of characters other
/// than a space or a tab, or a `"…"` with its quotes removed and no escapes. A `\r`
/// before the newline is dropped.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct TextRows {
    rows: Vec<Vec<String>>,
}

impl TextRows {
    /// Reads `text` as rows of whitespace-separated fields.
    ///
    /// ```
    /// use grap_svg::{Rows, TextRows};
    ///
    /// let rows = TextRows::from_whitespace("1 2\n\"a b\" c\n");
    /// assert_eq!(rows.len(), 2);
    /// assert_eq!(rows.field(1, 0), "a b");
    /// ```
    pub fn from_whitespace(text: &str) -> TextRows {
        let mut rows = Vec::new();
        for line in text.split('\n') {
            let line = line.strip_suffix('\r').unwrap_or(line);
            let fields: Vec<String> = split_fields(line)
                .into_iter()
                .map(|f| String::from(f.text))
                .collect();
            if !fields.is_empty() {
                rows.push(fields);
            }
        }
        TextRows { rows }
    }
}

/// One field of a line, as `split_fields` reads it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Field<'t> {
    /// The text, with any quotes removed.
    pub(crate) text: &'t str,
    /// Whether it was in quotes.
    pub(crate) quoted: bool,
    /// The bytes of the line it was read from, quotes included.
    pub(crate) start: usize,
    pub(crate) end: usize,
}

/// The fields of one line, which has no line feed.
pub(crate) fn split_fields(line: &str) -> Vec<Field<'_>> {
    let mut fields = Vec::new();
    let mut at = 0;
    loop {
        let rest = &line[at..];
        let trimmed = rest.trim_start_matches([' ', '\t']);
        at += rest.len() - trimmed.len();
        if trimmed.is_empty() {
            return fields;
        }
        if let Some(quoted) = trimmed.strip_prefix('"') {
            let len = quoted.find('"').unwrap_or(quoted.len());
            let end = (at + 2 + len).min(line.len());
            fields.push(Field {
                text: &quoted[..len],
                quoted: true,
                start: at,
                end,
            });
            at = end;
        } else {
            let len = trimmed.find([' ', '\t']).unwrap_or(trimmed.len());
            fields.push(Field {
                text: &trimmed[..len],
                quoted: false,
                start: at,
                end: at + len,
            });
            at += len;
        }
    }
}

impl Rows for TextRows {
    fn len(&self) -> u32 {
        u32::try_from(self.rows.len()).unwrap_or(u32::MAX)
    }

    fn width(&self, row: u32) -> u32 {
        self.rows
            .get(row as usize)
            .map_or(0, |r| u32::try_from(r.len()).unwrap_or(u32::MAX))
    }

    fn field(&self, row: u32, col: u32) -> &str {
        self.rows
            .get(row as usize)
            .and_then(|r| r.get(col as usize))
            .map_or("", String::as_str)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn whitespace_rows() {
        let rows = TextRows::from_whitespace("1 2\n\n\"a b\"\tc\r\n");
        assert_eq!(rows.len(), 2);
        assert_eq!(rows.width(1), 2);
        assert_eq!(rows.field(1, 0), "a b");
        assert_eq!(rows.field(1, 1), "c");
        assert_eq!(rows.field(0, 1), "2");
    }

    #[test]
    fn out_of_range_is_empty() {
        let rows = TextRows::from_whitespace("1 2");
        assert_eq!(rows.field(0, 2), "");
        assert_eq!(rows.field(5, 0), "");
        assert_eq!(rows.width(5), 0);
        assert!(TextRows::from_whitespace("\n \n").is_empty());
    }

    #[test]
    fn quote_edge_cases() {
        let rows = TextRows::from_whitespace("\"\" \"open\n\"x\"y");
        assert_eq!((rows.field(0, 0), rows.field(0, 1)), ("", "open"));
        assert_eq!((rows.field(1, 0), rows.field(1, 1)), ("x", "y"));
    }

    #[test]
    fn no_data_has_no_default() {
        assert!(NoData.default().is_none());
        assert!(NoData.named("x").is_none());
    }
}

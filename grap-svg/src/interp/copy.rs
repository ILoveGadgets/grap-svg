//! `copy` and inline `data` blocks: rows read from a data source or from raw lines,
//! substituted by value into a `thru` template or read as number lines (spec §5).
//!
//! A field becomes exactly one token (spec §5.2), so no data can change what runs. A
//! field of a raw row of the source follows the same rules as one of a data source: it
//! is located at its span (`TokLoc::Raw`) rather than at `Location::Data`.
//!
//! Each row counts one step, the tokens substituted into a template count against
//! `max_tokens` with those the expander charged, and a `copy` in a `thru` body nested
//! deeper than `max_depth` is `limit.depth`. A limit crossed while the rows run is
//! reported at the outermost `copy` or `for`. A row through a template reads only the
//! fields the template names, so its cost is bounded by the template, not by the width
//! of the row; a row without `thru` plots every field, each point counting one item.

use super::{Interp, Res, at, source};
use crate::ast::Program;
use crate::codes;
use crate::data::Rows;
use crate::expand::{FieldRow, field_token, fields_used, substitute};
use crate::lex::{RawRow, TokKind, TokLoc, Token};
use crate::model::{Located, PointRef};
use crate::parse::parse_with;
use alloc::format;
use alloc::rc::Rc;
use alloc::string::String;
use figure_base::{Limits, Location, Span};

/// The rows a `copy` reads.
enum Table<'r> {
    /// Raw lines of the source: an inline `data` block, or the lines after a
    /// `copy until`.
    Lines(Rc<[RawRow]>),
    /// A data source, the default one (`None`) or a named one.
    Source(&'r dyn Rows, Option<String>),
}

fn count(n: usize) -> u32 {
    u32::try_from(n).unwrap_or(u32::MAX)
}

impl Table<'_> {
    fn len(&self) -> u32 {
        match self {
            Table::Lines(rows) => count(rows.len()),
            Table::Source(rows, _) => rows.len(),
        }
    }

    fn width(&self, r: u32) -> u32 {
        match self {
            Table::Lines(rows) => rows
                .get(r as usize)
                .map_or(0, |row| count(row.fields.len())),
            Table::Source(rows, _) => rows.width(r),
        }
    }

    /// The text of a field, `""` when it is out of range.
    fn text(&self, r: u32, c: u32) -> &str {
        match self {
            Table::Lines(rows) => rows
                .get(r as usize)
                .and_then(|row| row.fields.get(c as usize))
                .map_or("", |f| f.0.as_str()),
            Table::Source(rows, _) => rows.field(r, c),
        }
    }

    /// A field and the location its token takes. A data source's field is at `copy`,
    /// the statement at `at`, until `substitute` puts it at a `$n`; a raw field is at
    /// its span.
    fn field(&self, r: u32, c: u32, at: Span) -> (&str, TokLoc) {
        let loc = match self {
            Table::Lines(rows) => rows
                .get(r as usize)
                .and_then(|row| row.fields.get(c as usize))
                .map_or(TokLoc::Source(at), |f| TokLoc::Raw(f.1)),
            Table::Source(_, name) => TokLoc::Data {
                name: name.clone(),
                row: r,
                field: c,
                at,
            },
        };
        (self.text(r, c), loc)
    }

    /// Row `r` for a template that reads the fields in `used` (bit n for `$n`). Only
    /// those fields are read; the others up to the last one used are left empty, as
    /// the template never reads them.
    fn row(&self, r: u32, used: u128, at: Span) -> FieldRow<'_> {
        let last = 127 - used.leading_zeros().min(127);
        let fields = (0..self.width(r).min(last))
            .map(|c| {
                if used & (1 << (c + 1)) != 0 {
                    self.field(r, c, at)
                } else {
                    ("", TokLoc::Source(at))
                }
            })
            .collect();
        FieldRow { fields }
    }
}

/// The diagnostic location of a token's location.
fn location(loc: &TokLoc) -> Location {
    match loc {
        TokLoc::Source(span) | TokLoc::Raw(span) => source(*span),
        TokLoc::Data {
            name, row, field, ..
        } => Location::Data {
            name: name.clone(),
            row: *row,
            field: *field,
        },
    }
}

#[inline(never)]
fn too_deep(span: Span) -> figure_base::Diagnostic {
    at(
        codes::LIMIT_DEPTH,
        source(span),
        "copy statements are nested deeper than the limit allows",
    )
}

/// A field of a row read without `thru`, which must be a number by the field grammar.
fn number_field(text: &str, loc: TokLoc) -> Res<Located> {
    let token = field_token(text, loc);
    let loc = location(&token.loc);
    match token.kind {
        TokKind::Number(value) => Ok(Located { value, loc }),
        _ if text.trim_matches([' ', '\t']).is_empty() => Err(at(
            codes::DATA_EMPTY,
            loc,
            "the data field is empty, where a number is needed",
        )),
        _ => Err(at(
            codes::DATA_NOT_NUMBER,
            loc,
            "the data field is not a number, as each field of a row copied without thru must be",
        )),
    }
}

impl<'a> Interp<'a> {
    /// `data "name"`: keeps the block, for the `copy "name"` statements that follow.
    /// The rows are shared, never copied.
    pub(super) fn data_block(&mut self, name: &str, rows: &Rc<[RawRow]>) {
        match self.blocks.get_mut(name) {
            Some(b) => *b = Rc::clone(rows),
            None => {
                self.blocks.insert(String::from(name), Rc::clone(rows));
            }
        }
    }

    /// `copy [str] [until str] [thru { tokens }]`, the statement at `span`, with the
    /// raw rows that follow it, if any. Its own step is counted here.
    ///
    /// A `copy` in a row's statements runs by recursion, through `run_stmts`, so the
    /// frames on that path (this one, `copy_rows`, `run_stmts` and `run_blocks`) are
    /// kept small: the rest of the work is in functions of its own that are never
    /// inlined. A level takes about 3 KB in a debug build.
    pub(super) fn copy(
        &mut self,
        name: &Option<(String, Span)>,
        until: &Option<String>,
        thru: &Option<alloc::vec::Vec<Token>>,
        rows: &Option<Rc<[RawRow]>>,
        span: Span,
    ) -> Res<()> {
        let (table, outer) = self.enter_copy(name.as_ref(), rows.as_ref(), span)?;
        // The raw lines after a `copy until` have stopped at the line already.
        let until = until.as_deref().filter(|_| rows.is_none());
        let result = self.copy_rows(&table, until, thru.as_deref(), span);
        self.outer_loop = outer;
        self.copy_depth -= 1;
        result
    }

    /// Counts the step of the `copy` at `span`, finds its rows, and enters it: one
    /// level deeper, and the outermost loop if there is none. Gives the rows and the
    /// outermost loop before it.
    #[inline(never)]
    fn enter_copy(
        &mut self,
        name: Option<&(String, Span)>,
        rows: Option<&Rc<[RawRow]>>,
        span: Span,
    ) -> Res<(Table<'a>, Option<Span>)> {
        self.stmt = span;
        self.step()?;
        let table = self.resolve(name, rows, span)?;
        if self.copy_depth >= self.limits.max_depth.min(Limits::DEPTH_CEILING) {
            return Err(too_deep(span));
        }
        self.copy_depth += 1;
        let outer = self.outer_loop;
        if outer.is_none() {
            self.outer_loop = Some(span);
        }
        Ok((table, outer))
    }

    /// The rows that a `copy` reads: the raw lines after it, the inline block or the
    /// data source it names, or the default data source.
    #[inline(never)]
    fn resolve(
        &mut self,
        name: Option<&(String, Span)>,
        rows: Option<&Rc<[RawRow]>>,
        span: Span,
    ) -> Res<Table<'a>> {
        let data = self.data;
        if let Some(rows) = rows {
            return Ok(Table::Lines(Rc::clone(rows)));
        }
        if let Some((n, name_at)) = name {
            if let Some(b) = self.blocks.get(n) {
                return Ok(Table::Lines(Rc::clone(b)));
            }
            return match data.named(n) {
                Some(r) => Ok(Table::Source(r, Some(n.clone()))),
                None => Err(at(
                    codes::UNKNOWN_DATA,
                    source(*name_at),
                    format!("no data block that has run and no data source is called {n:?}"),
                )),
            };
        }
        match data.default() {
            Some(r) => {
                self.model.used_default_data = true;
                Ok(Table::Source(r, None))
            }
            None => Err(at(
                codes::NO_DATA,
                source(span),
                "copy reads the default data, but there is none",
            )),
        }
    }

    fn copy_rows(
        &mut self,
        table: &Table<'_>,
        until: Option<&str>,
        thru: Option<&[Token]>,
        span: Span,
    ) -> Res<()> {
        let used = thru.map_or(0, fields_used);
        let mut r = 0;
        while r < table.len() && until.is_none_or(|u| table.text(r, 0) != u) {
            if let Some(program) = self.row_program(table, r, thru, used, span)? {
                self.run_stmts(&program.stmts)?;
            }
            r += 1;
        }
        if r == 0 {
            self.warn_once(codes::EMPTY_DATA, span, "copy read no rows of data");
        }
        Ok(())
    }

    /// Counts the step of row `r` and reads it: through a `thru` template, substituted
    /// and parsed with the coordinate systems declared so far, to run in the current
    /// scope; or else as a number line, which is plotted here.
    #[inline(never)]
    fn row_program(
        &mut self,
        table: &Table<'_>,
        r: u32,
        thru: Option<&[Token]>,
        used: u128,
        span: Span,
    ) -> Res<Option<Program>> {
        self.stmt = span;
        self.step()?;
        let Some(template) = thru else {
            self.number_row(table, r, span)?;
            return Ok(None);
        };
        let row = table.row(r, used, span);
        let tokens = substitute(template, &row, &self.limits, &mut self.tokens)?;
        parse_with(tokens, &self.limits, &self.coord_names()).map(Some)
    }

    /// Row `r` read as a number line: every field must be a number. Each point is
    /// plotted, and counted as an item, as its field is read.
    #[inline(never)]
    fn number_row(&mut self, table: &Table<'_>, r: u32, span: Span) -> Res<()> {
        let width = table.width(r);
        if width == 0 {
            return Ok(());
        }
        let (text, loc) = table.field(r, 0, span);
        let first = number_field(text, loc)?;
        let index = self.number_lines;
        self.number_lines += 1.0;
        // A row of one number is a y, at x = the count of number lines before it.
        let (x, ys) = if width < 2 {
            let x = crate::model::Located {
                value: index,
                loc: first.loc.clone(),
            };
            (x, 0..1)
        } else {
            (first, 1..width)
        };
        let line = self.line(None);
        for c in ys {
            let (text, loc) = table.field(r, c, span);
            let y = number_field(text, loc)?;
            let p = PointRef {
                coord: 0,
                x: x.clone(),
                y,
                seq: self.next_seq(),
            };
            self.add_point(line, p, None)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::super::{RunCtx, run};
    use crate::data::{DataSource, TextRows};
    use crate::model::{Located, Mark, Model};
    use figure_base::{Diagnostic, Limits, Location, Origin, Span};

    struct Default(TextRows);

    impl DataSource for Default {
        fn default(&self) -> Option<&dyn crate::data::Rows> {
            Some(&self.0)
        }
    }

    fn run_on(source: &str, rows: &str, limits: Limits) -> Result<Model, Vec<Diagnostic>> {
        let (tokens, charged) = crate::expand::expand_traced(source, &limits)
            .0
            .map_err(|d| alloc::vec![d])?;
        let program = crate::parse::parse(tokens, &limits).map_err(|d| alloc::vec![d])?;
        let ctx = RunCtx {
            limits,
            font_size: 10.0,
            variables: &[],
            tokens: charged,
        };
        run(&program, &Default(TextRows::from_whitespace(rows)), &ctx).map(|(m, _)| m)
    }

    fn points(m: &Model) -> alloc::vec::Vec<(Located, Located)> {
        m.marks
            .iter()
            .flat_map(|mark| match mark {
                Mark::Polyline { points, .. } => points.clone(),
                _ => alloc::vec::Vec::new(),
            })
            .map(|p| (p.x, p.y))
            .collect()
    }

    fn data(row: u32, field: u32) -> Location {
        Location::Data {
            name: None,
            row,
            field,
        }
    }

    fn at(start: u32, end: u32) -> Location {
        Location::Source {
            origin: Origin(0),
            span: Span { start, end },
        }
    }

    #[test]
    fn points_keep_their_fields() {
        let m = run_on(
            "copy thru { next at $2, $1 + 1 }",
            "1 2\n",
            Limits::default(),
        )
        .unwrap();
        let p = points(&m);
        assert_eq!(p[0].0.loc, data(0, 1));
        // An expression of more than the one token is at the statement.
        assert_eq!(p[0].1.loc, at(12, 30));
        let m = run_on("copy", "1 2\n3 4\n", Limits::default()).unwrap();
        let p = points(&m);
        assert_eq!(
            (p[1].0.loc.clone(), p[1].1.loc.clone()),
            (data(1, 0), data(1, 1))
        );
    }

    #[test]
    fn raw_points_keep_their_spans() {
        let source = "copy until \"E\" thru { next at $1, 5 }\n7 8\nE\ncopy until \"E\"\n1 2\nE";
        let m = run_on(source, "", Limits::default()).unwrap();
        let p = points(&m);
        assert_eq!(p[0].0.loc, at(38, 39));
        assert_eq!(
            (p[1].0.loc.clone(), p[1].1.loc.clone()),
            (at(59, 60), at(61, 62))
        );
    }

    #[test]
    fn rows_count_steps_at_the_copy() {
        let limits = Limits {
            max_steps: 10,
            ..Limits::default()
        };
        let d = run_on("frame\ncopy thru { }", &"1\n".repeat(20), limits).unwrap_err();
        let last = d.last().unwrap();
        assert_eq!(last.code, crate::codes::LIMIT_STEPS);
        assert_eq!(last.location, at(6, 19));
    }

    #[test]
    fn substituted_tokens_count() {
        // The expander charges a dozen; each row charges six more.
        let d = run_on(
            "copy thru { next at $1, $1 }",
            &"1\n".repeat(100),
            limits_of(200),
        )
        .unwrap_err();
        assert_eq!(d.last().unwrap().code, crate::codes::LIMIT_TOKENS, "{d:?}");
        assert!(
            run_on(
                "copy thru { next at $1, $1 }",
                &"1\n".repeat(20),
                limits_of(200)
            )
            .is_ok()
        );
    }

    fn limits_of(max_tokens: u32) -> Limits {
        Limits {
            max_tokens,
            ..Limits::default()
        }
    }

    #[test]
    fn nested_copy_depth() {
        let nest = |depth: usize| {
            alloc::format!(
                "{}next at 1, 1{}",
                "copy thru { ".repeat(depth),
                " }".repeat(depth)
            )
        };
        let limits = Limits {
            max_depth: 3,
            ..Limits::default()
        };
        assert!(run_on(&nest(3), "1\n", limits.clone()).is_ok());
        let d = run_on(&nest(4), "1\n", limits).unwrap_err();
        assert_eq!(d.last().unwrap().code, crate::codes::LIMIT_DEPTH);
        // As deep as the default depth allows, with no overflow of the stack. Each level
        // substitutes the levels inside it, so this needs more than the default tokens.
        // Measured in a debug build, this needs a stack of 1 MiB (768 KiB overflows),
        // half the 2 MiB of a test thread.
        assert!(run_on(&nest(256), "1\n", limits_of(1_000_000)).is_ok());
        let d = run_on(&nest(257), "1\n", limits_of(1_000_000)).unwrap_err();
        assert_eq!(d.last().unwrap().code, crate::codes::LIMIT_DEPTH);
    }

    #[test]
    fn blocks_share_their_rows() {
        // Two blocks of one name, in a loop: each run keeps a handle on the program's
        // rows, never a copy of them.
        let source =
            "for i from 1 to 3 do {\ndata \"a\"\n1 1\nend \"a\"\ndata \"a\"\n2 2\nend \"a\"\n}";
        let limits = Limits::default();
        let tokens = crate::expand::expand(source, &limits).unwrap();
        let program = crate::parse::parse(tokens, &limits).unwrap();
        let crate::ast::StmtKind::For { body, .. } = &program.stmts[0].kind else {
            panic!()
        };
        let crate::ast::StmtKind::Data { rows: second, .. } = &body[1].kind else {
            panic!()
        };
        let ctx = RunCtx {
            limits,
            font_size: 10.0,
            variables: &[],
            tokens: 0,
        };
        let data = crate::data::NoData;
        let mut interp = super::super::Interp::new(&data, &ctx);
        interp.run_stmts(&program.stmts).unwrap();
        assert!(alloc::rc::Rc::ptr_eq(&interp.blocks["a"], second));
        // One handle in the program and one in the interpreter.
        assert_eq!(alloc::rc::Rc::strong_count(second), 2);
    }
}

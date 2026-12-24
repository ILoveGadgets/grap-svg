//! The data files `grapsvg` reads: the default `-d` file, and the files `copy "name"`
//! names, in the whitespace or CSV format. The library corpus test
//! (`tests/corpus_library.rs`) includes this file by `#[path]`, with `csv.rs` beside it
//! as `super::csv`, so the two read data the same way.

use grap_svg::{DataSource, Limits, Rows, TextRows};
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::io::{ErrorKind, Read};
use std::path::{Component, Path, PathBuf};
use std::sync::Mutex;

/// Rows of text fields, read from a whitespace or CSV data file.
pub struct Table {
    rows: Vec<Vec<String>>,
}

impl Rows for Table {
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

/// How data files are read.
#[derive(Clone, Copy, Default)]
pub struct Format {
    /// CSV (RFC 4180), not whitespace fields.
    pub csv: bool,
    /// The rows skipped at the start of each file.
    pub header: usize,
}

impl Format {
    /// The table in `text`, or what is wrong with it.
    pub fn table(self, text: &str) -> Result<Table, String> {
        let mut rows = if self.csv {
            super::csv::parse(text).map_err(|l| format!("unclosed quote opened on line {l}"))?
        } else {
            let t = TextRows::from_whitespace(text);
            (0..t.len())
                .map(|r| (0..t.width(r)).map(|c| t.field(r, c).to_string()).collect())
                .collect()
        };
        rows.drain(..self.header.min(rows.len()));
        Ok(Table { rows })
    }
}

/// A text read to its end, or to one byte past `max_input_bytes`, whichever is first:
/// enough for the library to refuse an oversized one as `limit.input`, without reading
/// the rest of an endless one such as `/dev/zero`. Over the limit, a character cut in
/// two at the end is replaced, which keeps the text over the limit.
pub fn read_bounded(r: impl Read, limits: &Limits) -> std::io::Result<String> {
    let mut bytes = Vec::new();
    r.take(u64::from(limits.max_input_bytes) + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() as u64 > u64::from(limits.max_input_bytes) {
        return Ok(String::from_utf8_lossy(&bytes).into_owned());
    }
    String::from_utf8(bytes).map_err(|_| {
        std::io::Error::new(ErrorKind::InvalidData, "stream did not contain valid UTF-8")
    })
}

/// A data file read and parsed, or why not. A file over `max_input_bytes` is refused.
pub fn load(path: &Path, format: Format, limits: &Limits) -> Result<Table, String> {
    let text = std::fs::File::open(path)
        .and_then(|f| read_bounded(f, limits))
        .map_err(|e| e.to_string())?;
    parse_loaded(text, format, limits)
}

fn parse_loaded(text: String, format: Format, limits: &Limits) -> Result<Table, String> {
    if text.len() as u64 > u64::from(limits.max_input_bytes) {
        return Err("the file is larger than the input limit".to_string());
    }
    format.table(&text)
}

/// The file that `copy "name"` names under `base`, or why it is refused.
///
/// The name must be a relative path of plain components, `/` between them, with no
/// empty, `.` or `..` component, so that each file has one spelling. Each prefix of
/// it below `base` is looked at without following links (`symlink_metadata`): none
/// may be a symbolic link, and the whole must be a regular file, so a FIFO, a device
/// or a directory is refused before anything opens it. `base` itself may be reached
/// through links.
fn named_path(base: &Path, name: &str) -> Result<(PathBuf, std::fs::Metadata), String> {
    let plain = !name.is_empty()
        && !name.contains('\0')
        && name
            .split('/')
            .all(|c| !c.is_empty() && c != "." && c != "..")
        && Path::new(name)
            .components()
            .all(|c| matches!(c, Component::Normal(_)));
    if !plain {
        return Err("refused: a data name must be a relative path of plain names".to_string());
    }
    let mut path = base.to_path_buf();
    let mut meta = None;
    for part in name.split('/') {
        path.push(part);
        let m = std::fs::symlink_metadata(&path).map_err(|e| e.to_string())?;
        if m.file_type().is_symlink() {
            return Err("refused: a symbolic link".to_string());
        }
        meta = Some(m);
    }
    match meta {
        Some(m) if m.is_file() => Ok((path, m)),
        _ => Err("refused: not a regular file".to_string()),
    }
}

/// The named data file `name` under `base`, read and parsed, or why not. The file
/// opened is checked to be the one `named_path` looked at.
fn load_named(base: &Path, name: &str, format: Format, limits: &Limits) -> Result<Table, String> {
    let (path, seen) = named_path(base, name)?;
    let file = std::fs::File::open(&path).map_err(|e| e.to_string())?;
    let opened = file.metadata().map_err(|e| e.to_string())?;
    if !opened.is_file() || !same_file(&seen, &opened) {
        return Err("refused: the file changed while it was opened".to_string());
    }
    let text = read_bounded(file, limits).map_err(|e| e.to_string())?;
    parse_loaded(text, format, limits)
}

#[cfg(unix)]
pub fn same_file(a: &std::fs::Metadata, b: &std::fs::Metadata) -> bool {
    use std::os::unix::fs::MetadataExt;
    (a.dev(), a.ino()) == (b.dev(), b.ino())
}

#[cfg(not(unix))]
pub fn same_file(_: &std::fs::Metadata, _: &std::fs::Metadata) -> bool {
    true
}

/// A file the user named on the command line (`--defs`), opened. The path may be
/// absolute and may pass through links, since the user named it; it must resolve to a
/// regular file, which is looked at (`metadata`, following links) before anything
/// opens it, so a FIFO or a device is refused without being opened. The file opened
/// is checked to be the one looked at, by device and inode.
pub fn open_regular(path: &Path) -> Result<std::fs::File, String> {
    let seen = std::fs::metadata(path).map_err(|e| e.to_string())?;
    if !seen.is_file() {
        return Err("refused: not a regular file".to_string());
    }
    let file = std::fs::File::open(path).map_err(|e| e.to_string())?;
    let opened = file.metadata().map_err(|e| e.to_string())?;
    if !opened.is_file() || !same_file(&seen, &opened) {
        return Err("refused: the file changed while it was opened".to_string());
    }
    Ok(file)
}

/// The data the program may read: the default file, and the files its `copy "name"`
/// statements name, read once each from `base`. A file read is kept for the life of
/// the process (see [`keep`]), since a reader renders one graph and exits.
pub struct Files {
    default: Option<Table>,
    base: PathBuf,
    format: Format,
    limits: Limits,
    named: RefCell<BTreeMap<String, Option<&'static Table>>>,
    /// Says why a named file was not read: `grapsvg` writes it to standard error.
    say: fn(&str),
}

/// The tables read for `copy "name"`, kept from a static so that they live as long as
/// the process and are not a leak (Miri, which runs the library corpus test, reports
/// memory that nothing reaches at exit).
static KEPT: Mutex<Vec<&'static Table>> = Mutex::new(Vec::new());

/// `t`, for the rest of the process.
fn keep(t: Table) -> &'static Table {
    let t: &'static Table = Box::leak(Box::new(t));
    KEPT.lock().unwrap_or_else(|e| e.into_inner()).push(t);
    t
}

impl DataSource for Files {
    fn default(&self) -> Option<&dyn Rows> {
        self.default.as_ref().map(|t| t as &dyn Rows)
    }

    fn named(&self, name: &str) -> Option<&dyn Rows> {
        let mut cache = self.named.borrow_mut();
        let t = *cache.entry(name.to_string()).or_insert_with(|| {
            match load_named(&self.base, name, self.format, &self.limits) {
                Ok(t) => Some(keep(t)),
                Err(e) => {
                    (self.say)(&format!("{name}: {e}"));
                    None
                }
            }
        });
        t.map(|t| t as &dyn Rows)
    }
}

impl Files {
    /// The default table, if any, and the named files under `base`, read in `format`
    /// under `limits`; `say` is told why a named file was not read.
    pub fn new(
        default: Option<Table>,
        base: PathBuf,
        format: Format,
        limits: Limits,
        say: fn(&str),
    ) -> Files {
        Files {
            default,
            base,
            format,
            limits,
            named: RefCell::new(BTreeMap::new()),
            say,
        }
    }

    /// The text of a field of a diagnostic's data location.
    pub fn field_text(&self, name: &Option<String>, row: u32, field: u32) -> String {
        match name {
            None => self.default.as_ref().map(|t| t.field(row, field)),
            Some(n) => self
                .named
                .borrow()
                .get(n)
                .and_then(|t| t.map(|t| t.field(row, field))),
        }
        .unwrap_or("")
        .to_string()
    }
}

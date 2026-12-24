//! The grap corpus through the library, not the binary: every case in
//! `corpus/grap/cases.tsv` is rendered by `render_svg_with` as `grapsvg` renders it, and
//! its output checked against `corpus/grap/snapshots.tsv`. The binary's data reading
//! (`src/bin/grapsvg/files.rs`, `csv.rs`) and, with the `math` feature, its
//! `EqnLabels` (`math.rs`) are included by `#[path]`, so nothing is parsed twice. With
//! no subprocess this runs under Miri, which is how `tools/check_platforms.py` checks
//! that no case differs by word size or byte order. See `docs/notes/snapshots.md`.
//!
//! - An `ok` case's SVG, with the newline `grapsvg` ends it with, must have the digest
//!   and length of its `svg` row. An error case's first diagnostic must have its
//!   `expect` code, and the manifest row must be an `error` one.
//! - A case the library path cannot reproduce is skipped and counted, with its reason:
//!   a `math-typeset` case without the feature, and args other than `-d`, `--csv`,
//!   `--header`, `-D` (and `--defs` with the feature). Under Miri on Windows, a case
//!   that reads a named copy (`copy "FILE"`) is skipped too: Miri's Windows shim cannot
//!   run the `symlink_metadata` of the binary's named-copy walk.
//! - `GRAP_SNAPSHOT_SAMPLE=N` checks every N-th case, from the first, and prints
//!   `checked K of N cases` on standard error.

mod common;

#[allow(dead_code)]
#[path = "../src/bin/grapsvg/args.rs"]
mod args;
#[allow(dead_code)]
#[path = "../src/bin/grapsvg/csv.rs"]
mod csv;
#[allow(dead_code)]
#[path = "../src/bin/grapsvg/files.rs"]
mod files;

use common::case_args::{CASE_FLAGS, flag_args};
use common::invariants::check_located;
use figure_base::{ColourMode, Palette, SvgOptions, terminal};
use files::{Files, Format, load, read_bounded};
use grap_svg::{Diagnostic, Limits, Location, Options, Origin, render_svg_with};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};

const CORPUS: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../corpus/grap");

/// The tag of the cases that need the `math` feature; the binary's other cases are run
/// with `--no-math`, so here they get no `label_math`.
const TYPESET: &str = "math-typeset";

/// One row of `cases.tsv`, as far as this test needs it.
struct Case {
    id: String,
    file: String,
    args: Vec<String>,
    expect: String,
    typeset: bool,
}

fn read_cases() -> Vec<Case> {
    let text = std::fs::read_to_string(Path::new(CORPUS).join("cases.tsv")).unwrap();
    let mut cases = Vec::new();
    for (n, line) in text.lines().enumerate() {
        if line.starts_with('#') || line.trim().is_empty() {
            continue;
        }
        let f: Vec<&str> = line.split('\t').collect();
        let [id, file, args, expect, _oracle, covers] = f[..] else {
            panic!("cases.tsv line {}: not six tab-separated fields", n + 1);
        };
        cases.push(Case {
            id: id.to_string(),
            file: file.to_string(),
            args: if args == "-" {
                Vec::new()
            } else {
                args.split(' ').map(str::to_string).collect()
            },
            expect: expect.to_string(),
            typeset: covers.split(',').any(|t| t == TYPESET),
        });
    }
    cases
}

/// A manifest row: kind, byte count, digest.
type Row = (String, usize, String);

fn read_manifest() -> BTreeMap<String, Row> {
    let text = std::fs::read_to_string(Path::new(CORPUS).join("snapshots.tsv")).unwrap();
    let mut rows = BTreeMap::new();
    for (n, line) in text.lines().enumerate() {
        if line.starts_with('#') || line.trim().is_empty() {
            continue;
        }
        let f: Vec<&str> = line.split('\t').collect();
        let [id, kind, bytes, sha] = f[..] else {
            panic!("snapshots.tsv line {}: not four fields", n + 1);
        };
        let bytes = bytes.parse().unwrap_or_else(|_| panic!("line {}", n + 1));
        rows.insert(id.to_string(), (kind.to_string(), bytes, sha.to_string()));
    }
    rows
}

fn hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .fold(String::with_capacity(64), |mut s, b| {
            let _ = write!(s, "{b:02x}");
            s
        })
}

/// The arguments of a case, read as `grapsvg` reads them.
#[derive(Default)]
struct Args {
    data: Option<String>,
    format: Format,
    variables: Vec<(String, f64)>,
    defs: Vec<String>,
}

/// Why a case's arguments were not used.
enum NotRun {
    /// The library path cannot reproduce them: the case is skipped and counted.
    Skip(String),
    /// `grapsvg` would refuse them as a usage error: the case is a fault.
    Fault(String),
}

/// The case's arguments, read as `grapsvg` reads them (`-D` through its own
/// `definition`), or why not.
fn parse_args(args: &[String]) -> Result<Args, NotRun> {
    let mut a = Args::default();
    let mut it = args.iter();
    while let Some(arg) = it.next() {
        let mut value = || {
            it.next()
                .cloned()
                .ok_or_else(|| NotRun::Fault(format!("{arg} without a value")))
        };
        match arg.as_str() {
            "-d" => a.data = Some(value()?),
            "--csv" => a.format.csv = true,
            "--header" => {
                let n = value()?;
                a.format.header = n
                    .parse()
                    .map_err(|_| NotRun::Fault(format!("not a row count: {n}")))?;
            }
            "-D" => {
                let d = value()?;
                a.variables
                    .push(args::definition(&d).map_err(NotRun::Fault)?);
            }
            "--defs" if cfg!(feature = "math") => a.defs.push(value()?),
            _ => {
                return Err(NotRun::Skip(format!(
                    "an argument beyond the data flags and -D: {arg}"
                )));
            }
        }
    }
    Ok(a)
}

/// What a case gave: the SVG `grapsvg` would print, or the first diagnostic code it
/// would report.
enum Got {
    Svg(Vec<u8>),
    Error(String),
    /// Not reproducible here, with the reason: the case is skipped and counted.
    #[cfg_attr(not(all(miri, windows)), allow(dead_code))]
    Skip(String),
}

/// Miri's Windows shim does not support `symlink_metadata` (a `CreateFileW` with
/// `FILE_FLAG_OPEN_REPARSE_POINT` and not `CREATE_NEW`), which the binary's named-copy
/// walk calls on each component, so under Miri on Windows a named copy is answered
/// with none, and the case that asked for one is skipped. Found at the B5 gate.
#[cfg(all(miri, windows))]
struct NoNamedCopies<'a> {
    inner: &'a dyn grap_svg::DataSource,
    asked: std::cell::Cell<bool>,
}

#[cfg(all(miri, windows))]
impl grap_svg::DataSource for NoNamedCopies<'_> {
    fn default(&self) -> Option<&dyn grap_svg::Rows> {
        self.inner.default()
    }

    fn named(&self, _name: &str) -> Option<&dyn grap_svg::Rows> {
        self.asked.set(true);
        None
    }
}

/// A source diagnostic in the grap program must be located in it.
fn check_diagnostics(id: &str, ds: &[Diagnostic], source: &str) -> Result<(), String> {
    for d in ds {
        if let Location::Source { origin, .. } = &d.location
            && *origin == Origin(0)
        {
            check_located(d, source).map_err(|e| format!("case {id}: {e}"))?;
        }
    }
    Ok(())
}

/// Renders a case as `grapsvg` does, from the corpus directory.
fn render_case(case: &Case, args: &Args) -> Result<Got, String> {
    let dir = PathBuf::from(CORPUS);
    let limits = Limits::default();
    let path = dir.join(&case.file);
    let input = std::fs::File::open(&path)
        .and_then(|f| read_bounded(f, &limits))
        .map_err(|e| format!("case {}: {}: {e}", case.id, case.file))?;
    let default = match &args.data {
        Some(p) => Some(
            load(&dir.join(p), args.format, &limits)
                .map_err(|e| format!("case {}: {p}: {e}", case.id))?,
        ),
        None => None,
    };
    let base = path.parent().map_or_else(|| dir.clone(), Path::to_path_buf);
    let data = Files::new(default, base, args.format, limits.clone(), |_| {});
    let source: &dyn grap_svg::DataSource = &data;
    #[cfg(all(miri, windows))]
    let guard = NoNamedCopies {
        inner: source,
        asked: std::cell::Cell::new(false),
    };
    #[cfg(all(miri, windows))]
    let source: &dyn grap_svg::DataSource = &guard;
    let vars: Vec<(&str, f64)> = args
        .variables
        .iter()
        .map(|(n, v)| (n.as_str(), *v))
        .collect();
    #[allow(unused_mut)]
    let mut opts = Options {
        limits: limits.clone(),
        variables: &vars,
        ..Options::default()
    };
    // The binary reports the warnings of the `--defs` files first.
    #[allow(unused_mut)]
    let mut first: Option<String> = None;
    #[cfg(feature = "math")]
    let labels;
    #[cfg(feature = "math")]
    if case.typeset || !args.defs.is_empty() {
        let mut files = Vec::new();
        for p in &args.defs {
            // As `grapsvg --defs` reads it: a regular file, to the input limit.
            let t = files::open_regular(&dir.join(p))
                .and_then(|f| read_bounded(f, &limits).map_err(|e| e.to_string()))
                .map_err(|e| format!("case {}: {p}: {e}", case.id))?;
            files.push((p.clone(), t));
        }
        match grap_svg::math::EqnLabels::compile(&files, &limits) {
            Ok((l, warnings)) => {
                first = warnings.first().map(|d| d.code.0.to_string());
                labels = l;
                // As the binary: `--no-math` compiles the files but typesets nothing.
                if case.typeset {
                    opts.label_math = Some(&labels);
                }
            }
            Err(errs) => return Ok(Got::Error(errs[0].code.0.to_string())),
        }
    }
    let svg = SvgOptions {
        colours: ColourMode::Themeable(Palette::default()),
        ..SvgOptions::default()
    };
    let outcome = render_svg_with(&input, source, &svg, &opts);
    #[cfg(all(miri, windows))]
    if guard.asked.get() {
        return Ok(Got::Skip(
            "a named copy, under Miri on Windows (no symlink_metadata)".to_string(),
        ));
    }
    match outcome {
        Ok(o) => {
            check_diagnostics(&case.id, &o.warnings, &input)?;
            Ok(Got::Svg(format!("{}\n", o.value).into_bytes()))
        }
        Err(errs) => {
            check_diagnostics(&case.id, &errs, &input)?;
            let code = first.or_else(|| errs.first().map(|d| d.code.0.to_string()));
            Ok(Got::Error(code.unwrap_or_else(|| "(none)".to_string())))
        }
    }
}

/// Checks a case against its row: `Ok(None)`, `Ok(Some(reason))` if it was skipped, or
/// what differs.
fn check_case(case: &Case, args: &Args, row: Option<&Row>) -> Result<Option<String>, String> {
    let id = terminal::field(&case.id);
    let Some((kind, bytes, sha)) = row else {
        return Err(format!("{id}: no row in snapshots.tsv"));
    };
    match (render_case(case, args)?, case.expect.strip_prefix("error:")) {
        (Got::Skip(reason), _) => return Ok(Some(reason)),
        (Got::Svg(out), None) => {
            if kind != "svg" || *bytes != out.len() || *sha != hex(&out) {
                return Err(format!(
                    "{id}: the library's SVG ({} bytes, {}) is not the manifest's {kind} row \
                     ({bytes} bytes, {sha}); if the corpus test passes, the library and \
                     grapsvg differ",
                    out.len(),
                    hex(&out)
                ));
            }
        }
        (Got::Error(code), Some(want)) => {
            if kind != "error" || code != want {
                return Err(format!(
                    "{id}: expected {}, the library's first diagnostic is {} (row kind {kind})",
                    terminal::field(want),
                    terminal::field(&code)
                ));
            }
        }
        (Got::Svg(_), Some(want)) => {
            return Err(format!(
                "{id}: expected {}, but the library rendered it",
                terminal::field(want)
            ));
        }
        (Got::Error(code), None) => {
            return Err(format!(
                "{id}: expected ok, but the library failed with {}",
                terminal::field(&code)
            ));
        }
    }
    Ok(None)
}

fn sample() -> usize {
    match std::env::var("GRAP_SNAPSHOT_SAMPLE")
        .ok()
        .filter(|v| !v.is_empty())
    {
        Some(n) => n
            .parse::<usize>()
            .ok()
            .filter(|&n| n > 0)
            .unwrap_or_else(|| panic!("GRAP_SNAPSHOT_SAMPLE must be a positive count, not {n:?}")),
        None => 1,
    }
}

#[test]
fn library_snapshots_match() {
    let sample = sample();
    let cases = read_cases();
    let rows = read_manifest();
    let mut checked = 0;
    let mut skipped: BTreeMap<String, Vec<&str>> = BTreeMap::new();
    let mut faults = Vec::new();
    for case in cases.iter().step_by(sample) {
        if case.typeset && !cfg!(feature = "math") {
            skipped
                .entry("math-typeset without the math feature".to_string())
                .or_default()
                .push(&case.id);
            continue;
        }
        let args = match parse_args(&case.args) {
            Ok(a) => a,
            Err(NotRun::Skip(reason)) => {
                skipped.entry(reason).or_default().push(&case.id);
                continue;
            }
            Err(NotRun::Fault(e)) => {
                faults.push(format!(
                    "{}: grapsvg would refuse its arguments: {}",
                    terminal::field(&case.id),
                    terminal::field(&e)
                ));
                continue;
            }
        };
        match check_case(case, &args, rows.get(&case.id)) {
            Ok(None) => checked += 1,
            Ok(Some(reason)) => skipped.entry(reason).or_default().push(&case.id),
            Err(e) => {
                checked += 1;
                faults.push(e);
            }
        }
    }
    // On stderr, which a passing test still captures: pass `-- --nocapture` to see it.
    eprintln!(
        "GRAP_SNAPSHOT_SAMPLE={sample}: checked {checked} of {} cases",
        cases.len()
    );
    for (reason, ids) in &skipped {
        eprintln!(
            "skipped {}: {}: {}",
            ids.len(),
            terminal::field(reason),
            terminal::field(&ids.join(", "))
        );
    }
    assert!(checked > 0, "no case was checked");
    assert!(
        faults.is_empty(),
        "{} cases differ:\n  {}",
        faults.len(),
        faults.join("\n  ")
    );
}

/// Every flag a case may use is read, not skipped; `--defs` only with `math`, since
/// without it the library path has no labels to compile them for.
#[test]
fn parse_args_reads_every_case_flag() {
    for (flag, value) in CASE_FLAGS {
        let got = parse_args(&flag_args(flag, *value));
        if *flag == "--defs" && !cfg!(feature = "math") {
            assert!(matches!(got, Err(NotRun::Skip(_))), "{flag}");
        } else {
            assert!(got.is_ok(), "{flag}");
        }
    }
}

/// Arguments `grapsvg` would refuse are a fault, never a skip; an argument the library
/// path cannot reproduce is a skip.
#[test]
fn bad_arguments_are_faults_not_skips() {
    let v = |a: &[&str]| a.iter().map(|s| s.to_string()).collect::<Vec<_>>();
    for bad in [
        &["-D", "x=inf"][..],
        &["-D", "frame=1"],
        &["-D", "1x=1"],
        &["-D", "x"],
        &["--header", "-1"],
        &["-d"],
    ] {
        assert!(
            matches!(parse_args(&v(bad)), Err(NotRun::Fault(_))),
            "{bad:?}"
        );
    }
    assert!(matches!(
        parse_args(&v(&["--resolved"])),
        Err(NotRun::Skip(_))
    ));
    let a = parse_args(&v(&["-D", "x=2", "--header", "1", "--csv"]))
        .ok()
        .unwrap();
    assert_eq!(a.variables, [("x".to_string(), 2.0)]);
    assert_eq!((a.format.header, a.format.csv), (1, true));
}

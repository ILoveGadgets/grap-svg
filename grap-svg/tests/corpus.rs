//! The grap example corpus: every case in `corpus/grap/cases.tsv` is run through the
//! `grapsvg` binary and its output pinned byte for byte by SHA-256 in
//! `corpus/grap/snapshots.tsv`. See `docs/notes/snapshots.md`.
//!
//! - `GRAP_SNAPSHOT_UPDATE=1` rewrites the manifest from a fresh run, and passes.
//! - `GRAP_SNAPSHOT_IDS=id,id` checks only the cases named.

mod common;

use common::case_args::{CASE_FLAGS, flag_args};
use figure_base::math::MATH_VERSION;
use figure_base::metrics::METRICS_VERSION;
use figure_base::rand::PRNG_VERSION;
use figure_base::terminal;
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::process::Command;

const CORPUS: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../corpus/grap");
const UPDATE_COMMAND: &str =
    "GRAP_SNAPSHOT_UPDATE=1 cargo test -p grap-svg --features math --test corpus";

/// A mismatch report lists at most this many cases.
const REPORT_LIMIT: usize = 20;

/// The topics a case may cover.
const TAGS: &[&str] = &[
    "line",
    "multi-series",
    "line-style",
    "scatter",
    "rand",
    "log",
    "loglog",
    "ticks",
    "grid",
    "label",
    "coord",
    "macro",
    "math-fallback",
    "bccb",
    "degenerate",
    "injection",
    "layout-path",
    "diagnostic",
    "colour",
    "bar",
    "math-typeset",
    "circle",
];

/// The tags that at least one case must cover so far. Each task extends it with the
/// tags it covers; it is now equal to `TAGS`, which a test checks.
const REQUIRED_TAGS: &[&str] = &[
    "line",
    "label",
    "diagnostic",
    "multi-series",
    "line-style",
    "scatter",
    "rand",
    "log",
    "loglog",
    "coord",
    "ticks",
    "grid",
    "macro",
    "math-fallback",
    "layout-path",
    "bccb",
    "degenerate",
    "injection",
    "colour",
    "bar",
    "math-typeset",
    "circle",
];

/// One row of `cases.tsv`.
#[derive(Clone)]
struct Case {
    id: String,
    file: String,
    args: Vec<String>,
    expect: String,
    oracle: String,
    covers: Vec<String>,
}

/// The tag of the cases that need `grapsvg --features math`: they are run only with it,
/// and the other cases are run with the typesetting off (`--no-math`) so that they mean
/// the same in both builds.
const TYPESET: &str = "math-typeset";

impl Case {
    fn typeset(&self) -> bool {
        self.covers.iter().any(|t| t == TYPESET)
    }

    /// Whether this build of `grapsvg` can run the case.
    fn runnable(&self) -> bool {
        cfg!(feature = "math") || !self.typeset()
    }

    fn expected_code(&self) -> Option<&str> {
        self.expect.strip_prefix("error:")
    }
}

/// The output of a case, as the manifest pins it.
struct Fresh {
    id: String,
    kind: &'static str,
    bytes: Vec<u8>,
}

impl Fresh {
    fn sha(&self) -> String {
        hex(&self.bytes)
    }
}

fn hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .fold(String::with_capacity(64), |mut s, b| {
            let _ = write!(s, "{b:02x}");
            s
        })
}

fn corpus_dir() -> PathBuf {
    PathBuf::from(CORPUS)
}

fn read_cases() -> Result<Vec<Case>, String> {
    let path = corpus_dir().join("cases.tsv");
    let text = std::fs::read_to_string(&path).map_err(|e| format!("cases.tsv: {e}"))?;
    let mut cases = Vec::new();
    for (n, line) in text.lines().enumerate() {
        if line.starts_with('#') || line.trim().is_empty() {
            continue;
        }
        let f: Vec<&str> = line.split('\t').collect();
        let [id, file, args, expect, oracle, covers] = f[..] else {
            return Err(format!(
                "cases.tsv line {}: not six tab-separated fields",
                n + 1
            ));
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
            oracle: oracle.to_string(),
            covers: covers.split(',').map(str::to_string).collect(),
        });
    }
    Ok(cases)
}

/// The first JSON string value of `"code"` in a line of JSON diagnostics.
fn first_code(stderr: &str) -> Option<String> {
    let line = stderr.lines().next()?;
    let rest = &line[line.find("\"code\":\"")? + 8..];
    Some(rest[..rest.find('"')?].to_string())
}

/// Runs a case through `grapsvg` and checks it agrees with its `expect`. The failure
/// names the case. This is the one path both the snapshot test and the harness tests use.
fn check_case(case: &Case) -> Result<Fresh, String> {
    let id = terminal::field(&case.id);
    let dir = corpus_dir();
    let path = dir.join(&case.file);
    if !path.is_file() {
        return Err(format!(
            "case {id}: the file {} is missing",
            terminal::field(&case.file)
        ));
    }
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_grapsvg"));
    cmd.env_clear().current_dir(&dir);
    if let Some(path) = std::env::var_os("PATH") {
        cmd.env("PATH", path);
    }
    if !case.typeset() {
        cmd.arg("--no-math");
    }
    cmd.args(&case.args);
    if case.expected_code().is_some() {
        cmd.args(["--format", "json"]);
    }
    cmd.arg(&case.file);
    let out = cmd
        .output()
        .map_err(|e| format!("case {id}: cannot run grapsvg: {e}"))?;
    let code = out.status.code();
    let stderr = String::from_utf8_lossy(&out.stderr);
    match case.expected_code() {
        None => {
            if code != Some(0) {
                return Err(format!(
                    "case {id}: expected ok, but grapsvg exited {code:?}: {}",
                    terminal::excerpt(&excerpt_at(&stderr, 0, 200))
                ));
            }
            Ok(Fresh {
                id: case.id.clone(),
                kind: "svg",
                bytes: out.stdout,
            })
        }
        Some(want) => {
            if code != Some(1) {
                return Err(format!(
                    "case {id}: expected exit 1 with {}, but grapsvg exited {code:?}: {}",
                    terminal::field(want),
                    terminal::excerpt(&excerpt_at(&stderr, 0, 200))
                ));
            }
            let got = first_code(&stderr);
            if got.as_deref() != Some(want) {
                return Err(format!(
                    "case {id}: expected {}, but the first diagnostic is {}",
                    terminal::field(want),
                    terminal::field(got.as_deref().unwrap_or("(none)"))
                ));
            }
            Ok(Fresh {
                id: case.id.clone(),
                kind: "error",
                bytes: out.stderr,
            })
        }
    }
}

fn manifest_text(fresh: &[Fresh]) -> String {
    let mut out = format!(
        "# MATH_VERSION={MATH_VERSION} PRNG_VERSION={PRNG_VERSION} METRICS_VERSION={METRICS_VERSION}\n\
         # written by {UPDATE_COMMAND}\n"
    );
    for f in fresh {
        let _ = writeln!(out, "{}\t{}\t{}\t{}", f.id, f.kind, f.bytes.len(), f.sha());
    }
    out
}

struct Row {
    kind: String,
    bytes: usize,
    sha: String,
}

/// The manifest's rows by id, in file order, and its first line.
fn read_manifest(text: &str) -> Result<(String, Vec<(String, Row)>), String> {
    let first = text.lines().next().unwrap_or("").to_string();
    let mut rows = Vec::new();
    for (n, line) in text.lines().enumerate() {
        if line.starts_with('#') || line.trim().is_empty() {
            continue;
        }
        let f: Vec<&str> = line.split('\t').collect();
        let [id, kind, bytes, sha] = f[..] else {
            return Err(format!(
                "line {}: not `id<TAB>kind<TAB>bytes<TAB>sha256`",
                n + 1
            ));
        };
        let Ok(bytes) = bytes.parse() else {
            return Err(format!("line {}: bytes is not a number", n + 1));
        };
        if sha.len() != 64 {
            return Err(format!("line {}: not a SHA-256", n + 1));
        }
        rows.push((
            id.to_string(),
            Row {
                kind: kind.to_string(),
                bytes,
                sha: sha.to_string(),
            },
        ));
    }
    Ok((first, rows))
}

fn output_store() -> PathBuf {
    PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("grap-snapshot-outputs")
}

fn changed_ids_file() -> PathBuf {
    PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("grap-snapshot-changed-ids.txt")
}

/// Replaces `path` with `bytes` through a temporary name and a rename, so a
/// parallel test reading the file sees the old content or the new, never a
/// truncated one.
fn write_atomic(path: &Path, bytes: &[u8]) {
    let name = path.file_name().unwrap().to_string_lossy().into_owned();
    let temp = path.with_file_name(format!(".{name}.{}", std::process::id()));
    std::fs::write(&temp, bytes).unwrap();
    if let Err(e) = std::fs::rename(&temp, path) {
        let _ = std::fs::remove_file(&temp);
        panic!("cannot replace {}: {e}", terminal::field(&name));
    }
}

/// Keeps each output under its digest, written to a temporary name and renamed.
fn keep_outputs(store: &Path, fresh: &[Fresh]) {
    if std::fs::create_dir_all(store).is_err() {
        return;
    }
    for f in fresh {
        let sha = f.sha();
        let path = store.join(&sha);
        if std::fs::metadata(&path).is_ok_and(|m| m.len() == f.bytes.len() as u64) {
            continue;
        }
        let temp = store.join(format!(".{sha}.{}", std::process::id()));
        if std::fs::write(&temp, &f.bytes).is_err() || std::fs::rename(&temp, &path).is_err() {
            let _ = std::fs::remove_file(&temp);
        }
    }
}

fn stored(store: &Path, sha: &str) -> Option<Vec<u8>> {
    std::fs::read(store.join(sha))
        .ok()
        .filter(|bytes| hex(bytes) == sha)
}

/// At most `n` bytes of `s` from `start`, cut at char boundaries, with `...` where cut.
fn excerpt_at(s: &str, start: usize, n: usize) -> String {
    let floor = |mut i: usize| {
        i = i.min(s.len());
        while !s.is_char_boundary(i) {
            i -= 1;
        }
        i
    };
    let (a, b) = (floor(start), floor(start.saturating_add(n)));
    let before = if a == 0 { "" } else { "..." };
    let after = if b == s.len() { "" } else { "..." };
    format!("{before}{}{after}", &s[a..b])
}

fn opening(bytes: &[u8]) -> String {
    terminal::excerpt(&excerpt_at(&String::from_utf8_lossy(bytes), 0, 200)).into_owned()
}

fn first_difference(old: &[u8], new: &[u8]) -> String {
    let (old, new) = (String::from_utf8_lossy(old), String::from_utf8_lossy(new));
    let (mut at, mut line) = (0, 1);
    for (no, (a, b)) in old
        .split_inclusive('\n')
        .zip(new.split_inclusive('\n'))
        .enumerate()
    {
        line = no + 1;
        if a != b {
            let byte = a.bytes().zip(b.bytes()).take_while(|(x, y)| x == y).count();
            return format!(
                "line {line} differs at byte {byte}: {}",
                terminal::field(&excerpt_at(b, byte.saturating_sub(40), 160))
            );
        }
        at += b.len();
    }
    if new.len() > old.len() {
        format!(
            "the new output continues at line {}: {}",
            line + 1,
            terminal::field(&excerpt_at(&new, at, 160))
        )
    } else {
        format!("the new output stops after line {line}")
    }
}

/// The manifest text for an update run that skipped some cases: their rows are kept as
/// they stand, between the fresh ones, in index order. A skipped case with no row cannot
/// be kept, so the run fails and says to write it with the feature.
fn keep_skipped_rows(cases: &[Case], fresh: &[Fresh], skipped: &[String]) -> String {
    let old = std::fs::read_to_string(corpus_dir().join("snapshots.tsv")).unwrap_or_default();
    let (_, rows) = read_manifest(&old).unwrap_or_default();
    let old: BTreeMap<&str, &Row> = rows.iter().map(|(id, r)| (id.as_str(), r)).collect();
    let fresh: BTreeMap<&str, &Fresh> = fresh.iter().map(|f| (f.id.as_str(), f)).collect();
    let mut out = format!(
        "# MATH_VERSION={MATH_VERSION} PRNG_VERSION={PRNG_VERSION} METRICS_VERSION={METRICS_VERSION}\n\
         # written by {UPDATE_COMMAND}\n"
    );
    for c in cases {
        if let Some(f) = fresh.get(c.id.as_str()) {
            let _ = writeln!(out, "{}\t{}\t{}\t{}", f.id, f.kind, f.bytes.len(), f.sha());
        } else if skipped.contains(&c.id) {
            let Some(r) = old.get(c.id.as_str()) else {
                panic!(
                    "{} is a math-typeset case with no snapshot row; write it with --features math",
                    terminal::field(&c.id)
                );
            };
            let _ = writeln!(out, "{}\t{}\t{}\t{}", c.id, r.kind, r.bytes, r.sha);
        }
    }
    out
}

/// The report of every way `fresh` disagrees with the manifest, empty when they agree.
/// `checked` holds the ids `fresh` covers and `all` the ids of the index.
fn compare(
    fresh: &[Fresh],
    checked: &BTreeSet<String>,
    all: &BTreeSet<String>,
    store: &Path,
) -> String {
    let manifest = corpus_dir().join("snapshots.tsv");
    let text = match std::fs::read_to_string(&manifest) {
        Ok(t) => t,
        Err(e) => return format!("snapshots.tsv: {e}\nwrite it with: {UPDATE_COMMAND}\n"),
    };
    let (_, rows) = match read_manifest(&text) {
        Ok(r) => r,
        Err(e) => return format!("snapshots.tsv: {e}\n"),
    };
    let mut rows: BTreeMap<String, Row> = rows.into_iter().collect();
    let mut entries = Vec::new();
    let mut changed = Vec::new();
    for f in fresh {
        let id = terminal::field(&f.id);
        let what = match rows.remove(&f.id) {
            Some(row) if row.sha == f.sha() && row.bytes == f.bytes.len() && row.kind == f.kind => {
                continue;
            }
            Some(row) => {
                let detail = match stored(store, &row.sha) {
                    Some(old) => first_difference(&old, &f.bytes),
                    None => format!(
                        "old output not stored; the new one begins: {}",
                        opening(&f.bytes)
                    ),
                };
                format!("{id}: {} -> {} bytes; {detail}", row.bytes, f.bytes.len())
            }
            None => format!(
                "{id}: not in the manifest; new, {} bytes: {}",
                f.bytes.len(),
                opening(&f.bytes)
            ),
        };
        changed.push(f.id.clone());
        entries.push(what);
    }
    for (id, row) in rows {
        if checked.contains(&id) || !all.contains(&id) {
            entries.push(format!(
                "{}: in the manifest ({} bytes) but not rendered",
                terminal::field(&id),
                row.bytes
            ));
            changed.push(id);
        }
    }
    let ids = changed_ids_file();
    if entries.is_empty() {
        let _ = std::fs::remove_file(&ids);
        return String::new();
    }
    let mut seen = BTreeSet::new();
    changed.retain(|id| seen.insert(id.clone()));
    let mut out = format!("{} snapshot entries differ:\n", entries.len());
    for e in entries.iter().take(REPORT_LIMIT) {
        let _ = writeln!(out, "  {e}");
    }
    if entries.len() > REPORT_LIMIT {
        let _ = writeln!(out, "  ... and {} more", entries.len() - REPORT_LIMIT);
    }
    if std::fs::write(&ids, changed.join("\n") + "\n").is_ok() {
        let _ = writeln!(
            out,
            "the changed ids are in {}",
            terminal::field(&ids.display().to_string())
        );
    }
    let _ = writeln!(
        out,
        "after an intentional change, review it and run: {UPDATE_COMMAND}"
    );
    out
}

fn env_flag(name: &str) -> Option<String> {
    std::env::var(name).ok().filter(|v| !v.is_empty())
}

#[test]
fn corpus_snapshots_match() {
    let update = match env_flag("GRAP_SNAPSHOT_UPDATE").as_deref() {
        None => false,
        Some("1") => true,
        Some(v) => panic!("GRAP_SNAPSHOT_UPDATE must be 1 to rewrite the manifest, not {v:?}"),
    };
    let only = env_flag("GRAP_SNAPSHOT_IDS");
    assert!(
        !(update && only.is_some()),
        "GRAP_SNAPSHOT_UPDATE needs the whole corpus; unset GRAP_SNAPSHOT_IDS"
    );
    let cases = read_cases().unwrap();
    let all: BTreeSet<String> = cases.iter().map(|c| c.id.clone()).collect();
    let wanted: Option<BTreeSet<String>> = only.map(|s| s.split(',').map(str::to_string).collect());
    if let Some(bad) = wanted.iter().flatten().find(|id| !all.contains(*id)) {
        panic!(
            "GRAP_SNAPSHOT_IDS names {}, which is not a case",
            terminal::field(bad)
        );
    }
    let mut fresh = Vec::new();
    let mut checked = BTreeSet::new();
    let mut failures = Vec::new();
    let mut skipped = Vec::new();
    for c in &cases {
        if wanted.as_ref().is_some_and(|w| !w.contains(&c.id)) {
            continue;
        }
        if !c.runnable() {
            skipped.push(c.id.clone());
            continue;
        }
        checked.insert(c.id.clone());
        match check_case(c) {
            Ok(f) => fresh.push(f),
            Err(e) => failures.push(e),
        }
    }
    assert!(
        failures.is_empty(),
        "{} cases failed:\n  {}",
        failures.len(),
        failures.join("\n  ")
    );
    if !skipped.is_empty() {
        println!(
            "skipped {} math-typeset cases: build with --features math to run them",
            skipped.len()
        );
    }
    let store = output_store();
    if update {
        let text = if skipped.is_empty() {
            manifest_text(&fresh)
        } else {
            keep_skipped_rows(&cases, &fresh, &skipped)
        };
        write_atomic(&corpus_dir().join("snapshots.tsv"), text.as_bytes());
        keep_outputs(&store, &fresh);
        let _ = std::fs::remove_file(changed_ids_file());
        println!("wrote {} rows", fresh.len());
        return;
    }
    let report = compare(&fresh, &checked, &all, &store);
    keep_outputs(&store, &fresh);
    assert!(report.is_empty(), "{report}");
}

#[test]
fn write_atomic_never_shows_a_partial_file() {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("grap-atomic-test");
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join(format!("file.{}", std::process::id()));
    let long = "x".repeat(1 << 20);
    write_atomic(&path, long.as_bytes());
    let reader = {
        let path = path.clone();
        std::thread::spawn(move || {
            for _ in 0..300 {
                let n = std::fs::read(&path).unwrap().len();
                assert!(n == 1 << 20 || n == 1, "saw a partial file of {n} bytes");
            }
        })
    };
    for i in 0..300 {
        let bytes: &[u8] = if i % 2 == 0 { b"y" } else { long.as_bytes() };
        write_atomic(&path, bytes);
    }
    reader.join().unwrap();
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn manifest_versions_match() {
    let text = std::fs::read_to_string(corpus_dir().join("snapshots.tsv")).unwrap();
    let want = format!(
        "# MATH_VERSION={MATH_VERSION} PRNG_VERSION={PRNG_VERSION} METRICS_VERSION={METRICS_VERSION}"
    );
    assert_eq!(text.lines().next(), Some(want.as_str()));
}

fn well_formed_id(id: &str) -> bool {
    let mut chars = id.chars();
    chars
        .next()
        .is_some_and(|c| c.is_ascii_lowercase() || c.is_ascii_digit())
        && id
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
}

fn args_allowed(args: &[String]) -> Result<(), String> {
    let plain = |p: &str| {
        !p.is_empty()
            && !p.starts_with('/')
            && !p.split('/').any(|s| s.is_empty() || s == "." || s == "..")
    };
    let mut i = 0;
    while i < args.len() {
        if !CASE_FLAGS.iter().any(|(f, _)| *f == args[i]) {
            return Err(format!("argument {:?} is not allowed", args[i]));
        }
        let ok = match args[i].as_str() {
            "--csv" => true,
            "--defs" => args.get(i + 1).is_some_and(|p| {
                i += 1;
                plain(p)
            }),
            "-d" => args.get(i + 1).is_some_and(|p| {
                i += 1;
                plain(p)
            }),
            "--header" => args.get(i + 1).is_some_and(|n| {
                i += 1;
                n.parse::<u32>().is_ok()
            }),
            "-D" => args.get(i + 1).is_some_and(|d| {
                i += 1;
                d.split_once('=').is_some_and(|(n, _)| !n.is_empty())
            }),
            _ => false,
        };
        if !ok {
            return Err(format!("argument {:?} is not allowed", args[i]));
        }
        i += 1;
    }
    Ok(())
}

/// Every flag in the shared table is allowed with its sample value, and checked by
/// `args_allowed` itself rather than refused by its fall-through.
#[test]
fn args_allowed_admits_every_case_flag() {
    for (flag, value) in CASE_FLAGS {
        assert_eq!(args_allowed(&flag_args(flag, *value)), Ok(()), "{flag}");
    }
    assert!(args_allowed(&flag_args("--resolved", None)).is_err());
}

#[test]
fn index_is_well_formed() {
    let cases = read_cases().unwrap();
    let mut ids = BTreeSet::new();
    for c in &cases {
        let id = terminal::field(&c.id).into_owned();
        assert!(
            well_formed_id(&c.id),
            "case {id}: the id is not well formed"
        );
        assert!(ids.insert(c.id.clone()), "case {id}: the id is repeated");
        let want = c.file.strip_suffix(".grap").map(|f| f.replace('/', "-"));
        assert_eq!(
            want.as_deref(),
            Some(c.id.as_str()),
            "case {id}: the id must be the file path without .grap, with / as -"
        );
        assert!(
            corpus_dir().join(&c.file).is_file(),
            "case {id}: the file {} is missing",
            terminal::field(&c.file)
        );
        if let Err(e) = args_allowed(&c.args) {
            panic!("case {id}: {}", terminal::field(&e));
        }
        assert!(
            c.expect == "ok"
                || c.expect
                    .strip_prefix("error:")
                    .is_some_and(|x| !x.is_empty()),
            "case {id}: expect must be ok or error:CODE"
        );
        assert!(
            c.oracle == "faber"
                || c.oracle
                    .strip_prefix("none:")
                    .is_some_and(|w| !w.is_empty() && !w.contains(char::is_whitespace)),
            "case {id}: oracle must be faber or none:WORD"
        );
        for t in &c.covers {
            assert!(
                TAGS.contains(&t.as_str()),
                "case {id}: unknown tag {}",
                terminal::field(t)
            );
        }
    }
    // Under GRAP_SNAPSHOT_UPDATE this test runs in parallel with `corpus_snapshots_match`,
    // which is rewriting the manifest, so with new cases it would read the old rows. The
    // update path writes the rows in index order, and the next plain run checks them.
    if env_flag("GRAP_SNAPSHOT_UPDATE").is_some() {
        return;
    }
    let text = std::fs::read_to_string(corpus_dir().join("snapshots.tsv")).unwrap();
    let (_, rows) = read_manifest(&text).unwrap();
    let row_ids: Vec<&str> = rows.iter().map(|(id, _)| id.as_str()).collect();
    let case_ids: Vec<&str> = cases.iter().map(|c| c.id.as_str()).collect();
    assert_eq!(
        row_ids, case_ids,
        "the manifest must have exactly one row per case, in index order"
    );
}

#[test]
fn every_topic_has_a_case() {
    let cases = read_cases().unwrap();
    for t in REQUIRED_TAGS {
        assert!(TAGS.contains(t), "REQUIRED_TAGS names {t}, not in TAGS");
        assert!(
            cases.iter().any(|c| c.covers.iter().any(|x| x == t)),
            "no case covers {t}"
        );
    }
}

#[test]
fn required_tags_are_all_the_tags() {
    let mut required: Vec<&str> = REQUIRED_TAGS.to_vec();
    let mut all: Vec<&str> = TAGS.to_vec();
    required.sort_unstable();
    all.sort_unstable();
    assert_eq!(required, all, "REQUIRED_TAGS must equal TAGS");
}

fn synthetic(id: &str, file: &str, expect: &str) -> Case {
    Case {
        id: id.to_string(),
        file: file.to_string(),
        args: Vec::new(),
        expect: expect.to_string(),
        oracle: "faber".to_string(),
        covers: vec!["diagnostic".to_string()],
    }
}

#[test]
fn expect_ok_case_that_errors_fails() {
    let c = synthetic("claims-ok", "basic/bad-data.grap", "ok");
    let e = check_case(&c)
        .err()
        .expect("an ok case that errors must fail");
    assert!(e.contains("claims-ok"), "{e}");
    assert!(e.contains("expected ok"), "{e}");
}

#[test]
fn missing_file_names_the_case() {
    let c = synthetic("no-such-case", "basic/no-such-file.grap", "ok");
    let e = check_case(&c).err().expect("a missing file must fail");
    assert!(e.contains("no-such-case"), "{e}");
    assert!(e.contains("basic/no-such-file.grap"), "{e}");
    // An error case whose file is missing fails too, rather than snapshotting the error.
    let c = synthetic("gone", "basic/gone.grap", "error:grap.data-not-number");
    let e = check_case(&c).err().expect("a missing file must fail");
    assert!(e.contains("gone") && e.contains("basic/gone.grap"), "{e}");
}

#[test]
fn update_keeps_the_rows_it_skips() {
    let cases = read_cases().unwrap();
    let ids: Vec<String> = cases.iter().map(|c| c.id.clone()).collect();
    let text = keep_skipped_rows(&cases, &[], &ids);
    let (_, kept) = read_manifest(&text).unwrap();
    let old = std::fs::read_to_string(corpus_dir().join("snapshots.tsv")).unwrap();
    let (_, rows) = read_manifest(&old).unwrap();
    assert_eq!(kept.len(), rows.len());
    for ((id, k), (oid, o)) in kept.iter().zip(&rows) {
        assert_eq!(
            (id, &k.kind, k.bytes, &k.sha),
            (oid, &o.kind, o.bytes, &o.sha)
        );
    }
}

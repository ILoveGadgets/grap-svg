//! `grapsvg [-o FILE] [-d FILE] [--csv] [--header N] [-D NAME=VAL]... [--defs FILE]...
//! [--resolved] [--format json] [-h] [--] [input.grap]`
//!
//! `--defs FILE` (eqn definitions for `math "…"` labels, as `eqnsvg --defs`) exists only
//! when built with `--features math`; without it the option is a usage error.
//!
//! `--help` says what each option does. A `copy "name"` reads a file relative to the
//! input's directory, refusing a name that is not a relative path of plain names, a
//! symbolic link and anything but a regular file. A data diagnostic's row counts data
//! rows (after the `--header` rows, empty lines skipped), not the file's lines.
//!
//! The graph goes to `-o FILE` or standard output, diagnostics to standard error: text
//! by default, JSON Lines with `--format json`. Text for a person carries no control
//! character (BCCB D67): each in a diagnostic or a message is shown as its picture,
//! and the result is cleaned so when standard output is a terminal, and exact
//! otherwise. Exit 0 on success (warnings included), 1 on any error diagnostic, 2 on
//! usage, an unreadable file or a failed write. A closed pipe ends quietly with 2.

use args::definition;
use figure_base::{ColourMode, Palette, SvgOptions, terminal};
use files::{Files, Format, load, open_regular, read_bounded};
use grap_svg::{Diagnostic, Limits, Location, Options, Severity, render_svg_with};
use std::io::{ErrorKind, IsTerminal, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

#[path = "grapsvg/args.rs"]
mod args;
#[path = "grapsvg/csv.rs"]
mod csv;
#[path = "grapsvg/files.rs"]
mod files;
#[cfg(not(feature = "math"))]
const USAGE: &str = "usage: grapsvg [-o FILE] [-d FILE] [--csv] [--header N] \
[-D NAME=VAL]... [--resolved] [--format json] [-h] [--] [input.grap]";
#[cfg(feature = "math")]
const USAGE: &str = "usage: grapsvg [-o FILE] [-d FILE] [--csv] [--header N] \
[-D NAME=VAL]... [--defs FILE]... [--resolved] [--format json] [-h] [--] [input.grap]";

const HELP_HEAD: &str = "\
Renders a grap program, from input.grap or standard input, as SVG.

  -o FILE          write the SVG to FILE, not standard output
  -d FILE          the default data, which an unnamed copy reads
  --csv            read data files as CSV (RFC 4180), not whitespace fields
  --header N       skip the first N rows of each data file
  -D NAME=VAL      set a variable before the program runs";

/// The `--defs` option line of the help, with the feature on; it sits in the option list.
#[cfg(feature = "math")]
const HELP_DEFS: &str = "
  --defs FILE      eqn definitions for math \"...\" labels, as eqnsvg --defs; repeatable";
#[cfg(not(feature = "math"))]
const HELP_DEFS: &str = "";

const HELP_TAIL: &str = "
  --resolved       write resolved colours, not themeable ones
  --format json    diagnostics as JSON Lines
  -h, --help       this text

A copy \"name\" reads the file name relative to the input's directory (the current
one for standard input). The name must be a relative path of plain names, with no
empty, . or .. part; a symbolic link or a file that is not a regular one is refused.

A diagnostic in data gives its row and field, counted from 1. Rows count data rows
only: those after the --header rows, with empty lines skipped. They are not the
file's line numbers.

Exit 0 on success (warnings included), 1 on an error diagnostic, 2 on usage, an
unreadable file or a failed write.";

/// `--help`: the usage line and [`HELP_HEAD`], to standard output.
fn help() -> ExitCode {
    let mut out = std::io::stdout().lock();
    let text = format!("{USAGE}\n\n{HELP_HEAD}{HELP_DEFS}{HELP_TAIL}");
    let text = terminal::document(&text, out.is_terminal());
    match writeln!(out, "{text}") {
        Ok(()) => ExitCode::SUCCESS,
        Err(_) => ExitCode::from(2),
    }
}

fn usage(msg: &str) -> ExitCode {
    let mut err = std::io::stderr().lock();
    let _ = writeln!(err, "grapsvg: {}", terminal::field(msg));
    let _ = writeln!(err, "{USAGE}");
    ExitCode::from(2)
}

/// A line of the tool's own to standard error; a failure to write it is ignored.
fn say(msg: &str) {
    let _ = writeln!(
        std::io::stderr().lock(),
        "grapsvg: {}",
        terminal::field(msg)
    );
}

/// A JSON string, quoted, with every control character escaped: `char::is_control`
/// is U+0000 to U+001F and U+007F to U+009F.
fn json_str(s: &str) -> String {
    let mut o = String::with_capacity(s.len() + 2);
    o.push('"');
    for c in s.chars() {
        match c {
            '"' => o.push_str("\\\""),
            '\\' => o.push_str("\\\\"),
            '\n' => o.push_str("\\n"),
            '\r' => o.push_str("\\r"),
            '\t' => o.push_str("\\t"),
            c if c.is_control() => o.push_str(&format!("\\u{:04x}", c as u32)),
            c => o.push(c),
        }
    }
    o.push('"');
    o
}

/// The 1-based line and column (in characters) of a byte offset in `text`.
fn line_column(text: &str, offset: u32) -> (usize, usize) {
    let mut at = (offset as usize).min(text.len());
    while !text.is_char_boundary(at) {
        at -= 1;
    }
    let before = &text[..at];
    let line = before.matches('\n').count() + 1;
    let start = before.rfind('\n').map_or(0, |i| i + 1);
    (line, before[start..].chars().count() + 1)
}

/// What the diagnostics need to name and locate a source.
struct Context<'a> {
    input_name: &'a str,
    input: &'a str,
    default_name: &'a str,
    files: &'a Files,
    json: bool,
    /// The names and texts of the `--defs` files, origin 1 first: where a diagnostic
    /// of origin 1 or more is. Empty without the `math` feature.
    defs: &'a [(String, String)],
}

fn report(d: &Diagnostic, cx: &Context) {
    let sev = match d.severity {
        Severity::Error => "error",
        Severity::Warning => "warning",
        Severity::Note => "note",
    };
    let num = |v: Option<usize>| v.map_or("null".to_string(), |n| n.to_string());
    let line = match &d.location {
        Location::Source { origin, span } => {
            let (name, text) = match (origin.0 as usize).checked_sub(1) {
                Some(i) if i < cx.defs.len() => (cx.defs[i].0.as_str(), cx.defs[i].1.as_str()),
                _ => (cx.input_name, cx.input),
            };
            let (line, column) = line_column(text, span.start);
            if cx.json {
                format!(
                    "{{\"origin\":{},\"code\":{},\"severity\":\"{sev}\",\"line\":{line},\"column\":{column},\"start\":{},\"end\":{},\"row\":null,\"field\":null,\"message\":{}}}",
                    json_str(name),
                    json_str(d.code.0),
                    span.start,
                    span.end,
                    json_str(&d.message)
                )
            } else {
                terminal::field(&format!(
                    "{name}:{line}:{column}: {sev}[{}]: {}",
                    d.code.0, d.message
                ))
                .into_owned()
            }
        }
        Location::Data { name, row, field } => {
            let file = name.as_deref().unwrap_or(cx.default_name);
            if cx.json {
                format!(
                    "{{\"origin\":{},\"code\":{},\"severity\":\"{sev}\",\"line\":null,\"column\":null,\"start\":null,\"end\":null,\"row\":{},\"field\":{},\"message\":{}}}",
                    json_str(file),
                    json_str(d.code.0),
                    num(Some(*row as usize + 1)),
                    num(Some(*field as usize + 1)),
                    json_str(&d.message)
                )
            } else {
                let text = cx.files.field_text(name, *row, *field);
                terminal::field(&format!(
                    "{file}: row {} field {} ({}): {sev}[{}]: {}",
                    row + 1,
                    field + 1,
                    terminal::excerpt(&text),
                    d.code.0,
                    d.message
                ))
                .into_owned()
            }
        }
    };
    let _ = writeln!(std::io::stderr().lock(), "{line}");
}

/// Reads the next argument as UTF-8.
fn text_arg(a: std::ffi::OsString) -> Result<String, ExitCode> {
    a.into_string()
        .map_err(|_| usage("an argument is not valid UTF-8"))
}

fn main() -> ExitCode {
    let mut out_path: Option<String> = None;
    let mut data_path: Option<String> = None;
    let mut format = Format {
        csv: false,
        header: 0,
    };
    let mut defs: Vec<(String, f64)> = Vec::new();
    let mut def_paths: Vec<String> = Vec::new();
    let mut no_math = false;
    let mut resolved = false;
    let mut json = false;
    let mut limits = Limits::default();
    let mut input_path: Option<String> = None;
    let mut args = std::env::args_os().skip(1);
    let mut options_done = false;
    // `-` names standard input.
    let mut operand = false;
    macro_rules! value {
        ($what:expr) => {
            match args.next().map(text_arg) {
                Some(Ok(v)) => v,
                Some(Err(code)) => return code,
                None => return usage($what),
            }
        };
    }
    while let Some(a) = args.next() {
        let a = match text_arg(a) {
            Ok(a) => a,
            Err(code) => return code,
        };
        if options_done || a == "-" || !a.starts_with('-') {
            if operand {
                return usage("more than one input");
            }
            operand = true;
            if a != "-" || options_done {
                input_path = Some(a);
            }
            continue;
        }
        match a.as_str() {
            "--" => options_done = true,
            "-h" | "--help" => return help(),
            "-o" => out_path = Some(value!("-o needs a file")),
            "-d" => data_path = Some(value!("-d needs a file")),
            "--csv" => format.csv = true,
            "--resolved" => resolved = true,
            "--header" => {
                let n = value!("--header needs a count");
                match n.parse() {
                    Ok(n) => format.header = n,
                    Err(_) => return usage(&format!("not a row count: {n}")),
                }
            }
            "-D" => match definition(&value!("-D needs NAME=VAL")) {
                Ok(d) => defs.push(d),
                Err(e) => return usage(&e),
            },
            "--defs" => {
                let p = value!("--defs needs a file");
                if cfg!(feature = "math") {
                    def_paths.push(p);
                } else {
                    return usage("--defs needs the math feature: build with --features math");
                }
            }
            // For tests and the corpus: math strings fall back to their text, as they
            // always do in a build without the feature. Not in the usage line.
            "--no-math" => no_math = true,
            // For tests: not in the usage line.
            "--max-output-bytes" => {
                let n = value!("--max-output-bytes needs a count");
                match n.parse() {
                    Ok(n) => limits.max_output_bytes = n,
                    Err(_) => return usage(&format!("not a byte count: {n}")),
                }
            }
            "--format" => match value!("--format needs json").as_str() {
                "json" => json = true,
                f => return usage(&format!("unknown format {f}")),
            },
            s => return usage(&format!("unknown option {s}")),
        }
    }

    let (input, input_name) = match &input_path {
        Some(p) => match std::fs::File::open(p).and_then(|f| read_bounded(f, &limits)) {
            Ok(s) => (s, p.clone()),
            Err(e) => {
                say(&format!("{p}: {e}"));
                return ExitCode::from(2);
            }
        },
        None => match read_bounded(std::io::stdin(), &limits) {
            Ok(s) => (s, "<stdin>".to_string()),
            Err(e) => {
                say(&format!("standard input: {e}"));
                return ExitCode::from(2);
            }
        },
    };
    let default = match &data_path {
        Some(p) => match load(Path::new(p), format, &limits) {
            Ok(t) => Some(t),
            Err(e) => {
                say(&format!("{p}: {e}"));
                return ExitCode::from(2);
            }
        },
        None => None,
    };
    let base = input_path
        .as_deref()
        .and_then(|p| Path::new(p).parent())
        .map_or_else(|| PathBuf::from("."), Path::to_path_buf);
    let files = Files::new(default, base, format, limits.clone(), say);
    let mut def_files: Vec<(String, String)> = Vec::new();
    for p in &def_paths {
        let read = open_regular(Path::new(p))
            .and_then(|f| read_bounded(f, &limits).map_err(|e| e.to_string()));
        match read {
            Ok(t) => def_files.push((p.clone(), t)),
            Err(e) => {
                say(&format!("{p}: {e}"));
                return ExitCode::from(2);
            }
        }
    }
    let cx = Context {
        input_name: &input_name,
        input: &input,
        default_name: data_path.as_deref().unwrap_or("<data>"),
        files: &files,
        json,
        defs: &def_files,
    };
    #[cfg(feature = "math")]
    let labels = match grap_svg::math::EqnLabels::compile(&def_files, &limits) {
        Ok((labels, warnings)) => {
            warnings.iter().for_each(|d| report(d, &cx));
            labels
        }
        Err(errs) => {
            errs.iter().for_each(|d| report(d, &cx));
            return ExitCode::from(1);
        }
    };

    let vars: Vec<(&str, f64)> = defs.iter().map(|(n, v)| (n.as_str(), *v)).collect();
    #[allow(unused_mut)]
    let mut opts = Options {
        limits: limits.clone(),
        variables: &vars,
        ..Options::default()
    };
    #[cfg(feature = "math")]
    if !no_math {
        opts.label_math = Some(&labels);
    }
    #[cfg(not(feature = "math"))]
    let _ = no_math;
    let svg = SvgOptions {
        colours: if resolved {
            ColourMode::Resolved(Palette::default())
        } else {
            ColourMode::Themeable(Palette::default())
        },
        ..SvgOptions::default()
    };
    match render_svg_with(&input, &files, &svg, &opts) {
        Ok(o) => {
            o.warnings.iter().for_each(|d| report(d, &cx));
            write_result(&o.value, out_path.as_deref())
        }
        Err(errs) => {
            errs.iter().for_each(|d| report(d, &cx));
            ExitCode::from(1)
        }
    }
}

/// The document to `path`, or to standard output (cleaned on a terminal).
fn write_result(text: &str, path: Option<&str>) -> ExitCode {
    if let Some(p) = path {
        return match std::fs::write(p, format!("{text}\n")) {
            Ok(()) => ExitCode::SUCCESS,
            Err(e) => {
                say(&format!("{p}: {e}"));
                ExitCode::from(2)
            }
        };
    }
    let mut out = std::io::stdout().lock();
    let text = terminal::document(text, out.is_terminal());
    match writeln!(out, "{text}").and_then(|_| out.flush()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            if e.kind() != ErrorKind::BrokenPipe {
                say(&format!("standard output: {e}"));
            }
            ExitCode::from(2)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::files::{open_regular, same_file};
    use std::path::Path;

    /// The file opened must be the one that was checked: a swap between the two is
    /// refused, by device and inode, with no timing race needed to test it.
    #[cfg(unix)]
    #[test]
    fn same_file_check_refuses_a_swap() {
        let dir = std::env::temp_dir().join(format!("grapsvg-same-file-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let (a, b) = (dir.join("a"), dir.join("b"));
        std::fs::write(&a, "A").unwrap();
        std::fs::write(&b, "B").unwrap();
        let file_a = std::fs::File::open(&a).unwrap();
        let seen_b = std::fs::metadata(&b).unwrap();
        // A opened, B checked: a mismatch.
        assert!(!same_file(&seen_b, &file_a.metadata().unwrap()));
        // The same file by two routes is the same.
        let seen_a = std::fs::metadata(&a).unwrap();
        assert!(same_file(&seen_a, &file_a.metadata().unwrap()));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(unix)]
    #[test]
    fn open_regular_refuses_a_directory_and_a_device() {
        for p in ["/dev/null", "/dev/zero", "."] {
            let e = open_regular(Path::new(p)).unwrap_err();
            assert!(e.contains("not a regular file"), "{p}: {e}");
        }
    }
}

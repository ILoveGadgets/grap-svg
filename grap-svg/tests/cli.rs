//! The `grapsvg` binary, run in a temporary directory.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

struct Run {
    code: i32,
    out: String,
    err: String,
}

/// A directory under the system's temporary one, removed on drop (also on failure).
struct Dir(PathBuf);

impl Dir {
    fn new(test: &str) -> Dir {
        let p = std::env::temp_dir().join(format!("grapsvg-{test}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&p);
        std::fs::create_dir_all(&p).unwrap();
        Dir(p)
    }

    fn write(&self, name: &str, text: &str) {
        std::fs::write(self.0.join(name), text).unwrap();
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn run_in(dir: &Path, args: &[&str], stdin: &str) -> Run {
    let mut child = Command::new(env!("CARGO_BIN_EXE_grapsvg"))
        .args(args)
        .current_dir(dir)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    // A usage error exits before reading stdin, so the write may meet a
    // closed pipe; that is not the test's failure.
    if let Err(e) = child.stdin.take().unwrap().write_all(stdin.as_bytes()) {
        assert_eq!(e.kind(), std::io::ErrorKind::BrokenPipe, "{e}");
    }
    let o = child.wait_with_output().unwrap();
    Run {
        code: o.status.code().unwrap(),
        out: String::from_utf8(o.stdout).unwrap(),
        err: String::from_utf8(o.stderr).unwrap(),
    }
}

#[test]
fn renders_stdin() {
    let d = Dir::new("renders_stdin");
    let r = run_in(d.path(), &[], "frame\n1 2\n");
    assert_eq!(r.code, 0, "{}", r.err);
    assert!(r.out.starts_with("<svg"), "{}", r.out);
}

#[test]
fn default_data_csv() {
    let d = Dir::new("default_data_csv");
    d.write("d.csv", "x,y\n1,\"2\"\n");
    let r = run_in(
        d.path(),
        &["-d", "d.csv", "--csv", "--header", "1"],
        "copy thru { next at $1, $2 }\n",
    );
    assert_eq!(r.code, 0, "{}", r.err);
    assert_eq!(r.out.matches("<circle").count(), 1, "{}", r.out);
}

#[test]
fn csv_byte_order_mark_is_skipped() {
    let d = Dir::new("csv_bom");
    d.write("d.csv", "\u{feff}1,2\n3,4\n");
    let r = run_in(
        d.path(),
        &["-d", "d.csv", "--csv"],
        "copy thru { next at $1, $2 }\n",
    );
    assert_eq!(r.code, 0, "{}", r.err);
    assert_eq!(r.out.matches("<circle").count(), 2, "{}", r.out);
}

#[test]
fn csv_quotes_commas_newlines_crlf() {
    let d = Dir::new("csv_quotes");
    d.write(
        "d.csv",
        "\"a,b\",\"say \"\"hi\"\"\"\r\n\"two\nlines\",3\r\n",
    );
    let r = run_in(
        d.path(),
        &["-d", "d.csv", "--csv"],
        "copy thru { \"$1|$2\" at 0, 0 }\n",
    );
    assert_eq!(r.code, 0, "{}", r.err);
    assert!(r.out.contains("a,b|say"), "{}", r.out);
}

#[test]
fn csv_unclosed_quote_is_usage_error() {
    let d = Dir::new("csv_unclosed");
    d.write("d.csv", "1,2\n3,\"4\n");
    let r = run_in(d.path(), &["-d", "d.csv", "--csv"], "frame\n");
    assert_eq!(r.code, 2, "{}", r.err);
    assert!(
        r.err.contains("d.csv") && r.err.contains("line 2"),
        "{}",
        r.err
    );
}

#[test]
fn named_copy() {
    let d = Dir::new("named_copy");
    d.write("pts", "1 2\n3 4\n");
    d.write("g.grap", "copy \"pts\" thru { next at $1, $2 }\n");
    // from another directory, the name is relative to the input file
    let r = run_in(
        std::env::temp_dir().as_path(),
        &[d.path().join("g.grap").to_str().unwrap()],
        "",
    );
    assert_eq!(r.code, 0, "{}", r.err);
    assert_eq!(r.out.matches("<circle").count(), 2, "{}", r.out);
    // and from standard input, relative to the current directory
    let r = run_in(d.path(), &[], "copy \"pts\" thru { next at $1, $2 }\n");
    assert_eq!(r.code, 0, "{}", r.err);
    assert_eq!(r.out.matches("<circle").count(), 2, "{}", r.out);
}

#[test]
fn named_copy_refuses_escape() {
    let d = Dir::new("named_copy_refuses_escape");
    d.write("x", "1 2\n");
    for name in ["../x", "/etc/passwd", "./x", "a/../x"] {
        let r = run_in(
            d.path(),
            &[],
            &format!("copy \"{name}\" thru {{ print \"$1\" }}\n"),
        );
        assert_eq!(r.code, 1, "{name}: {}", r.err);
        assert!(r.err.contains("grap.unknown-data"), "{name}: {}", r.err);
        assert!(!r.err.contains("root:"), "{name}: {}", r.err);
    }
}

#[test]
fn define_var() {
    let d = Dir::new("define_var");
    let r = run_in(d.path(), &["-D", "k=3"], "print k\n");
    assert_eq!(r.code, 0, "{}", r.err);
    assert!(
        r.err.contains("note") && r.err.trim_end().ends_with(": 3"),
        "{}",
        r.err
    );
    // A leading `_` is a word, as the lexer reads it.
    let r = run_in(d.path(), &["-D", "_k=4"], "print _k\n");
    assert_eq!(r.code, 0, "{}", r.err);
    assert!(r.err.trim_end().ends_with(": 4"), "{}", r.err);
    for bad in ["frame=1", "k=abc", "k", "k=inf", "1k=2"] {
        let r = run_in(d.path(), &["-D", bad], "frame\n");
        assert_eq!(r.code, 2, "{bad}: {}", r.err);
    }
}

#[test]
fn json_diagnostics() {
    let d = Dir::new("json_diagnostics");
    let r = run_in(d.path(), &["--format", "json"], "x = 1/0\n");
    assert_eq!(r.code, 1);
    assert_eq!(r.err.lines().count(), 1, "{}", r.err);
    assert!(
        r.err.contains("\"code\":\"grap.divide-by-zero\""),
        "{}",
        r.err
    );
}

#[test]
fn data_location() {
    let d = Dir::new("data_location");
    d.write("d", "a 2\n");
    let r = run_in(d.path(), &["-d", "d"], "copy thru { next at $1, $2 }\n");
    assert_eq!(r.code, 1, "{}", r.err);
    assert!(r.err.contains("row 1 field 1"), "{}", r.err);
}

#[test]
fn control_chars_cleaned() {
    let d = Dir::new("control_chars_cleaned");
    d.write("d", "\x1b[31m 2\n");
    let r = run_in(d.path(), &["-d", "d"], "copy thru { next at $1, $2 }\n");
    assert_eq!(r.code, 1, "{}", r.err);
    assert!(r.err.contains('\u{241b}'), "{}", r.err);
    assert!(!r.err.contains('\x1b'), "{:?}", r.err);
}

#[test]
fn usage() {
    let d = Dir::new("usage");
    let r = run_in(d.path(), &["--bogus"], "");
    assert_eq!(r.code, 2);
    assert!(r.err.contains("usage: grapsvg"), "{}", r.err);
}

/// Runs a program reading `copy "name"` from `dir`, and checks that the name is
/// refused: exit 1 with `grap.unknown-data`, one cleaned `grapsvg:` line about the
/// name, and nothing of the file read. A guard thread fails the test rather than let
/// an open that blocks hang it.
fn refused(dir: &Path, name: &str) {
    let source = format!("copy \"{name}\" thru {{ print \"$1\" }}\n");
    let (done, wait) = std::sync::mpsc::channel();
    let d = dir.to_path_buf();
    std::thread::spawn(move || {
        let _ = done.send(run_in(&d, &[], &source));
    });
    let r = wait
        .recv_timeout(std::time::Duration::from_secs(20))
        .unwrap_or_else(|_| panic!("{name:?}: grapsvg did not finish"));
    assert_eq!(r.code, 1, "{name:?}: {}", r.err);
    assert!(r.err.contains("grap.unknown-data"), "{name:?}: {}", r.err);
    assert_eq!(
        r.err.lines().filter(|l| l.starts_with("grapsvg: ")).count(),
        1,
        "{name:?}: {}",
        r.err
    );
    assert!(r.err.contains("refused"), "{name:?}: {}", r.err);
    assert!(!r.err.contains("SECRET"), "{name:?}: {}", r.err);
    assert!(
        !r.err.chars().any(|c| c.is_control() && c != '\n'),
        "{name:?}: {:?}",
        r.err
    );
}

#[test]
fn named_copy_refuses_other_spellings() {
    let d = Dir::new("named_copy_spellings");
    std::fs::create_dir_all(d.path().join("a")).unwrap();
    d.write("a/b", "1 2\n");
    for name in ["a//b", "a/./b", "a/b/", "a/b/.", "", "a\0b", "/a/b"] {
        refused(d.path(), name);
    }
    // The one spelling still reads.
    let r = run_in(d.path(), &[], "copy \"a/b\" thru { next at $1, $2 }\n");
    assert_eq!(r.code, 0, "{}", r.err);
}

#[cfg(unix)]
#[test]
fn named_copy_refuses_links_and_special_files() {
    use std::os::unix::fs::symlink;
    let outside = Dir::new("named_copy_outside");
    outside.write("secret", "SECRET 1\n");
    let d = Dir::new("named_copy_links");
    std::fs::create_dir_all(d.path().join("sub")).unwrap();
    d.write("sub/ok", "1 2\n");
    // A link to a file outside, a link to a directory outside, and a link inside.
    symlink(outside.path().join("secret"), d.path().join("out")).unwrap();
    symlink(outside.path(), d.path().join("outdir")).unwrap();
    symlink(d.path().join("sub"), d.path().join("linked")).unwrap();
    for name in ["out", "outdir/secret", "linked/ok", "sub"] {
        refused(d.path(), name);
    }
    // A FIFO, which an open would block on.
    let fifo = d.path().join("fifo");
    let made = Command::new("mkfifo").arg(&fifo).status().unwrap();
    assert!(made.success());
    refused(d.path(), "fifo");
    // A device.
    refused(Path::new("/dev"), "null");
}

#[test]
fn help_says_rows_count_data_rows() {
    let d = Dir::new("help");
    let r = run_in(d.path(), &["--help"], "");
    assert_eq!(r.code, 0, "{}", r.err);
    assert!(r.out.starts_with("usage: grapsvg"), "{}", r.out);
    assert!(r.out.contains("not the\nfile's line numbers"), "{}", r.out);
}

#[cfg(not(feature = "math"))]
#[test]
fn defs_flag_needs_feature() {
    let d = Dir::new("defs_needs_feature");
    d.write("m.defs", "define half(x) { (x)/2 }\n");
    let r = run_in(d.path(), &["--defs", "m.defs"], "frame\n");
    assert_eq!(r.code, 2, "{}", r.err);
    assert!(r.err.contains("--features math"), "{}", r.err);
    assert!(r.err.contains("usage: grapsvg"), "{}", r.err);
    assert!(r.out.is_empty(), "{}", r.out);
    let h = run_in(d.path(), &["--help"], "");
    assert!(!h.out.contains("--defs"), "{}", h.out);
}

#[cfg(feature = "math")]
#[test]
fn help_lists_defs_among_the_options() {
    let d = Dir::new("help_defs");
    let r = run_in(d.path(), &["--help"], "");
    assert_eq!(r.code, 0, "{}", r.err);
    let at = r.out.find("  --defs FILE").expect("a --defs line");
    let exit = r.out.find("Exit 0").expect("the exit paragraph");
    let dash_h = r.out.find("  -h, --help").expect("the -h line");
    assert!(at < dash_h && dash_h < exit, "{}", r.out);
}

/// A program with a plain label and one math label, `size` points, both at the same
/// position, so that the typeset box can be compared with the text it replaces.
#[cfg(feature = "math")]
const MATH_PROGRAM: &str = "frame ht 1 wid 1\ncoord x 0, 1 y 0, 1\n";

/// The inside of the first group of class `math` in `svg`.
#[cfg(feature = "math")]
fn math_group(svg: &str) -> &str {
    let at = svg.find("class=\"math\"").expect("a math group");
    let end = svg[at..].find("</g>").map_or(svg.len(), |e| at + e);
    &svg[at..end]
}

#[cfg(feature = "math")]
fn attr(s: &str, name: &str) -> f64 {
    let key = format!("{name}=\"");
    let at = s.find(&key).unwrap_or_else(|| panic!("no {name} in {s}")) + key.len();
    let rest = &s[at..];
    rest[..rest.find('"').unwrap()].parse().unwrap()
}

#[cfg(feature = "math")]
#[test]
fn typeset_label_renders() {
    let d = Dir::new("typeset_label_renders");
    let r = run_in(
        d.path(),
        &[],
        &format!("{MATH_PROGRAM}math \"x^2\" at 0.5, 0.5\n"),
    );
    assert_eq!(r.code, 0, "{}", r.err);
    let math = math_group(&r.out);
    // Typeset by eqn-svg: more than the source text "x^2" as one string.
    assert!(!math.contains(">x^2<"), "{math}");
    assert!(math.contains("<text") || math.contains("<path"), "{math}");
    // The box is centred on the point as its text would be, so its baseline is within a
    // few units of the fallback text's. Left in eqn-svg's own frame (baseline at its
    // ascent) it would sit a whole ascent lower; the unit test in the binary's math
    // module pins the origin exactly.
    let fallback = run_in(
        d.path(),
        &["--no-math"],
        &format!("{MATH_PROGRAM}math \"x^2\" at 0.5, 0.5\n"),
    );
    assert_eq!(fallback.code, 0, "{}", fallback.err);
    let base = attr(
        &fallback.out[fallback.out.find("<g class=\"series\">").unwrap()..],
        "y",
    );
    let x = attr(math, "y");
    assert!(
        (x - base).abs() < 5.0,
        "the x at {x}, the fallback at {base}: {math}"
    );
}

#[cfg(feature = "math")]
#[test]
fn defs_flag_compiles() {
    let d = Dir::new("defs_flag_compiles");
    d.write("m.defs", "define half(x) { (x)/2 }\n");
    let program = format!("{MATH_PROGRAM}math \"half(a)\" at 0.5, 0.5\n");
    let with = run_in(d.path(), &["--defs", "m.defs"], &program);
    assert_eq!(with.code, 0, "{}", with.err);
    let without = run_in(d.path(), &[], &program);
    assert_eq!(without.code, 0, "{}", without.err);
    // The definition changes the result: half(a) is (a)/2 with it, and a call without.
    assert_ne!(with.out, without.out);
    // A bad definition file is an error located in it.
    d.write("bad.defs", "define half(x { 1 }\n");
    let r = run_in(d.path(), &["--defs", "bad.defs"], &program);
    assert_eq!(r.code, 1, "{}", r.err);
    assert!(r.err.contains("bad.defs:1:"), "{}", r.err);
    // An unreadable one is a usage-level failure, exit 2.
    let r = run_in(d.path(), &["--defs", "missing.defs"], &program);
    assert_eq!(r.code, 2, "{}", r.err);
    assert!(!r.err.contains("usage:"), "{}", r.err);
}

#[cfg(feature = "math")]
#[test]
fn math_error_located_in_grap_source() {
    let d = Dir::new("math_error_located");
    let program = format!("{MATH_PROGRAM}math \"a {{ b\" at 0.5, 0.5\n");
    let r = run_in(d.path(), &["--format", "json"], &program);
    assert_eq!(r.code, 1, "{}", r.err);
    let first = r.err.lines().next().unwrap();
    assert!(first.contains("\"code\":\"eqn."), "{first}");
    assert!(first.contains("\"origin\":\"<stdin>\""), "{first}");
    // The span lies inside the string literal in the grap source.
    let start = program.find("\"a { b\"").unwrap();
    let s = attr_json(first, "start");
    let e = attr_json(first, "end");
    assert!(start < s && e <= start + 7, "{first}");
    let text = run_in(d.path(), &[], &program);
    assert!(text.err.contains("<stdin>:3:"), "{}", text.err);
}

#[cfg(feature = "math")]
fn attr_json(line: &str, key: &str) -> usize {
    let k = format!("\"{key}\":");
    let at = line.find(&k).unwrap() + k.len();
    let rest = &line[at..];
    rest[..rest.find([',', '}']).unwrap()].parse().unwrap()
}

#[cfg(feature = "math")]
#[test]
fn defs_diagnostic_not_rebased_into_label() {
    // eqn reports the unclosed group in the definitions file, not in the string: it
    // is located at the whole string, which starts at `math` (column 11), not at a
    // byte of the string chosen by the definition file's span.
    let d = Dir::new("defs_diagnostic_not_rebased");
    d.write("b.defs", "define b { x ( a }\n");
    let program = "frame\nlabel bot math \"b b b b b b b b b b b b b b b b b b b b b b\"\n";
    let r = run_in(d.path(), &["--defs", "b.defs"], program);
    assert_eq!(r.code, 1, "{}", r.err);
    let first = r.err.lines().next().unwrap();
    assert!(first.contains("eqn.unclosed-group"), "{first}");
    assert!(first.starts_with("<stdin>:2:11:"), "{first}");
}

/// Like `run_in`, with a 10 s deadline: a child that has not exited by then is killed
/// and the test fails, so a regression that blocks (an open of a FIFO) does not hang.
/// The outputs are small, so they are read after the exit.
#[cfg(all(feature = "math", unix))]
fn run_bounded(dir: &Path, args: &[&str], stdin: &str) -> Run {
    use std::io::Read;
    let mut child = Command::new(env!("CARGO_BIN_EXE_grapsvg"))
        .args(args)
        .current_dir(dir)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    if let Err(e) = child.stdin.take().unwrap().write_all(stdin.as_bytes()) {
        assert_eq!(e.kind(), std::io::ErrorKind::BrokenPipe, "{e}");
    }
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    let status = loop {
        if let Some(s) = child.try_wait().unwrap() {
            break s;
        }
        if std::time::Instant::now() > deadline {
            let _ = child.kill();
            let _ = child.wait();
            panic!("grapsvg {args:?} did not finish in 10 s");
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    };
    let (mut out, mut err) = (String::new(), String::new());
    child
        .stdout
        .take()
        .unwrap()
        .read_to_string(&mut out)
        .unwrap();
    child
        .stderr
        .take()
        .unwrap()
        .read_to_string(&mut err)
        .unwrap();
    Run {
        code: status.code().unwrap(),
        out,
        err,
    }
}

/// A directory under the crate's `target/tmp`, removed on drop, for a FIFO.
#[cfg(all(feature = "math", unix))]
fn target_dir(test: &str) -> Dir {
    let p = Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join(format!("grapsvg-{test}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&p);
    std::fs::create_dir_all(&p).unwrap();
    Dir(p)
}

#[cfg(all(feature = "math", unix))]
#[test]
fn defs_fifo_refused() {
    let d = target_dir("defs_fifo");
    let fifo = d.path().join("f.defs");
    assert!(
        Command::new("mkfifo")
            .arg(&fifo)
            .status()
            .unwrap()
            .success()
    );
    let r = run_bounded(d.path(), &["--defs", fifo.to_str().unwrap()], "frame\n");
    assert_eq!(r.code, 2, "{}", r.err);
    assert!(r.err.contains("f.defs"), "{}", r.err);
    assert!(r.err.contains("not a regular file"), "{}", r.err);
    assert_eq!(r.out, "");
}

#[cfg(all(feature = "math", unix))]
#[test]
fn defs_directory_and_device_refused() {
    let d = target_dir("defs_directory");
    for path in [d.path().to_str().unwrap(), "/dev/null", "/dev/zero"] {
        let r = run_bounded(d.path(), &["--defs", path], "frame\n");
        assert_eq!(r.code, 2, "{path}: {}", r.err);
        assert!(r.err.contains("not a regular file"), "{path}: {}", r.err);
        assert_eq!(r.out, "", "{path}");
    }
}

#[cfg(all(feature = "math", unix))]
#[test]
fn defs_path_may_pass_through_a_link() {
    let d = target_dir("defs_link");
    d.write("m.defs", "define half(x) { (x)/2 }\n");
    std::os::unix::fs::symlink(d.path().join("m.defs"), d.path().join("link.defs")).unwrap();
    let r = run_bounded(d.path(), &["--defs", "link.defs"], "frame\n");
    assert_eq!(r.code, 0, "{}", r.err);
}

#[test]
fn a_closed_stdout_ends_quietly() {
    let mut child = Command::new(env!("CARGO_BIN_EXE_grapsvg"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    drop(child.stdout.take());
    child.stdin.take().unwrap().write_all(b"frame\n").unwrap();
    let o = child.wait_with_output().unwrap();
    assert_eq!(o.status.code(), Some(2));
    assert!(
        o.stderr.is_empty(),
        "{}",
        String::from_utf8_lossy(&o.stderr)
    );
}

#[test]
fn input_over_the_limit_is_limit_input() {
    let d = Dir::new("input_limit");
    let big = " ".repeat(1024 * 1024 + 1);
    let r = run_in(d.path(), &[], &big);
    assert_eq!(r.code, 1, "{}", r.err);
    assert!(r.err.contains("limit.input"), "{}", r.err);
    assert_eq!(r.out, "");
    // The same for a named input file, and for an oversized data file.
    d.write("big.grap", &big);
    let r = run_in(d.path(), &["big.grap"], "");
    assert_eq!(r.code, 1, "{}", r.err);
    assert!(r.err.contains("limit.input"), "{}", r.err);
    d.write("big.dat", &big);
    let r = run_in(d.path(), &["-d", "big.dat"], "frame\n");
    assert_eq!(r.code, 2, "{}", r.err);
    assert!(
        r.err.contains("big.dat") && r.err.contains("input limit"),
        "{}",
        r.err
    );
}

#[test]
fn dash_is_stdin_and_double_dash_ends_options() {
    let d = Dir::new("dash");
    let r = run_in(d.path(), &["-"], "frame\n");
    assert_eq!(r.code, 0, "{}", r.err);
    assert!(r.out.starts_with("<svg"), "{}", r.out);
    // A file named like an option is reachable after `--`, and not before.
    d.write("-x.grap", "frame\n1 2\n");
    let r = run_in(d.path(), &["--", "-x.grap"], "");
    assert_eq!(r.code, 0, "{}", r.err);
    assert!(r.out.starts_with("<svg"), "{}", r.out);
    let r = run_in(d.path(), &["-x.grap"], "");
    assert_eq!(r.code, 2, "{}", r.err);
    assert!(r.err.contains("unknown option -x.grap"), "{}", r.err);
    // Two inputs are a usage error, `-` included.
    let r = run_in(d.path(), &["-", "-x.grap", "--"], "");
    assert_eq!(r.code, 2, "{}", r.err);
    let r = run_in(d.path(), &["-", "--", "a.grap"], "frame\n");
    assert_eq!(r.code, 2, "{}", r.err);
    assert!(r.err.contains("more than one input"), "{}", r.err);
}

#[test]
fn dash_o_writes_a_file_not_stdout() {
    let d = Dir::new("dash_o");
    let r = run_in(d.path(), &["-o", "out.svg"], "frame\n");
    assert_eq!(r.code, 0, "{}", r.err);
    assert_eq!(r.out, "");
    let svg = std::fs::read_to_string(d.path().join("out.svg")).unwrap();
    assert!(
        svg.starts_with("<svg") && svg.ends_with("</svg>\n"),
        "{svg}"
    );
    // The same document as on standard output.
    let o = run_in(d.path(), &[], "frame\n");
    assert_eq!(svg, o.out);
    // A file that cannot be written is exit 2, naming it, and no usage line.
    let r = run_in(d.path(), &["-o", "no-such-dir/out.svg"], "frame\n");
    assert_eq!(r.code, 2, "{}", r.err);
    assert!(r.err.contains("no-such-dir/out.svg"), "{}", r.err);
    assert!(!r.err.contains("usage:"), "{}", r.err);
    // -o without a value is a usage error.
    let r = run_in(d.path(), &["-o"], "frame\n");
    assert_eq!(r.code, 2, "{}", r.err);
    assert!(r.err.contains("-o needs a file"), "{}", r.err);
}

#[test]
fn resolved_writes_resolved_colours() {
    let d = Dir::new("resolved");
    let themed = run_in(d.path(), &[], "frame\n");
    let resolved = run_in(d.path(), &["--resolved"], "frame\n");
    assert_eq!((themed.code, resolved.code), (0, 0), "{}", resolved.err);
    assert!(themed.out.contains("var(--figure-fg"), "{}", themed.out);
    assert!(!resolved.out.contains("var("), "{}", resolved.out);
    assert!(resolved.out.contains("#1a1a1a"), "{}", resolved.out);
}

#[test]
fn header_skips_rows_of_whitespace_data() {
    let d = Dir::new("header_whitespace");
    d.write("d", "x y\n1 2\n\n3 4\n");
    let program = "copy thru { next at $1, $2 }\n";
    // Without the option the header row is a data error, at row 1.
    let r = run_in(d.path(), &["-d", "d"], program);
    assert_eq!(r.code, 1, "{}", r.err);
    assert!(r.err.contains("row 1 field 1"), "{}", r.err);
    // With it the row is skipped, and the empty line is not a row.
    let r = run_in(d.path(), &["-d", "d", "--header", "1"], program);
    assert_eq!(r.code, 0, "{}", r.err);
    assert_eq!(r.out.matches("<circle").count(), 2, "{}", r.out);
    // A count beyond the rows leaves none; a non-number is a usage error.
    let r = run_in(d.path(), &["-d", "d", "--header", "9"], program);
    assert_eq!(r.code, 0, "{}", r.err);
    assert_eq!(r.out.matches("<circle").count(), 0, "{}", r.out);
    let r = run_in(d.path(), &["--header", "x"], "frame\n");
    assert_eq!(r.code, 2, "{}", r.err);
    assert!(r.err.contains("not a row count: x"), "{}", r.err);
}

#[test]
fn json_data_diagnostic_has_row_and_field() {
    let d = Dir::new("json_row_field");
    d.write("d", "1 2\n3 4\nx 5\n");
    let r = run_in(
        d.path(),
        &["-d", "d", "--format", "json"],
        "copy thru { next at $1, $2 }\n",
    );
    assert_eq!(r.code, 1, "{}", r.err);
    assert_eq!(r.err.lines().count(), 1, "{}", r.err);
    for key in [
        "\"origin\":\"d\"",
        "\"row\":3,",
        "\"field\":1,",
        "\"line\":null,",
        "\"column\":null,",
        "\"start\":null,",
        "\"end\":null,",
        "\"code\":\"grap.data-not-number\"",
    ] {
        assert!(r.err.contains(key), "{key}: {}", r.err);
    }
    // A diagnostic in the program has the keys, null.
    let r = run_in(d.path(), &["--format", "json"], "x = 1/0\n");
    assert!(r.err.contains("\"row\":null,\"field\":null"), "{}", r.err);
    assert!(r.err.contains("\"line\":1,\"column\":"), "{}", r.err);
}

#[test]
fn max_output_bytes_is_limit_output() {
    let d = Dir::new("max_output");
    let r = run_in(d.path(), &["--max-output-bytes", "10"], "frame\n");
    assert_eq!(r.code, 1, "{}", r.err);
    assert!(r.err.contains("limit.output"), "{}", r.err);
    assert_eq!(r.out, "");
    let r = run_in(d.path(), &["--max-output-bytes", "x"], "frame\n");
    assert_eq!(r.code, 2, "{}", r.err);
    assert!(r.err.contains("not a byte count: x"), "{}", r.err);
    // A limit that fits still renders.
    let r = run_in(d.path(), &["--max-output-bytes", "100000"], "frame\n");
    assert_eq!(r.code, 0, "{}", r.err);
}

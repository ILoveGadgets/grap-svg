"""Run grap-svg's library corpus and diagnostics suites under Miri.

    check_platforms.py [--sample N] [--target T]... [--json]

Miri interprets the test as the target would see it: word size, endianness and target cfg.
It does not model hardware floating point or the real OS, so it cannot find a difference
that only the hardware or the OS makes. See docs/notes/snapshots.md in the eqn-svg repository.

Each suite runs in its own `systemd-run --user --scope` with MemoryMax=6G and no swap,
under `timeout -k 10` of the per-suite time limit (`--timeout`, default an hour).

Each target runs the suites in SUITES, one after another, and is `pass`, `fail` or
`skipped: <reason>`: it passes only if every suite passes, fails if any suite fails, and is
skipped if a suite could not run. A skip never counts as a pass.
Exit 0 if no target fails and at least one ran; 1 if a target fails or none ran; 2 for a
usage error.
"""
import argparse
import os
import re
import subprocess
import sys
import time

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)  # python3 -I drops the script directory
import toollib  # noqa: E402
from toollib import say  # noqa: E402

TOOL = "check_platforms"
ROOT = os.path.dirname(HERE)

DEFAULT_TARGETS = [
    "i686-unknown-linux-gnu",
    "arm-unknown-linux-gnueabi",
    "s390x-unknown-linux-gnu",
    "aarch64-apple-darwin",
    "x86_64-pc-windows-gnu",
]
DEFAULT_SAMPLE = 200
# (package, test binary, test names, row kinds). A suite passes only when it reports
# "test result: ok. K passed" with K the number of names, and, when sampled, exactly one
# "checked K of N <kind>" line for each of its row kinds (one per sampled test), each with
# K at least 1. Its rows are the sum over those lines. The diagnostics are never sampled,
# so they have no row kind.
SUITES = [
    ("grap-svg", "corpus_library", ["library_snapshots_match"], ["cases"]),
    ("grap-svg", "diagnostics", ["each_case_fires", "each_option_case_fires"], []),
]
# Each child's memory cap: the machine has no swap, and Miri can grow without bound.
MEMORY_MAX = "6G"

# Output that means the target could not run the test at all, not that the test failed.
SKIPS = [
    ("can't find crate for `std`", "can't find crate for `std`"),
    (r"unsupported operation: ([^\n]*)", None),
    (r"error: failed to build sysroot[^\n]*", None),
    (r"error: the (?:toolchain|component)[^\n]*", None),
    (r"error: [^\n]*(?:miri|Miri)[^\n]* (?:is not supported|does not support)[^\n]*", None),
]
CHECKED = re.compile(r"checked (\d+) of (\d+) (cases)")
FAILED = re.compile(r"test result: FAILED|panicked at|^error: test failed", re.M)


def limited(argv, seconds):
    """`argv` in a memory-capped scope with no swap, killed after `seconds`."""
    return ["systemd-run", "--user", "--scope", "-q", "-p", f"MemoryMax={MEMORY_MAX}",
            "-p", "MemorySwapMax=0", "timeout", "-k", "10", str(seconds), *argv]


def command(target, suite, timeout):
    package, binary, tests, _ = suite
    return limited(["cargo", "+nightly", "miri", "test", "-p", package, "--target", target,
                    "--test", binary, "--", "--nocapture", *tests], timeout)


def skip_reason(text):
    """Why the output says the target could not run, or None."""
    for pattern, fixed in SKIPS:
        m = re.search(pattern, text)
        if m:
            return fixed or " ".join(m.group(0).split())[:200]
    return None


def check_suite(target, suite, sample, timeout):
    """Run one suite on one target: a dict with result, seconds, checked, total, detail."""
    package, binary, tests, kinds = suite
    sample_text = str(sample)
    env = dict(os.environ, MIRIFLAGS="-Zmiri-disable-isolation",
               GRAP_SNAPSHOT_SAMPLE=sample_text)
    start = time.monotonic()
    try:
        # `timeout` inside the scope kills the run; this is only a backstop.
        p = subprocess.run(command(target, suite, timeout), cwd=ROOT, env=env,
                           capture_output=True, text=True, errors="replace",
                           timeout=timeout + 60)
        out, code = p.stdout + "\n" + p.stderr, p.returncode
        if code == 124:
            out, code = out + f"\ntimed out after {timeout} seconds", None
        elif code == 137:
            out, code = out + "\ntimed out or killed (exit 137, e.g. MemoryMax)", None
    except subprocess.TimeoutExpired:
        out, code = f"timed out after {timeout} seconds", None
    except OSError as e:
        out, code = f"cannot run systemd-run: {toollib.oserror(e)}", None
    seconds = time.monotonic() - start
    r = {"suite": f"{package}/{binary}", "seconds": round(seconds, 1), "checked": None,
         "total": None, "detail": ""}
    counts = [(int(k), int(n), kind) for k, n, kind in CHECKED.findall(out)]
    if counts:
        r["checked"], r["total"] = sum(c[0] for c in counts), sum(c[1] for c in counts)
    if code == 0:
        # A pass needs every test to have run and, when sampled, at least one row.
        if not re.search(rf"test result: ok\. {len(tests)} passed", out):
            r["detail"] = (f"exit 0, but not all {len(tests)} tests ran "
                           f"(no \"test result: ok. {len(tests)} passed\")")
        elif sample > 1 and (wrong := [kind for kind in kinds
                                         if [c[2] for c in counts].count(kind) != 1]):
            r["detail"] = ("exit 0, but not exactly one \"checked\" line of "
                           + ", ".join(wrong) + ": a test did not say how many rows it checked")
        elif sample > 1 and kinds and min(c[0] for c in counts) < 1:
            r["detail"] = "exit 0, but a test checked no row"
        r["result"] = "fail" if r["detail"] else "pass"
        if r["detail"]:
            r["detail"] += "\n" + "\n".join(out.strip().splitlines()[-15:])
    elif code is not None and FAILED.search(out):
        r["result"] = "fail"
    elif code is not None and (reason := skip_reason(out)):
        r["result"] = "skipped: " + reason
    else:
        r["result"] = "fail"
    if r["result"] == "fail" and not r["detail"]:
        r["detail"] = "\n".join(out.strip().splitlines()[-25:])
    return r


def check(target, sample, timeout):
    """Run every suite on a target, stopping at the first that does not pass."""
    suites = []
    for suite in SUITES:
        suites.append(check_suite(target, suite, sample, timeout))
        if suites[-1]["result"] != "pass":
            break
    bad = suites[-1]
    r = {"target": target, "seconds": round(sum(s["seconds"] for s in suites), 1),
         "checked": suites[0]["checked"], "total": suites[0]["total"], "detail": "",
         "suites": suites}
    if bad["result"] == "pass":
        r["result"] = "pass"
    elif bad["result"] == "fail":
        r["result"] = "fail"
        r["detail"] = f"suite {bad['suite']} failed\n" + bad["detail"]
    else:
        r["result"] = bad["result"]
    return r


def positive(s):
    n = int(s)
    if n < 1:
        raise ValueError(s)
    return n


def main(argv):
    ap = toollib.ArgumentParser(prog="check_platforms.py", description=__doc__.split("\n\n")[0])
    ap.add_argument("--sample", type=positive, default=DEFAULT_SAMPLE,
                    help="check every N-th corpus case (default %(default)s)")
    ap.add_argument("--target", action="append", dest="targets",
                    help="a target triple; repeatable (default: five targets)")
    ap.add_argument("--json", action="store_true", help="print the results as JSON")
    ap.add_argument("--timeout", type=positive, default=3600, help=argparse.SUPPRESS)
    a = ap.parse_args(argv)
    targets = a.targets or DEFAULT_TARGETS
    results = []
    for t in targets:
        say(f"{TOOL}: {t} ...", file=sys.stderr)
        results.append(check(t, a.sample, a.timeout))
    ran = [r for r in results if r["result"] in ("pass", "fail")]
    failed = [r for r in results if r["result"] == "fail"]
    if a.json:
        print(toollib.json_text({"sample": a.sample, "targets": results,
                                    "ran": len(ran), "failed": len(failed)}, indent=2))
    else:
        every = "every row" if a.sample == 1 else f"one row in {a.sample}"
        say(f"Corpus and diagnostics suites under Miri, {every}:")
        for r in results:
            say(f"  {r['target']}: {r['result']} ({r['seconds']} s)")
            for u in r["suites"]:
                n = f", {u['checked']} of {u['total']} rows" if u["checked"] is not None else ""
                say(f"    {u['suite']}: {u['result']} ({u['seconds']} s{n})")
        for r in failed:
            say("", f"{r['target']} failed:", *("  " + l for l in r["detail"].splitlines()))
        if not ran:
            say("no target ran")
        say(f"{len(ran) - len(failed)} passed, {len(failed)} failed, "
            f"{len(results) - len(ran)} skipped")
    if failed or not ran:
        if a.json and not ran:
            say("no target ran", file=sys.stderr)
        sys.exit(1)


if __name__ == "__main__":
    toollib.run(TOOL, main, sys.argv[1:])

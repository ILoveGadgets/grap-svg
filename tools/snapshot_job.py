"""The Linux snapshot job: every corpus suite, the no_std build and, with --miri, the
library corpus and diagnostics suites under Miri on other targets.

    snapshot_job.py [--miri] [--sample N] [--json]

The suites run one after another, each in its own `systemd-run --user --scope` with
MemoryMax=6G and no swap, under `timeout -k 10 1800` (Miri: 21600, for five targets):

  1-3. grap-svg's corpus, without and with the math feature, and its library corpus,
       in debug;
  4-6. the same three in --release;
  7.   the no_std build of the library, for thumbv7em-none-eabihf, from nightly's
       installed rust-src (`--offline`: it never downloads);
  8.   with --miri, `check_platforms.py --sample N` (default 200).

Each suite is `pass`, `fail` or `skipped: <reason>`. A passing Miri step is followed
by check_platforms.py's report, each target and suite with its result and time. The
no_std build is skipped, not failed, when the toolchain or rust-src it needs is not
installed; Miri is skipped without --miri. Every other suite must run. A failure does
not stop the job. The sampling and update variables of the suites
(GRAP_SNAPSHOT_SAMPLE and the like) are cleared, so each suite checks everything and
rewrites nothing.

Exit 0 if no suite failed and every suite that must run ran; 1 otherwise; 2 for a
usage error. See docs/notes/snapshots.md in the eqn-svg repository.
"""
import os
import re
import subprocess
import sys
import time

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)  # python3 -I drops the script directory
import toollib  # noqa: E402
from toollib import say  # noqa: E402

TOOL = "snapshot_job"
ROOT = os.path.dirname(HERE)
CHECK_PLATFORMS = os.path.join(HERE, "check_platforms.py")

MEMORY_MAX = "6G"
SECONDS = 1800
# check_platforms.py runs two suites on each of five targets, about a quarter of an hour
# at --sample 50, and caps each child itself.
MIRI_SECONDS = 21600
MIRI_SUITE = "miri (check_platforms.py)"
DEFAULT_SAMPLE = 200

# Variables that would make a suite check less, or rewrite a manifest.
CLEARED = ["GRAP_SNAPSHOT_SAMPLE", "GRAP_SNAPSHOT_UPDATE", "GRAP_SNAPSHOT_IDS"]

NATIVE = [
    ("grap-svg corpus", ["-p", "grap-svg", "--test", "corpus"]),
    ("grap-svg corpus, math", ["-p", "grap-svg", "--features", "math", "--test", "corpus"]),
    ("grap-svg corpus_library", ["-p", "grap-svg", "--test", "corpus_library"]),
]
NO_STD = ["cargo", "+nightly", "build", "--offline", "-Zbuild-std=core,alloc",
          "--target", "thumbv7em-none-eabihf", "-p", "grap-svg", "--lib"]

# Output of the no_std build that means a part of the toolchain is not installed.
NO_STD_SKIPS = [
    r"error: [^\n]*toolchain[^\n]* is not installed[^\n]*",
    r"unable to build with the standard library[^\n]*\n[^\n]*rustup component add rust-src[^\n]*",
    r"error: [^\n]*rust-src[^\n]*",
]


def suites(miri, sample):
    """(name, argv, optional, skip patterns) for each suite, in order. argv None: skipped
    with the reason in the patterns' place."""
    out = [(name, ["cargo", "test", *args], False, []) for name, args in NATIVE]
    out += [(f"{name}, release", ["cargo", "test", "--release", *args], False, [])
            for name, args in NATIVE]
    out.append(("no_std build", NO_STD, True, NO_STD_SKIPS))
    if miri:
        out.append((MIRI_SUITE,
                    [sys.executable, "-I", CHECK_PLATFORMS, "--sample", str(sample)],
                    False, []))
    else:
        out.append((MIRI_SUITE, None, True, "--miri not given"))
    return out


def limited(argv, seconds):
    """`argv` in a memory-capped scope with no swap, killed after `seconds`."""
    return ["systemd-run", "--user", "--scope", "-q", "-p", f"MemoryMax={MEMORY_MAX}",
            "-p", "MemorySwapMax=0", "timeout", "-k", "10", str(seconds), *argv]


def run_suite(name, argv, optional, skips):
    """Run one suite: a dict with name, command, optional, result, seconds, detail."""
    r = {"name": name, "command": " ".join(argv) if argv else None, "optional": optional,
         "seconds": 0.0, "detail": ""}
    if argv is None:
        r["result"] = "skipped: " + skips
        return r
    seconds = MIRI_SECONDS if name == MIRI_SUITE else SECONDS
    env = {k: v for k, v in os.environ.items() if k not in CLEARED}
    start = time.monotonic()
    try:
        p = subprocess.run(limited(argv, seconds), cwd=ROOT, env=env, capture_output=True,
                           text=True, errors="replace", timeout=seconds + 60)
        out, code = p.stdout + "\n" + p.stderr, p.returncode
        if code == 124:
            out += f"\ntimed out after {seconds} seconds"
        elif code == 137:
            out += "\ntimed out or killed (exit 137, e.g. MemoryMax)"
    except subprocess.TimeoutExpired:
        out, code = f"timed out after {seconds} seconds", None
    except OSError as e:
        out, code = f"cannot run systemd-run: {toollib.oserror(e)}", None
    r["seconds"] = round(time.monotonic() - start, 1)
    if code == 0:
        r["result"] = "pass"
        if name == MIRI_SUITE:
            # check_platforms.py's report: each target and suite, its result and time.
            r["detail"] = p.stdout.strip()
        return r
    if code not in (None, 124, 137):
        for pattern in skips:
            m = re.search(pattern, out)
            if m:
                r["result"] = "skipped: " + " ".join(m.group(0).split())[:200]
                return r
        if name == MIRI_SUITE and code == 1 and re.search(r"^no target ran$", out, re.M):
            r["result"] = "skipped: no target ran"
            r["detail"] = "\n".join(out.strip().splitlines()[-25:])
            return r
    r["result"] = "fail"
    r["detail"] = "\n".join(out.strip().splitlines()[-25:])
    return r


def positive(s):
    n = int(s)
    if n < 1:
        raise ValueError(s)
    return n


def main(argv):
    ap = toollib.ArgumentParser(prog="snapshot_job.py", description=__doc__.split("\n\n")[0])
    ap.add_argument("--miri", action="store_true",
                    help="also run check_platforms.py, the suites under Miri")
    ap.add_argument("--sample", type=positive, default=DEFAULT_SAMPLE,
                    help="check_platforms.py's sample (default %(default)s)")
    ap.add_argument("--json", action="store_true", help="print the results as JSON")
    a = ap.parse_args(argv)
    results = []
    for name, cmd, optional, skips in suites(a.miri, a.sample):
        say(f"{TOOL}: {name} ...", file=sys.stderr)
        results.append(run_suite(name, cmd, optional, skips))
    failed = [r for r in results if r["result"] == "fail"]
    skipped = [r for r in results if r["result"].startswith("skipped")]
    missing = [r["name"] for r in skipped if not r["optional"]]
    passed = len(results) - len(failed) - len(skipped)
    if a.json:
        print(toollib.json_text({"suites": results, "passed": passed,
                                    "failed": len(failed), "skipped": len(skipped),
                                    "missing": missing}, indent=2))
    else:
        say("The Linux snapshot job:")
        for r in results:
            took = f" ({r['seconds']} s)" if r["command"] else ""
            say(f"  {r['name']}: {r['result']}{took}")
        for r in results:
            if r["result"] == "pass" and r["detail"]:
                say("", f"{r['name']} report:", *r["detail"].splitlines())
        for r in failed:
            say("", f"{r['name']} failed: {r['command']}",
                *("  " + l for l in r["detail"].splitlines()))
        for name in missing:
            say(f"a suite that must run did not: {name}")
        say(f"{passed} passed, {len(failed)} failed, {len(skipped)} skipped")
    if failed or missing:
        sys.exit(1)


if __name__ == "__main__":
    toollib.run(TOOL, main, sys.argv[1:])

"""Tests for snapshot_job.py, with fake `systemd-run` and `timeout` on PATH.

The fake `timeout` stands in for every command the job runs: it logs the command, and
the environment variables the job must clear, and answers by the FAKE_* variables.
"""
import json, os, stat, subprocess, sys, tempfile, unittest

HERE = os.path.dirname(os.path.abspath(__file__))
TOOL = os.path.join(HERE, "snapshot_job.py")

FAKE_SYSTEMD_RUN = r'''#!/bin/sh
args=""
while [ $# -gt 0 ]; do
  case "$1" in
    -p) args="$args $1 $2"; shift 2 ;;
    -*) args="$args $1"; shift ;;
    *) break ;;
  esac
done
echo "systemd-run$args" >> "$FAKE_LOG"
exec "$@"
'''

FAKE_TIMEOUT = r'''#!/bin/sh
echo "timeout $1 $2 $3" >> "$FAKE_LOG"
shift 3
cmd="$*"
echo "RUN $cmd GSAMPLE=$GRAP_SNAPSHOT_SAMPLE UPDATE=$GRAP_SNAPSHOT_UPDATE IDS=$GRAP_SNAPSHOT_IDS" >> "$FAKE_LOG"
if [ -n "$FAKE_FAIL" ] && [ "${cmd#*"$FAKE_FAIL"}" != "$cmd" ]; then
  printf 'boom \033[2J\001 x\n' >&2
  echo "test result: FAILED. 0 passed; 1 failed"; exit 101
fi
if [ -n "$FAKE_SLOW" ] && [ "${cmd#*"$FAKE_SLOW"}" != "$cmd" ]; then exit 124; fi
if [ -n "$FAKE_KILLED" ] && [ "${cmd#*"$FAKE_KILLED"}" != "$cmd" ]; then exit 137; fi
case "$cmd" in
  *build-std*)
    case "$FAKE_NOSTD" in
      nosrc) echo 'error: "/x/lib/rustlib/src/rust/library/Cargo.lock" does not exist, unable to build with the standard library, try:' >&2
             echo '        rustup component add rust-src --toolchain nightly' >&2; exit 101 ;;
      notool) echo "error: toolchain 'nightly-x86_64-unknown-linux-gnu' is not installed" >&2; exit 1 ;;
      broken) echo "error[E0425]: cannot find value x" >&2; exit 101 ;;
      nostdcrate) echo "error[E0463]: can't find crate for \`std\`" >&2
                  echo "  = note: the \`thumbv7em-none-eabihf\` target may not be installed" >&2; exit 101 ;;
    esac
    echo "Finished"; exit 0 ;;
  *check_platforms.py*)
    case "$FAKE_MIRI" in
      none) echo "no target ran"; echo "0 passed, 0 failed, 5 skipped"; exit 1 ;;
      fail) echo "i686-unknown-linux-gnu: fail"; echo "0 passed, 1 failed, 0 skipped"; exit 1 ;;
    esac
    echo "Corpus and diagnostics suites under Miri, one row in 7:"
    echo "  i686-unknown-linux-gnu: pass (5.0 s)"
    echo "    grap-svg/corpus_library: pass (4.0 s, 4 of 158 rows)"
    echo "progress on stderr" >&2
    echo "5 passed, 0 failed, 0 skipped"; exit 0 ;;
esac
echo "test result: ok. 3 passed"
exit 0
'''

NATIVE = [
    "cargo test -p grap-svg --test corpus",
    "cargo test -p grap-svg --features math --test corpus",
    "cargo test -p grap-svg --test corpus_library",
    "cargo test --release -p grap-svg --test corpus",
    "cargo test --release -p grap-svg --features math --test corpus",
    "cargo test --release -p grap-svg --test corpus_library",
    "cargo +nightly build --offline -Zbuild-std=core,alloc --target thumbv7em-none-eabihf "
    "-p grap-svg --lib",
]


class SnapshotJob(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        bindir = os.path.join(self.tmp.name, "bin")
        os.mkdir(bindir)
        for name, text in (("systemd-run", FAKE_SYSTEMD_RUN), ("timeout", FAKE_TIMEOUT)):
            path = os.path.join(bindir, name)
            with open(path, "w") as f:
                f.write(text)
            os.chmod(path, os.stat(path).st_mode | stat.S_IXUSR)
        self.log = os.path.join(self.tmp.name, "log")
        self.env = {"PATH": bindir + os.pathsep + "/usr/bin:/bin", "FAKE_LOG": self.log}

    def run_tool(self, *args):
        return subprocess.run([sys.executable, "-I", TOOL, *args], capture_output=True,
                              text=True, env=self.env)

    def runs(self):
        with open(self.log) as f:
            return [l[4:].split(" GSAMPLE=")[0] for l in f.read().splitlines()
                    if l.startswith("RUN ")]

    def test_every_suite_passes_without_miri(self):
        r = self.run_tool()
        self.assertEqual(r.returncode, 0, r.stdout + r.stderr)
        self.assertEqual(self.runs(), NATIVE)
        lines = r.stdout.splitlines()
        self.assertEqual(sum(": pass (" in l for l in lines), len(NATIVE), r.stdout)
        self.assertIn("miri (check_platforms.py): skipped: --miri not given", r.stdout)
        self.assertIn("7 passed, 0 failed, 1 skipped", r.stdout)

    def test_each_suite_runs_capped_and_timed(self):
        self.run_tool("--miri")
        with open(self.log) as f:
            lines = [l for l in f.read().splitlines() if not l.startswith("RUN ")]
        scope = "systemd-run --user --scope -q -p MemoryMax=6G -p MemorySwapMax=0"
        self.assertEqual(lines[:2 * len(NATIVE)], [scope, "timeout -k 10 1800"] * len(NATIVE))
        # Miri across five targets takes far longer than a native suite.
        self.assertEqual(lines[2 * len(NATIVE):], [scope, "timeout -k 10 21600"])

    def test_a_failure_fails_the_job_and_the_rest_still_run(self):
        self.env["FAKE_FAIL"] = "--features math --test corpus"
        r = self.run_tool()
        self.assertEqual(r.returncode, 1, r.stdout)
        self.assertEqual(self.runs(), NATIVE)
        self.assertIn("grap-svg corpus, math: fail", r.stdout)
        self.assertIn("grap-svg corpus, math, release: fail", r.stdout)
        self.assertIn("grap-svg corpus_library: pass", r.stdout)
        self.assertIn("5 passed, 2 failed, 1 skipped", r.stdout)

    def test_a_failure_is_pictured(self):
        self.env["FAKE_FAIL"] = "-p grap-svg --test corpus"
        r = self.run_tool()
        for c in "\x1b\x01":
            self.assertNotIn(c, r.stdout + r.stderr)
        self.assertIn("boom ␛[2J␁ x", r.stdout)
        r = self.run_tool("--json")
        for c in "\x1b\x01":
            self.assertNotIn(c, r.stdout + r.stderr)
        suite = json.loads(r.stdout)["suites"][0]
        self.assertEqual(suite["result"], "fail")
        self.assertIn("boom \x1b[2J\x01 x", suite["detail"])

    def test_a_time_out_is_a_failure(self):
        self.env["FAKE_SLOW"] = "-p grap-svg --test corpus_library"
        r = self.run_tool()
        self.assertEqual(r.returncode, 1)
        self.assertIn("grap-svg corpus_library: fail", r.stdout)
        self.assertIn("timed out after 1800 seconds", r.stdout)
        self.assertNotIn("killed", r.stdout)

    def test_a_killed_suite_is_named_as_killed(self):
        self.env["FAKE_KILLED"] = "-p grap-svg --test corpus_library"
        r = self.run_tool()
        self.assertEqual(r.returncode, 1)
        self.assertIn("grap-svg corpus_library: fail", r.stdout)
        self.assertIn("timed out or killed (exit 137, e.g. MemoryMax)", r.stdout)

    def test_a_no_std_build_that_reaches_for_std_fails(self):
        # The libraries are no_std: needing `std` there is a defect, not a missing part.
        self.env["FAKE_NOSTD"] = "nostdcrate"
        r = self.run_tool()
        self.assertEqual(r.returncode, 1, r.stdout)
        self.assertIn("no_std build: fail", r.stdout)
        self.assertIn("can't find crate for `std`", r.stdout)

    def test_no_std_build_without_rust_src_is_skipped(self):
        for mode, reason in (("nosrc", "rust-src"), ("notool", "is not installed")):
            self.env["FAKE_NOSTD"] = mode
            r = self.run_tool()
            self.assertEqual(r.returncode, 0, r.stdout + r.stderr)
            line = next(l for l in r.stdout.splitlines() if "no_std build:" in l)
            self.assertIn("no_std build: skipped: ", line)
            self.assertIn(reason, line)
            self.assertIn("6 passed, 0 failed, 2 skipped", r.stdout)

    def test_a_no_std_build_that_does_not_compile_fails(self):
        self.env["FAKE_NOSTD"] = "broken"
        r = self.run_tool()
        self.assertEqual(r.returncode, 1)
        self.assertIn("no_std build: fail", r.stdout)
        self.assertIn("cannot find value x", r.stdout)

    def test_miri_runs_check_platforms_with_the_sample(self):
        r = self.run_tool("--miri", "--sample", "7")
        self.assertEqual(r.returncode, 0, r.stdout + r.stderr)
        last = self.runs()[-1]
        self.assertTrue(last.endswith("check_platforms.py --sample 7"), last)
        self.assertIn("-I", last.split())
        self.assertIn("miri (check_platforms.py): pass", r.stdout)
        self.assertIn("8 passed, 0 failed, 0 skipped", r.stdout)

    def test_a_passing_miri_run_keeps_its_per_target_report(self):
        r = self.run_tool("--miri", "--sample", "7")
        self.assertEqual(r.returncode, 0, r.stdout + r.stderr)
        self.assertIn("miri (check_platforms.py) report:", r.stdout)
        self.assertIn("  i686-unknown-linux-gnu: pass (5.0 s)", r.stdout)
        self.assertIn("    grap-svg/corpus_library: pass (4.0 s, 4 of 158 rows)", r.stdout)
        self.assertNotIn("progress on stderr", r.stdout)
        r = self.run_tool("--miri", "--json")
        miri = json.loads(r.stdout)["suites"][-1]
        self.assertIn("i686-unknown-linux-gnu: pass (5.0 s)", miri["detail"])

    def test_miri_default_sample_is_200(self):
        self.run_tool("--miri")
        self.assertTrue(self.runs()[-1].endswith("check_platforms.py --sample 200"))

    def test_miri_that_ran_no_target_fails_the_job(self):
        self.env["FAKE_MIRI"] = "none"
        r = self.run_tool("--miri")
        self.assertEqual(r.returncode, 1, r.stdout)
        self.assertIn("miri (check_platforms.py): skipped: no target ran", r.stdout)
        self.assertIn("a suite that must run did not: miri (check_platforms.py)", r.stdout)

    def test_a_miri_failure_fails_the_job(self):
        self.env["FAKE_MIRI"] = "fail"
        r = self.run_tool("--miri")
        self.assertEqual(r.returncode, 1)
        self.assertIn("miri (check_platforms.py): fail", r.stdout)
        self.assertIn("i686-unknown-linux-gnu: fail", r.stdout)

    def test_sampling_and_update_variables_are_cleared(self):
        self.env.update(GRAP_SNAPSHOT_SAMPLE="5", GRAP_SNAPSHOT_UPDATE="1",
                        GRAP_SNAPSHOT_IDS="basic-line")
        r = self.run_tool()
        self.assertEqual(r.returncode, 0)
        with open(self.log) as f:
            for l in f.read().splitlines():
                if l.startswith("RUN "):
                    self.assertTrue(l.endswith(
                        "GSAMPLE= UPDATE= IDS="), l)

    def test_json(self):
        self.env["FAKE_NOSTD"] = "nosrc"
        r = self.run_tool("--json")
        self.assertEqual(r.returncode, 0, r.stderr)
        data = json.loads(r.stdout)
        self.assertEqual(len(data["suites"]), len(NATIVE) + 1)
        self.assertEqual([s["command"] for s in data["suites"][:len(NATIVE)]], NATIVE)
        nostd = data["suites"][len(NATIVE) - 1]
        self.assertEqual(nostd["name"], "no_std build")
        self.assertTrue(nostd["optional"])
        self.assertTrue(nostd["result"].startswith("skipped: "))
        self.assertFalse(data["suites"][0]["optional"])
        self.assertEqual((data["passed"], data["failed"], data["skipped"]), (6, 0, 2))
        self.assertEqual(data["missing"], [])

    def test_usage_error_is_2(self):
        self.assertEqual(self.run_tool("--sample", "0").returncode, 2)
        self.assertEqual(self.run_tool("--bogus").returncode, 2)

    def test_no_systemd_run_is_a_failure_not_a_traceback(self):
        self.env["PATH"] = "/nonexistent"
        r = self.run_tool()
        self.assertEqual(r.returncode, 1, r.stdout + r.stderr)
        self.assertNotIn("Traceback", r.stderr)
        self.assertIn("cannot run systemd-run", r.stdout)


if __name__ == "__main__":
    unittest.main()

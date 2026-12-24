"""Tests for check_platforms.py, each against a fake `cargo` on PATH."""
import json, os, stat, subprocess, sys, tempfile, unittest

HERE = os.path.dirname(os.path.abspath(__file__))
TOOL = os.path.join(HERE, "check_platforms.py")

# The fake cargo behaves by the target named after `--target`; it logs its arguments and
# the environment variables the tool must set.
FAKE = r'''#!/bin/sh
echo "$@ MIRIFLAGS=$MIRIFLAGS SAMPLE=$GRAP_SNAPSHOT_SAMPLE" >> "$FAKE_LOG"
while [ $# -gt 0 ]; do
  if [ "$1" = "--target" ]; then t="$2"; fi
  if [ "$1" = "--test" ]; then bin="$2"; fi
  shift
done
# corpus_library runs one test and reports its rows as "cases"; diagnostics runs two and
# reports no rows.
case "$bin" in
  corpus_library) rows="checked 4 of 158 cases"; passed="test result: ok. 1 passed" ;;
  diagnostics) rows=""; passed="test result: ok. 2 passed" ;;
esac
case "$t" in
  slow-*) echo "unsupported operation: would be a skip" >&2; exit 124 ;;
  killed-*) echo "unsupported operation: would be a skip" >&2; exit 137 ;;
  good-*) [ -n "$FAKE_NOCHECK" ] || echo "$rows" >&2; echo "$passed" ; exit 0 ;;
  half-*) echo "$rows" >&2
          if [ "$bin" = diagnostics ]; then echo "test result: ok. 1 passed"; else echo "$passed"; fi
          exit 0 ;;
  skipcl-*) if [ "$bin" = corpus_library ]; then echo "error[E0463]: can't find crate for \`std\`" >&2; exit 101; fi
            echo "$rows" >&2; echo "$passed"; exit 0 ;;
  skipdg-*) if [ "$bin" = diagnostics ]; then echo "error[E0463]: can't find crate for \`std\`" >&2; exit 101; fi
            echo "$rows" >&2; echo "$passed"; exit 0 ;;
  dgfail-*) if [ "$bin" = diagnostics ]; then echo "test result: FAILED. 1 passed; 1 failed"; exit 101; fi
            echo "$rows" >&2; echo "$passed"; exit 0 ;;
  dgctl-*) if [ "$bin" = diagnostics ]; then printf 'dg boom \033[2J\001 x\n' >&2; echo "test result: FAILED. 0 passed; 2 failed"; exit 101; fi
           echo "$rows" >&2; echo "$passed"; exit 0 ;;
  bad-*) echo "digest mismatch in case basic-line" >&2; echo "test result: FAILED. 0 passed; 1 failed"; exit 101 ;;
  nostd-*) echo "error[E0463]: can't find crate for \`std\`" >&2; exit 101 ;;
  ctl-*) printf 'boom \033[2J\001 x\n' >&2; echo "test result: FAILED. 0 passed; 1 failed"; exit 101 ;;
  zero-*) echo "checked 0 of 158 cases" >&2; echo "$passed"; exit 0 ;;
  none-*) echo "running 0 tests"; echo "test result: ok. 0 passed"; exit 0 ;;
  quiet-*) echo "$passed"; exit 0 ;;
esac
exit 101
'''

# The fake wrappers log their own arguments, up to the command, then run it.
FAKE_SYSTEMD_RUN = r'''#!/bin/sh
args=""
while [ $# -gt 0 ]; do
  case "$1" in
    -p) args="$args $1 $2"; shift 2 ;;
    -*) args="$args $1"; shift ;;
    *) break ;;
  esac
done
echo "systemd-run$args" >> "$FAKE_WRAP_LOG"
exec "$@"
'''
FAKE_TIMEOUT = r'''#!/bin/sh
echo "timeout $1 $2 $3" >> "$FAKE_WRAP_LOG"
shift 3
exec "$@"
'''


class Platforms(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        bindir = os.path.join(self.tmp.name, "bin")
        os.mkdir(bindir)
        for name, text in (("cargo", FAKE), ("systemd-run", FAKE_SYSTEMD_RUN),
                           ("timeout", FAKE_TIMEOUT)):
            path = os.path.join(bindir, name)
            with open(path, "w") as f:
                f.write(text)
            os.chmod(path, os.stat(path).st_mode | stat.S_IXUSR)
        self.log = os.path.join(self.tmp.name, "log")
        self.wrap_log = os.path.join(self.tmp.name, "wrap")
        self.env = {"PATH": bindir + os.pathsep + "/usr/bin:/bin", "FAKE_LOG": self.log,
                    "FAKE_WRAP_LOG": self.wrap_log}

    def run_tool(self, *args):
        return subprocess.run([sys.executable, "-I", TOOL, *args], capture_output=True,
                              text=True, env=self.env)

    def test_pass_fail_skip_summary(self):
        r = self.run_tool("--target", "good-a", "--target", "bad-b", "--target", "nostd-c")
        self.assertEqual(r.returncode, 1, r.stdout + r.stderr)
        self.assertIn("good-a: pass", r.stdout)
        self.assertIn("bad-b: fail", r.stdout)
        self.assertIn("nostd-c: skipped: can't find crate for `std`", r.stdout)

    def test_all_skipped_is_not_success(self):
        r = self.run_tool("--target", "nostd-a", "--target", "nostd-b")
        self.assertEqual(r.returncode, 1)
        self.assertIn("no target ran", r.stdout + r.stderr)

    def test_pass_and_skip_is_success(self):
        r = self.run_tool("--target", "good-a", "--target", "nostd-b")
        self.assertEqual(r.returncode, 0, r.stdout + r.stderr)

    def test_a_pass_that_checked_nothing_is_a_failure(self):
        r = self.run_tool("--target", "quiet-a")
        self.assertEqual(r.returncode, 1)
        self.assertIn("quiet-a: fail", r.stdout)
        self.assertIn("suite grap-svg/corpus_library failed", r.stdout)
        self.assertIn("not exactly one \"checked\" line of cases", r.stdout)

    def test_checking_zero_cases_is_a_failure(self):
        r = self.run_tool("--target", "zero-a")
        self.assertEqual(r.returncode, 1)
        self.assertIn("zero-a: fail", r.stdout)
        self.assertIn("suite grap-svg/corpus_library failed", r.stdout)
        self.assertIn("a test checked no row", r.stdout)

    def test_running_zero_tests_is_a_failure(self):
        for sample in ("200", "1"):
            r = self.run_tool("--target", "none-a", "--sample", sample)
            self.assertEqual(r.returncode, 1, sample)
            self.assertIn("none-a: fail", r.stdout)

    def test_sample_one_passes_without_a_checked_line(self):
        self.env["FAKE_NOCHECK"] = "1"
        r = self.run_tool("--target", "good-a", "--sample", "1")
        self.assertEqual(r.returncode, 0, r.stdout)
        self.assertIn("Corpus and diagnostics suites under Miri, every row:", r.stdout)

    def test_environment_and_command(self):
        r = self.run_tool("--target", "good-a", "--sample", "7")
        self.assertEqual(r.returncode, 0)
        self.assertIn("Corpus and diagnostics suites under Miri, one row in 7:", r.stdout)
        with open(self.log) as f:
            line = f.read()
        self.assertIn("+nightly miri test -p grap-svg --target good-a --test corpus_library "
                      "-- --nocapture library_snapshots_match", line)
        self.assertIn("+nightly miri test -p grap-svg --target good-a --test diagnostics "
                      "-- --nocapture each_case_fires each_option_case_fires", line)
        self.assertEqual(line.count("MIRIFLAGS=-Zmiri-disable-isolation"), 2)
        self.assertEqual(line.count(" SAMPLE=7"), 2)

    def test_each_suite_runs_in_a_memory_limited_scope_under_a_time_limit(self):
        r = self.run_tool("--target", "good-a", "--timeout", "99")
        self.assertEqual(r.returncode, 0, r.stdout + r.stderr)
        with open(self.wrap_log) as f:
            lines = f.read().splitlines()
        self.assertEqual(lines, [
            "systemd-run --user --scope -q -p MemoryMax=6G -p MemorySwapMax=0",
            "timeout -k 10 99",
        ] * 2)

    def test_a_suite_killed_by_its_time_limit_fails(self):
        r = self.run_tool("--target", "slow-a", "--timeout", "5")
        self.assertEqual(r.returncode, 1)
        self.assertIn("slow-a: fail", r.stdout)
        self.assertIn("timed out after 5 seconds", r.stdout)
        self.assertNotIn("killed", r.stdout)

    def test_a_suite_killed_is_named_as_killed_not_only_timed_out(self):
        r = self.run_tool("--target", "killed-a", "--timeout", "5")
        self.assertEqual(r.returncode, 1)
        self.assertIn("killed-a: fail", r.stdout)
        self.assertIn("timed out or killed (exit 137, e.g. MemoryMax)", r.stdout)

    def test_a_grap_diagnostics_failure_fails_the_target(self):
        r = self.run_tool("--target", "dgfail-a")
        self.assertEqual(r.returncode, 1)
        self.assertIn("suite grap-svg/diagnostics failed", r.stdout)

    def test_a_target_passes_only_when_both_suites_pass(self):
        r = self.run_tool("--target", "good-a")
        self.assertEqual(r.returncode, 0, r.stdout)
        self.assertIn("grap-svg/corpus_library: pass", r.stdout)
        self.assertIn("4 of 158 rows", r.stdout)
        self.assertIn("grap-svg/diagnostics: pass", r.stdout)

    def test_a_short_diagnostics_suite_fails_and_is_named(self):
        r = self.run_tool("--target", "half-a")
        self.assertEqual(r.returncode, 1)
        self.assertIn("half-a: fail", r.stdout)
        self.assertIn("suite grap-svg/diagnostics failed", r.stdout)
        self.assertIn("not all 2 tests ran", r.stdout)

    def test_a_skip_in_either_suite_skips_the_target(self):
        for t in ("skipcl-a", "skipdg-a"):
            r = self.run_tool("--target", t, "--target", "good-b")
            self.assertEqual(r.returncode, 0, r.stdout + r.stderr)
            self.assertIn(f"{t}: skipped: can't find crate for `std`", r.stdout)
            self.assertIn("1 passed, 0 failed, 1 skipped", r.stdout)

    def test_a_failed_first_suite_skips_the_second(self):
        r = self.run_tool("--target", "bad-a", "--json")
        self.assertEqual(r.returncode, 1)
        t = json.loads(r.stdout)["targets"][0]
        self.assertEqual(t["result"], "fail")
        self.assertEqual([u["suite"] for u in t["suites"]], ["grap-svg/corpus_library"])
        with open(self.log) as f:
            lines = f.read().splitlines()
        self.assertEqual(len(lines), 1)
        self.assertNotIn("diagnostics", lines[0])
        r = self.run_tool("--target", "bad-a")
        self.assertIn("suite grap-svg/corpus_library failed", r.stdout)
        self.assertNotIn("grap-svg/diagnostics", r.stdout)

    def test_a_diagnostics_failure_is_pictured_and_named(self):
        r = self.run_tool("--target", "dgctl-a")
        self.assertEqual(r.returncode, 1)
        for c in "\x1b\x01":
            self.assertNotIn(c, r.stdout + r.stderr)
        self.assertIn("suite grap-svg/diagnostics failed", r.stdout)
        self.assertIn("␛", r.stdout)
        r = self.run_tool("--target", "dgctl-a", "--json")
        for c in "\x1b\x01":
            self.assertNotIn(c, r.stdout + r.stderr)
        detail = json.loads(r.stdout)["targets"][0]["detail"]
        self.assertIn("dg boom \x1b[2J\x01 x", detail)

    def test_default_sample_and_targets(self):
        self.run_tool("--target", "good-a")
        with open(self.log) as f:
            self.assertIn("SAMPLE=200", f.read())

    def test_json(self):
        r = self.run_tool("--target", "good-a", "--target", "nostd-b", "--json")
        data = json.loads(r.stdout)
        self.assertEqual([t["target"] for t in data["targets"]], ["good-a", "nostd-b"])
        self.assertEqual(data["targets"][0]["result"], "pass")
        self.assertEqual([u["suite"] for u in data["targets"][0]["suites"]],
                         ["grap-svg/corpus_library", "grap-svg/diagnostics"])
        self.assertEqual(data["targets"][0]["suites"][0]["checked"], 4)
        self.assertIsNone(data["targets"][0]["suites"][1]["checked"])
        self.assertTrue(data["targets"][1]["result"].startswith("skipped: "))

    def test_usage_error_is_2(self):
        self.assertEqual(self.run_tool("--sample", "0").returncode, 2)
        self.assertEqual(self.run_tool("--bogus").returncode, 2)

    def test_control_chars_in_cargo_output_are_pictured(self):
        r = self.run_tool("--target", "ctl-a")
        self.assertEqual(r.returncode, 1)
        for c in "\x1b\x01":
            self.assertNotIn(c, r.stdout + r.stderr)
        self.assertIn("␛", r.stdout + r.stderr)
        # In the JSON report they are escaped instead: none reaches the terminal raw,
        # and `detail` decodes to the output as it was.
        r = self.run_tool("--target", "ctl-a", "--json")
        self.assertEqual(r.returncode, 1)
        for c in "\x1b\x01":
            self.assertNotIn(c, r.stdout + r.stderr)
        self.assertIn("\\u001b", r.stdout)
        detail = json.loads(r.stdout)["targets"][0]["detail"]
        self.assertIn("\x1b[2J\x01", detail)

    def test_control_chars_in_a_target_name_are_pictured(self):
        r = self.run_tool("--target", "good-\x1b[2J")
        self.assertNotIn("\x1b", r.stdout + r.stderr)


if __name__ == "__main__":
    unittest.main()

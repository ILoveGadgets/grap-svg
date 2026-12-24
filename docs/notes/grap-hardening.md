# grap-svg hardening (stage B5): the gate

The B5 gate was run from 9 to 10 November 2026, on branch `grap-hardening` at 4f6a945, on x86-64 Linux with 8 cores, 15 GiB and no swap. The fuzz hours and the property run were at 4f6a945 itself. The Miri run found one fault, in a test and not in the library (finding 1 below). Its fix and the snapshot job's report are in the gate commit, `Close stage B5`, and the passing snapshot job run (the third, `snapshot_job-2.log`) and the done-means ran on that tree. No fuzz target and no property found a library defect, so no output changed and `corpus/grap/snapshots.tsv` is untouched.

Before the gate, the stage did this (design §8 has the entries marked B5):

- `rad` for `radius`;
- layout's warnings kept when layout fails;
- logarithmic line and grid lookups;
- the carriage return escaped in XML;
- `--defs` refusing anything but a regular file, in both tools;
- the CLI and test gaps;
- shared invariant checkers and property tests;
- the five grap fuzz targets;
- the grap corpus through the library and under Miri;
- the Linux snapshot job and the no_std build;
- the `tools/grap` LOW findings.

There is no C API: the owner dropped it on 6 November 2026, and B5 ran without `grap-svg-capi` (design §8).

## Fuzzing: an hour per entry point

The five grap targets of `fuzz/README.md` ran for `-max_total_time=3600` each, at most three at once and with nothing else heavy running. Each was seeded first with `python3 -I fuzz/seed.py`, which kept the corpora grown in Task 4 and added the seeds, and each ran with `-dict=fuzz/grap.dict` (133 words). The settings were eqn_pipeline's from A6, for every target: `-rss_limit_mb=2048 -timeout=60` and `ASAN_OPTIONS=quarantine_size_mb=32`. Each ran in its own `systemd-run --user --scope -p MemoryMax=3G -p MemorySwapMax=0 timeout -k 30 3700`, with `EQN_FUZZ_STATS=1`. `grap_pipeline`, `grap_limits` and `grap_hook` ran from 23:56 to 00:56, and `grap_highlight` and `grap_colour` from 00:56 to 01:56.

| Target | Hour | Runs | exec/s | Coverage at the start (cov / ft) | Coverage at the end (cov / ft) | Corpus at start → end | Peak RSS (MiB) | Result |
| --- | --- | ---: | ---: | --- | --- | --- | ---: | --- |
| `grap_pipeline` | 23:56–00:56 | 407,902 | 113 | 7,124 / 21,004 | 7,955 / 28,490 | 1,423 files → 2,709 units (1,148 KB) | 326 | Done, exit 0 |
| `grap_limits` | 23:56–00:56 | 899,972 | 250 | 7,018 / 25,870 | 8,198 / 41,324 | 1,493 files → 4,384 units (1,117 KB) | 328 | Done, exit 0 |
| `grap_hook` | 23:56–00:56 | 325,319 | 90 | 3,888 / 10,208 | 3,965 / 11,880 | 1,657 files → 1,243 units (310 KB) | 257 | Done, exit 0 |
| `grap_highlight` | 00:56–01:56 | 3,582,236 | 994 | 694 / 3,570 | 712 / 4,112 | 1,172 files → 949 units (385 KB) | 139 | Done, exit 0 |
| `grap_colour` | 00:56–01:56 | 3,889,154 | 1,080 | 3,033 / 4,582 | 3,038 / 4,630 | 1,948 files → 432 units (40 KB) | 153 | Done, exit 0 |

The columns are A6's.

- **Start and end counts.** The start count is the files libFuzzer read. At load it keeps only the files that add a feature, so most of the drop happens there. The end count is the units in its corpus in memory when the run stopped.
- **Coverage.** The start coverage is libFuzzer's at `INITED`.
- **Peak RSS.** This is the fuzz process's maximum resident set, from `/usr/bin/time -v`. libFuzzer's own last `rss:` was 326, 327, 257, 138 and 152 MB.

No target wrote a crash, timeout, OOM or `slow-unit` file, and no LeakSanitizer report appeared. The peaks were a sixth of the 2,048 MB limit, far below eqn_pipeline's 1,142 MB at A6. So the 2,048 MB, 60 s settings were never approached, and the RSS creep A6 saw did not appear here.

**`Ok` shares** (`EQN_FUZZ_STATS=1`), against the bars of `fuzz/README.md`. Each window below runs from one power of two to the next.

| Target | Bar | Last full window | Cumulative at its end | Result |
| --- | ---: | --- | --- | --- |
| `grap_pipeline` | 15% | 18.9% (131,072 to 262,144) | 18.5% at 262,144 | above |
| `grap_hook` | 10% | 23.7% (131,072 to 262,144) | 22.7% at 262,144 | above |
| `grap_colour` | 2% | 4.7% (1,048,576 to 2,097,152) | 4.5% at 2,097,152 | above |

`grap_pipeline`'s share held between 18.1% and 18.9% from 16,384 inputs on, a little below the 19% of the first two-minute runs. `grap_colour`'s rose over the hour, from 3.1% at two minutes to 4.5%, so its `Ok` path ran about 94,000 times. `grap_limits` and `grap_highlight` print no share.

### Findings and what was done

The fuzz hours found nothing. The other steps found two things, neither a library defect.

1. **The Miri run on `x86_64-pc-windows-gnu`, `corpus_library`: an unsupported operation.**
   - **What happened.** The failing snapshot job (the second of three runs; 02:01–03:31) failed in its Miri step on the fifth target. The other four passed. `library_snapshots_match` stopped at `bar-stacked`, the one sampled case that reads a named copy (`copy "FILE"`), with `unsupported operation: CreateFileW: FILE_FLAG_OPEN_REPARSE_POINT is only supported with CREATE_NEW`.
   - **Why.** The binary's named-copy walk (`src/bin/grapsvg/files.rs`, `named_path`) calls `symlink_metadata` on each component, and Miri's Windows shim cannot run that. This is Miri's limit, not the library's or the binary's. On Windows itself `symlink_metadata` is an ordinary call. The case renders through the library, and its walk runs natively in `corpus.rs`, so nothing was wrong with either.
   - **What was done.** Under `cfg(all(miri, windows))` the test now answers a named copy with none (`NoNamedCopies`, `tests/corpus_library.rs`), and skips and counts the case that asked for one. That target then passed alone, `check_platforms.py --sample 50 --target x86_64-pc-windows-gnu`: 1,039 s, `corpus_library` 3 of 158 rows. Then the whole job passed (below).
   - **Coverage.** Task 5 had run the grap Miri suites only on i686, which is why this was not seen before. The other four targets still read `bar-stacked`'s named copy.
2. **The snapshot job hid its Miri report when it passed.** `snapshot_job.py` kept `check_platforms.py`'s output only for a failure. So a passing Miri step showed `pass` and no per-target or per-suite results. A target that `check_platforms.py` skipped would not have shown either, since a skip does not fail it. The first job, which was aborted, was stopped a few minutes into Miri for this. The job now prints the report after a passing Miri step, and puts it in `detail` with `--json`. The test is `test_a_passing_miri_run_keeps_its_per_target_report`, `tools/test_snapshot_job.py`: RED `'miri (check_platforms.py) report:' not found`, then GREEN. `snapshots.md` says so.

The fuzz logs, `times` files, artifacts directories (empty), the property and snapshot job logs, and the done-means outputs are kept, untracked, under `target/b5-gate/`.

## Property tests at 20,000 cases

| Command | Result | Time | Peak RSS |
| --- | --- | ---: | ---: |
| `PROPTEST_CASES=20000 cargo test --release -p grap-svg --test properties`, alone, in a 6G scope | 11 passed, 0 failed | 138 s (01:57–01:59), 133 s of tests | 309 MB |

No failure was saved to `grap-svg/proptest-regressions/`. `render_keeps_the_invariants` asserts its own `Ok` floor of 15%, and it held at 20,000 cases. The hook property's case count is proptest's default too, so it also ran 20,000 cases. `deep_nesting_keeps_the_invariants` was the slowest, at over a minute.

## Other platforms under Miri: the snapshot job

The gate ran `python3 -I tools/snapshot_job.py --miri --sample 50` alone. Its third, passing run took 5,485 s, from 03:52 to 05:23, after the fix to finding 1. It peaked at 871 MiB, the largest single child. Each suite ran in its own 6G scope.

| Suite | Result | Time |
| --- | --- | ---: |
| `eqn-svg snapshots` | pass | 1.1 s |
| `grap-svg corpus` | pass | 1.0 s |
| `grap-svg corpus, math` | pass | 1.4 s |
| `grap-svg corpus_library` | pass | 0.2 s |
| the same four, `--release` | pass, pass, pass, pass | 0.1, 1.8, 1.1, 0.9 s |
| `figure-base determinism` | pass | 0.2 s |
| `no_std build` (thumbv7em-none-eabihf) | pass | 0.3 s |
| `miri (check_platforms.py)` | pass | 5,477 s |

11 passed, 0 failed, 0 skipped. The native suites and the no_std build were already built, so their times are run times. A cold build takes minutes.

Under Miri, each target ran four suites:

- eqn's snapshots, 22 of 1,088 rows;
- figure-base's determinism, 1,904 of 95,125 rows;
- grap's `corpus_library`, 4 of 158 cases, or 3 on Windows;
- grap's diagnostics.

| Target | What it stands for | eqn snapshots | determinism | grap corpus_library | grap diagnostics | Total |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| `i686-unknown-linux-gnu` | 32-bit `usize` | 472 s | 548 s | 48 s, 4 of 158 | 116 s | 1,184 s |
| `arm-unknown-linux-gnueabi` | 32-bit ARM, soft-float ABI | 473 s | 494 s | 49 s, 4 of 158 | 115 s | 1,130 s |
| `s390x-unknown-linux-gnu` | big-endian | 468 s | 427 s | 47 s, 4 of 158 | 115 s | 1,057 s |
| `aarch64-apple-darwin` | macOS on Apple silicon | 471 s | 432 s | 48 s, 4 of 158 | 115 s | 1,066 s |
| `x86_64-pc-windows-gnu` | Windows | 464 s | 428 s | 35 s, 3 of 158 | 115 s | 1,041 s |

5 passed, 0 failed, 0 skipped. The grap sample of 50 is `basic-line`, `layout-invis-side`, `injection-number-dollar-1` (an error case, from CSV) and `bar-stacked` (a named copy, skipped on Windows). Every sampled output had its digest in the manifest, and every sampled error case had its code. So no case differed by word size, byte order or target `cfg`. This is the first run of the grap suites on any target but i686.

### What Miri does not cover

These are A6's limits (`hardening.md`, `snapshots.md`), with grap's own added:

- **Hardware floating point, the real OS, and speed and memory** on each platform. Miri emulates IEEE operations and shims the OS.
- **The sample.** Each target checked every 50th grap case, 4 of 158 (3 on Windows), and every 50th eqn row.
- **Three diagnostics cases.** grap's `limit.items`, `limit.steps` and `limit.tokens` are skipped under `cfg(miri)` (`MIRI_SKIPS`, `tests/diagnostics.rs`): the million steps of `limit.steps` ran Miri out of 32-bit address space on i686. They run natively only.
- **The four `math-typeset` corpus cases**: `math-typeset-labels`, `math-typeset-defs`, `math-typeset-error` and `bccb-out-mechanics-fig-orbit`. `check_platforms.py` runs `corpus_library` without `--features math`, so they are not run under Miri. eqn-svg's typesetting reaches each target only through eqn's own snapshots.
- **On Windows, a case that reads a named copy** (finding 1).
- **The binary.** Its argument parsing, its output writing and its diagnostics' text are checked on the host only, by `corpus.rs`. Its data reading is shared with `corpus_library`, so it is checked on each target.
- **The rest of the suite.** The property tests, the CLI tests and the fuzz targets ran on the host only.
- **The no_std build** compiles the three libraries for a bare-metal target and runs nothing there.

### Platforms still unchecked on real hardware

Only x86-64 Linux has run grap-svg's tests natively. None of the five Miri targets has run on real hardware: i686 Linux, 32-bit ARM Linux, big-endian s390x Linux, Apple-silicon macOS and Windows (`x86_64-pc-windows-gnu`). Nor have 64-bit ARM Linux, Windows with MSVC, WebAssembly or a real `thumbv7em` board. SVG has been viewed only in Firefox on Linux.

## The rest of the gate

The checks ran one after another from 05:24, each in a 6G scope, on the tree of the gate commit.

| Check | Result | Time |
| --- | --- | ---: |
| `cargo test --workspace` | 745 passed, 0 failed, 0 ignored, over 45 test runs (doctests included) | 146 s |
| `cargo test -p grap-svg --features math` | 321 passed, 0 failed, over 21 test runs | 11 s |
| `cargo clippy --workspace --all-targets -- -D warnings` | clean | |
| the same with `--features grap-svg/math` | clean | |
| `cargo fmt --all --check` | clean | |
| `RUSTDOCFLAGS=-Dwarnings cargo doc --workspace --no-deps` | clean | 2 s |
| `python3 -I -m unittest discover -s tools/grap -p 'test_*.py'` | 75 tests, OK | 23 s |
| `tools/test_check_platforms.py`, `tools/test_snapshot_job.py` | 28 and 18 tests, OK | 2 s |
| `tools/sicm`: `test_tools.py`, `test_mathml_norm.py`, `test_chapter_tools.py` | 50, 19 and 101 tests, OK (see below) | 19 s |
| `tools/fonts/test_fonts.py`, `tools/figure/test_figure_tools.py` | 12 and 8 tests, OK | 4 s |
| `tools/grap/gen_data.py --check`, `tools/grap/bccb_extract.py --check` | both exit 0 | |
| `bccb check` (Lamina's debug build, read-only) on `corpus/grap/bccb/latency.bccb`, `mechanics.bccb`, `plots.bccb` | each exit 0, no diagnostics | |
| `bccb check corpus/sicm/sicm-ch5.bccb` | exit 0, 0 errors, 7 hints (H0101, cross-document references) | |
| `cargo tree -p grap-svg -e normal` | `grap-svg` → `figure-base`, nothing else | |

`test_chapter_tools.py` first failed 3 of its 101 tests. All three were `font_page.py` refusing a stale `target/debug/fontcmp`: the binary was older than `eqn-svg/src/bin/eqnsvg.rs`, which B5's Task 2 changed. That file is not one of fontcmp's sources, so `cargo build -p fontcmp` had nothing to rebuild. After `touch tools/fontcmp/src/main.rs` and `cargo build -p fontcmp` relinked it, all 101 passed. The check compares every eqn-svg source, binaries included, with the binary's time, so it can ask for a rebuild that cargo does not do (carry-over, "Can wait").

Lamina's debug build gives the chapter 7 hints and no warnings, where A6's release build gave 7 W0108 warnings and 7 hints. The two builds are different, and the chapter is unchanged since A6.

## Design §7, grap-svg, against the evidence

- **"Every example in `corpus/grap/` renders with `grapsvg`, and each is reviewed by eye once and held as a snapshot."**
  - **Renders.** All 158 cases render, or fail as expected, against `snapshots.tsv`: `corpus.rs` with and without `--features math`, in debug and release, in the snapshot job and in `cargo test`.
  - **Reviewed.** B3 and B4 reviewed every case by eye (`grap-corpus.md`, `grap-extensions.md`). B5 added `circle-rad`, viewed against Faber in Task 1.
  - **Held.** Since B5 the library path holds the same rows (`corpus_library.rs`).
  - **Holds.**
- **"All degenerate-data and injection cases behave as spec §6 and §5.2 require."**
  - **The evidence.** `tests/degenerate.rs`, `tests/injection.rs` and their corpus cases are in `cargo test --workspace` and the corpus snapshots.
  - **Changes.** The only change B5 made to them was the carriage-return escape in `injection-string-math-all` (Task 1, design §8).
  - **Fuzzing.** The colour-cell injections were fuzzed for an hour by `grap_colour`, which checks that only a cell of a colour's shape renders: no finding.
  - **Holds.**
- **"The same independence rules as eqn-svg hold, and the B5 hardening has passed."**
  - **Dependencies.** `cargo tree -p grap-svg -e normal` shows figure-base only. The crate is `no_std` + alloc, `#![forbid(unsafe_code)]`, and builds for `thumbv7em-none-eabihf`. There is no `HashMap`, and the maths is `figure_base::math`'s.
  - **Repeat runs.** Output is byte-identical across them: `check_render` renders twice in every property case and every fuzz input.
  - **The hardening.** The B5 hardening passed:
    - an hour per fuzz target with no finding (the five targets and the entry points they reach are in design §8, "an hour per entry point");
    - the properties at 20,000 cases;
    - the snapshot job with Miri on five targets;
    - the done-means above.
  - **Holds.**

## What the gate leaves

- The items in `carry-over-to-next-plans.md`, "After B5" and "Can wait". These include:
  - the `--defs` and named-copy window, which is not closed;
  - `--defs <(…)` refused (ruling 2);
  - no real hardware but x86-64 Linux.
- **The Miri step takes an hour and a half at `--sample 50`:** 1,040 to 1,180 s per target, nearly all of it eqn's snapshots and figure-base's determinism. The grap suites add about 160 s per target.
- **`grap_hook` is the slowest target**, at 90 exec/s. It renders a ten-string program twice per input, with a fake hook's scenes of up to 300 nested groups. Its coverage grew little over the hour (3,888 to 3,965 `cov`), as its program is fixed.

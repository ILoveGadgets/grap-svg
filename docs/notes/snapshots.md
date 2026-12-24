# The grap corpus snapshots

The method is eqn-svg's: `docs/notes/snapshots.md` in the `eqn-svg` repository describes the mismatch report, the runs under Miri and the snapshot job, of which `tools/snapshot_job.py` and `tools/check_platforms.py` here are grap's copies.

## The corpus

`corpus/grap/snapshots.tsv` pins the output of every case in `corpus/grap/cases.tsv`. The test `grap-svg/tests/corpus.rs` runs the `grapsvg` binary on each case, with `corpus/grap/` as its working directory and an environment holding `PATH` only, so that locale cannot leak in. `corpus/grap/README.md` gives the index format and how to add a case. The corpus is our own work, MIT OR Apache-2.0.

| Test | Checks |
|---|---|
| `corpus_snapshots_match` | each case's exit code agrees with `expect` (0 for `ok`, 1 for `error:CODE`, whose first JSON diagnostic must carry CODE), and each output's length and digest equal its row |
| `manifest_versions_match` | the manifest's first line records the library's `MATH_VERSION`, `PRNG_VERSION` and `METRICS_VERSION` |
| `index_is_well_formed` | ids are unique and equal the file path without `.grap`, with `/` as `-`; files exist; `args` and tags are in their sets; the manifest has one row per case, in order |
| `every_topic_has_a_case` | each tag in `REQUIRED_TAGS` is covered; each task extends it, and the last makes it equal to `TAGS` |
| `expect_ok_case_that_errors_fails`, `missing_file_names_the_case` | the harness fails, naming the case, for an `ok` case that errors and for a missing file, through the same `check_case` the snapshot test uses |
| `library_snapshots_match` (`tests/corpus_library.rs`) | each case rendered through `render_svg_with`, not the binary: an `ok` case's SVG, with its final newline, has its row's length and digest; an error case's first diagnostic has its `expect` code (the stderr bytes are not compared), and a source diagnostic in the program is located in it (`check_located`) |

`corpus.rs` runs a subprocess, which Miri cannot, so `corpus_library.rs` is the corpus test that runs under Miri. It includes the binary's data reading (`src/bin/grapsvg/files.rs`, which reads `-d`, the named copies with all their refusals, and the CSV of `csv.rs`), its `-D` reading (`args.rs`) and, with `--features math`, its `EqnLabels` (`math.rs`) by `#[path]`, so the two paths share one reader, and passes the options `grapsvg` passes: no `label_math` for a case without the `math-typeset` tag (`--no-math`), the binary's typesetting for one with it, and the warnings of `--defs` first. An argument `grapsvg` would refuse, such as `-D x=inf`, is a fault, never a skip. A case it cannot reproduce is skipped and counted, with the reason: a `math-typeset` case without the feature (four today), and an argument other than `-d`, `--csv`, `--header`, `-D` and, with the feature, `--defs` (none today). The test prints `GRAP_SNAPSHOT_SAMPLE=N: checked K of M cases` and one `skipped` line per reason. If its SVG differs from the manifest's while `corpus.rs` passes, the library path and the binary differ, which is a fault in one of them. When it was written, all 158 cases matched with the feature, and 154 without it, in debug and release.

### The manifest

The first line is `# MATH_VERSION=<n> PRNG_VERSION=<n> METRICS_VERSION=<n>`, and the second names the update command. Each row is `id<TAB>kind<TAB>bytes<TAB>sha256hex`, in `cases.tsv` order. `kind` is `svg` for an `ok` case, whose output is standard output, and `error` for an error case, whose output is standard error under `--format json`.

### Environment

- `GRAP_SNAPSHOT_UPDATE=1` rewrites the manifest from a fresh run, and passes. Any other value is an error, and it refuses to run with `GRAP_SNAPSHOT_IDS`.
- `GRAP_SNAPSHOT_IDS=id,id` checks only the cases named.
- `GRAP_SNAPSHOT_SAMPLE=N` (the library test only) checks every N-th case, from the first, as `EQN_SNAPSHOT_SAMPLE` does; `tools/check_platforms.py` sets it under Miri.

A mismatch is reported as for eqn: at most 20 cases, each with the old and new lengths and the first differing line (or the first 200 bytes when the old output is not kept), cleaned through `figure_base::terminal`. Outputs are kept by digest under `target/tmp/grap-snapshot-outputs/`, and the changed ids go to `target/tmp/grap-snapshot-changed-ids.txt`, one per line in case order. A passing run deletes that file.

A case that does not behave as its `expect` says, or whose file is missing, fails and names the case. Its error is never snapshotted as the expected output.

### Updating

1. Run `cargo test -p grap-svg --test corpus` and read the list.
2. Review the changed cases by eye.
3. Run `GRAP_SNAPSHOT_UPDATE=1 cargo test -p grap-svg --test corpus`.
4. Commit the manifest with the change that caused it. It must pass in debug and in release (`cargo test --release`), against the same manifest.

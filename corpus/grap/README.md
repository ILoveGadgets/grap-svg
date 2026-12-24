# The grap example corpus

The cases here are our own work, licensed Apache-2.0 as the crate is. All data is invented. The corpus sits outside every crate.

## The index

`cases.tsv` has one case per line, tab-separated: `id`, `file`, `args`, `expect`, `oracle`, `covers`. Lines starting with `#` are comments.

| Field | Meaning |
|---|---|
| `id` | the file path relative to this directory, without `.grap`, with `/` as `-` (`basic/line.grap` is `basic-line`) |
| `file` | the `.grap` path relative to this directory |
| `args` | extra `grapsvg` arguments separated by spaces, or `-`. Only `-d PATH`, `--defs PATH`, `--csv`, `--header N` and `-D NAME=VAL` are allowed. A path is relative to this directory and has no spaces |
| `expect` | `ok`, or `error:CODE` for the first diagnostic's code |
| `oracle` | `faber`, or `none:WORD` giving the reason (`none:csv`, `none:extension`, `none:faber-syntax`, `none:faber-limit`, `none:faber-empty`, `none:default-data`) |
| `covers` | a comma list of tags from the fixed set in `grap-svg/tests/corpus.rs` |

Data files live beside the case that reads them, and a `copy` names them by plain file name (`copy "bad.d"`). `grapsvg` runs with this directory as its working directory, so `-d PATH` is relative to it.

## Adding a case

1. Write the `.grap` file, and any data beside it.
2. Add its row to `cases.tsv`, with the id the file's path gives.
3. Run `cargo test -p grap-svg --test corpus` (with `--features math` for a `math-typeset` case), which fails until the manifest has the case.
4. Review the new output by eye, then run `GRAP_SNAPSHOT_UPDATE=1 cargo test -p grap-svg --features math --test corpus` and commit the manifest with the case.

## The snapshots

`snapshots.tsv` pins the bytes of each case: the SVG for an `ok` case, and standard error under `--format json` for an error case.

Two tests read it. `grap-svg/tests/corpus.rs` runs the `grapsvg` binary on each case, and is the one that writes the manifest. `grap-svg/tests/corpus_library.rs` renders each case through the library, with the binary's own data reading and, with `--features math`, its eqn typesetting, included by `#[path]`. It checks each `ok` case's SVG against its row, and each error case's first code against `expect`. It has no subprocess, so it runs under Miri (`tools/check_platforms.py`), and `GRAP_SNAPSHOT_SAMPLE=N` checks every N-th case. A case it cannot reproduce is skipped and counted with its reason: a `math-typeset` case without the feature, or an argument other than `-d`, `--csv`, `--header`, `-D` and, with the feature, `--defs`. So a new kind of argument in `cases.tsv` needs the test taught to read it, or the case goes unchecked there. See `docs/notes/snapshots.md`.

## Bar charts, the macro library and typeset maths

Bar charts are in `bar/`. The source-text fallback of `math "..."` labels is covered by the `math-fallback` cases.

Typeset `math` labels are the `math-typeset` cases (`math/typeset-*.grap`, and `bccb-out/mechanics-fig-orbit.grap`, extracted from `bccb/mechanics.bccb`). They need `grapsvg` built with `--features math`, which typesets through eqn-svg; `--defs PATH` reads eqn definitions (`math/mech.defs`). Faber has no such feature, so their oracle is `none:extension`. The corpus test runs them only with the feature; without it, it skips them, prints how many, and keeps their rows when it rewrites the manifest. Every other case runs with `--no-math` (a hidden `grapsvg` option), so it means the same in both builds. Write the snapshots with `GRAP_SNAPSHOT_UPDATE=1 cargo test -p grap-svg --features math --test corpus`.

## The oracle's inputs must be trusted

`tools/grap/oracle.py` runs Faber's grap 1.47, which executes `sh` on a program that asks for it, so the oracle is not a sandbox. Run it only on cases committed here, which are our own text. The refusal of a source with the word `sh` is a tripwire against accident, not a defence: macros and `copy` get past it. Never point it at a file you do not trust. Every child runs under resource limits (1 GiB of address space, 20 s of CPU, 256 MiB of file size, 64 MiB of output per stream, 90 s per case), since an unbounded grap once exhausted the owner's memory.

# grap-svg

Bentley and Kernighan's grap language, which draws graphs from data, written as SVG: a Rust crate and the `grapsvg` command-line tool.

The source and any data are treated as untrusted: every resource is bounded, nothing panics on any input, and equal inputs give equal bytes. The crate is `no_std` with `alloc` and has no unsafe code. It is a new implementation, written from public descriptions of the language, with no code from any other grap. It is not published on crates.io yet.

## Building

grap-svg depends on two crates of the `eqn-svg` repository: figure-base, and, for labels in mathematical notation (the `math` feature), eqn-svg. Cargo fetches them from <https://github.com/ILoveGadgets/eqn-svg>, at the commit `Cargo.lock` records, so `cargo build --features math` builds the library and `grapsvg` with nothing else checked out. `cargo update` moves to the newest commit.

To build against your own checkout of eqn-svg instead, put this in `.cargo/config.toml` (which git ignores):

```toml
[patch."https://github.com/ILoveGadgets/eqn-svg"]
figure-base = { path = "../eqn-svg/figure-base" }
eqn-svg = { path = "../eqn-svg/eqn-svg" }
```

## Layout

| Path | Contents |
| --- | --- |
| [`grap-svg/`](grap-svg/README.md) | The crate, with the `grapsvg` tool |
| `docs/specs/grap-svg-spec.md` | The specification |
| `docs/notes/` | Records of the work: the language stage, the corpus review against Faber's grap, the extensions, the snapshots, the hardening gate. [`docs/README.md`](docs/README.md) says how to read them |
| [`corpus/grap/`](corpus/grap/README.md) | 158 example programs with their data, each pinned as a snapshot |
| `tools/grap/` | Tools for the corpus: the comparison with Faber's grap, the review page, the data generator |
| `tools/snapshot_job.py`, `tools/check_platforms.py` | The snapshot job, and the corpus under Miri for 32-bit, big-endian and other targets |
| [`fuzz/`](fuzz/README.md) | The fuzz targets, one per public entry point |

## Using grapsvg

```
grapsvg [-o FILE] [-d FILE] [--csv] [--header N] [-D NAME=VAL]... [--resolved] [--format json] [-h] [--] [input.grap]
```

`grapsvg --help` explains each option. A diagnostic in data counts data rows (after any `--header` rows, empty lines skipped), not file lines. See [`grap-svg/README.md`](grap-svg/README.md).

## The grap corpus

[`corpus/grap/`](corpus/grap/README.md) holds 158 example programs with their data (Apache-2.0, all data invented), each pinned as a snapshot by `cargo test -p grap-svg --test corpus`. [`docs/notes/grap-corpus.md`](docs/notes/grap-corpus.md) records the review against Faber's grap.

## Tests

```
cargo test --workspace --features math
cargo test --workspace
python3 -I tools/grap/test_grap_tools.py
python3 -I tools/test_snapshot_job.py
python3 -I tools/test_check_platforms.py
```

`cargo test` does not run the Python tests.

## Licence

Apache-2.0: see [LICENSE](LICENSE) and [NOTICE](NOTICE). The corpus is our own work under the same licence, and all its data is invented.

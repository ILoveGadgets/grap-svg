# Fuzz targets

`cargo-fuzz` targets for grap-svg, one per public entry point. Each target but
`grap_colour` runs one of the invariant checkers of grap-svg's property tests whole, and
`grap_colour` runs two of their parts with checks of its own. The checkers are
`grap-svg/tests/common/invariants.rs`, included by `#[path]` in `src/lib.rs` as
`grap_fuzz::invariants`. A target panics with the checker's message when one fails. A
panic, an abort, a timeout or an allocation over the RSS limit is a finding (§3 of the
figure-base specification, `docs/specs/figure-base.md` in the eqn-svg repository).

The crate, `grap-fuzz`, is its own workspace, outside the repository's. It needs nightly
and `cargo-fuzz` 0.13 (`cargo install cargo-fuzz`). Run every command here from the
repository root.

## Targets and their inputs

| Target | Entry point | Input |
| --- | --- | --- |
| `grap_pipeline` | grap's `render` and `render_svg_with`, default `Options`, through `check_render` (`check_render_no_data` with no data) | UTF-8: the source, a NUL, then the rows of the default data source in grap's whitespace format. No NUL: no data source. |
| `grap_limits` | The same under caller `Limits`, and `render_svg_with` under them against the default limits | 24 bytes of limits (`grap_limits_from`), then a `grap_pipeline` input |
| `grap_highlight` | grap's `highlight`, through `check_highlight`, twice alike | UTF-8 |
| `grap_colour` | `render` and `render_svg_with` of one of `COLOUR_PROGRAMS`, `copy thru { next at $1, $2 color "$3" }`, the same unquoted, and a circle's `fill` unquoted and quoted, over rows `1 2 CELL` and `2 3 CELL` | A form byte (mod 4), then UTF-8: the cell |
| `grap_hook` | `render` and `render_svg_with` of `HOOK_PROGRAM` (`math` side, tick, format, macro, point and plotted strings) with a fake `LabelMath` built by `arbitrary`, through `check_render_no_data` (so every diagnostic passes `check_located`'s checks) | Any bytes |

An input that is not UTF-8 where UTF-8 is wanted returns at once. So that mutation does
not waste inputs on that, every target but `grap_hook`, which takes any bytes, has a
custom mutator (`fuzz_mutator!`, through `mutate_with`): libFuzzer's own mutation, then
`repair_utf8`, which leaves the header (`grap_limits`'s 24 bytes of limits,
`grap_colour`'s form byte) alone and replaces each byte of an invalid UTF-8 sequence with
an ASCII character, a letter, a digit, a space or common punctuation, cut to the size
allowed on a char boundary.

On three mutations in four, `grap_pipeline`, `grap_limits` and `grap_highlight` then call
`mend_grap_bad_chars`, which replaces characters that grap's lexer refuses as
`grap.bad-char` with ones it takes. So most inputs get past the lexer, and a quarter
still bring it a bad character. grap's names are ASCII, so it replaces every character
that is not ASCII grap (`is_grap_bad_char`, which a unit test holds to `highlight`), and
a `\` that does not end its line, outside a string (to its closing quote or the line's
end) and a comment (`#` to the line's end), and only in the program: the rows after the
first NUL are data, which take any character. `grap_colour` repairs UTF-8 alone, since
its cell is a data field and never lexed.

A custom mutator also turns off libFuzzer's `-len_control`, and inputs would then soon
fill `-max_len`, where a long mutated input seldom parses. So a mutation may grow an
input by a quarter, or to 256 bytes, and only one in sixteen may grow it to `-max_len`.

`grap_limits` reads its limits (`grap_limits_from`, over the shared `limits_from`) from
the first `LIMITS_BYTES`, 24, as six little-endian `u32`s: `max_tokens`, `max_depth`,
`max_steps`, `max_items`, `max_output_bytes`, `max_input_bytes`. `max_depth` and
`max_input_bytes` take any value, `u32::MAX` included. The other four are taken modulo one
more than their default, so none exceeds it. A caller who allows four billion tokens is
given them, and a program that expands to them may fill any memory, which is the caller's
choice, not a defect. `max_steps` is held too because grap counts statements, loop
iterations and rows against it, and a loop a caller allows four billion steps would only
time the fuzzer out.

With limits no wider than the defaults, `render_svg_with` must give the default's `Ok`
(SVG and warnings), or the default's outcome exactly when it crosses no limit, or an `Err`
whose first error has a `limit.*` code or the default's first error's code. The first
*error*, not the first diagnostic: grap returns the warnings given before an error with
it. A `max_depth` over the default is no wider in effect, because grap holds it to
`Limits::DEPTH_CEILING`, which equals the default's `max_depth`. The target asserts that
the two are equal, so if either changes it fails at once and says why. (grap-svg's
`Limits` is figure-base's.)

`grap_colour` cannot check that no byte of the cell reaches the SVG, since a valid
cell does reach it, as a paint: `red` becomes an RGB triple, not the word. It checks
that only a cell of a colour's shape renders `Ok` (`colour_shape`, an oracle wider than
the grammar and apart from it: `#` and 3 or 6 hex digits, 3 to 20 ASCII letters, or for
the unquoted `fill` a number, after the blanks that grap trims from a field outside a
string), so a cell with `;`, `(`, `<`, `"`, `:`, an inner space, `url(…)` or any other
character never renders; that an `Ok` draws an RGB paint and its SVG is balanced XML;
that `render` and `render_svg_with` agree; that every diagnostic is at the program or a
field of the rows; and that no message holds a cell with `<` or `url(`. A unit test,
`colour_programs_render_a_valid_cell_and_refuse_the_rest`, shows each program renders
`red`, `#abc`, `#A1b2C3` and `LightGoldenrodYellow` (and `0.25` for the unquoted fill)
and refuses hostile cells.

`grap_hook`'s `FakeMath` answers each string with one of one to six outcomes, chosen by
a hash of the string and its size, since `check_render` renders twice and a hook must be
deterministic: a `MathBox` of any items (by the generator `scene::Gen`, inside, on half
the boxes, a chain of 0 to 300 groups, the whole nested at most 300 deep, so often past
`Limits::DEPTH_CEILING`), any `f64`s and any warnings, or an `Err` of zero to four
diagnostics of any origin, span, code, severity and message, control characters
included: grap pictures those in a hook's message, as `figure_base::terminal::field`
does, and `check_render` checks that none is left. A unit test checks the program
typesets ten `math` strings with a good hook.

## Seed

```sh
python3 -I fuzz/seed.py
```

It writes the seeds into `fuzz/corpus/<target>/`, in each target's format, one per case
of `corpus/grap/cases.tsv`: for `grap_pipeline`, its source, then, if it reads data, a
NUL and the data (its `-d` file, CSV converted to the whitespace format, or else the one
file a `copy "FILE"` names, with the `copy` made unnamed); for `grap_limits` the same
after the default limits; for `grap_highlight` and `grap_hook` the source.
`grap_colour`'s are the fields of the corpus's data files and a few colours and hostile
cells, each with a form byte, and every CSS name of `grap-svg/src/colour.rs`'s table in
all four forms, each form in its own case (lower, Title, UPPER, aLtErNaTe), with a
`#rrggbb` and a `#rgb` per name. The grap corpus is our own work, but the seeds, like
everything a run writes (`fuzz/corpus/`, `fuzz/artifacts/`, `fuzz/coverage/`), stay
untracked.

`fuzz/grap.dict` is written from grap-svg's sources: the keywords (`lex.rs`), the
functions (`highlight.rs`), the library's names (`library.grap`), the colour role words
and grap's punctuation; a unit test fails if a keyword is missing from it. It is
tracked. `--no-dict` writes the seeds alone.

## Run

```sh
cargo +nightly fuzz build
cargo +nightly fuzz run <target> fuzz/corpus/<target> -- \
    -rss_limit_mb=2048 -timeout=60 -dict=fuzz/grap.dict -max_total_time=120
```

The machine the targets were written on has no swap, so each run goes in a scope with a
hard memory limit:

```sh
for t in grap_pipeline grap_limits grap_highlight grap_colour grap_hook; do
  systemd-run --user --scope -q -p MemoryMax=3G -p MemorySwapMax=0 timeout -k 10 180 \
    env ASAN_OPTIONS=quarantine_size_mb=32 cargo +nightly fuzz run "$t" -- \
      -max_total_time=120 -rss_limit_mb=2048 -timeout=60 -dict=fuzz/grap.dict
done
```

With `GRAP_FUZZ_STATS=1`, `grap_pipeline`, `grap_colour` and `grap_hook` print, at every
power of two from 1,024 inputs, the share of their inputs that render `Ok` (`tally`).
Below its bar, a target's harness or seeds need work:

- `grap_pipeline`: 15%. A grap program has more ways to fail than an eqn expression
  (it runs, and lays out a frame), and the first runs gave 19%.
- `grap_hook`: 10%. Its program has ten `math` strings, and the render is `Ok` only if
  the hook answers every one with a box grap accepts: one `Err`, one non-finite or
  negative number, or one box nested past the ceiling, fails the whole. The runs gave
  14% to 20%.
- `grap_colour`: 2%, over a two-minute run. Most cells are not colours by design, and
  the share falls as the run goes on: it is high while the seeds run (every CSS name in
  all four forms), and mutation rarely makes a colour. What matters is that the `Ok`
  path runs thousands of times; the share only shows that it does.

The first 120-second runs (B5, 9 November 2026), one at a time from the seeds and with
the dictionary, found nothing:

| Target | exec/s | cov / ft at the start | cov / ft at the end | Corpus at the end | Peak RSS | `Ok` share |
| --- | --- | --- | --- | --- | --- | --- |
| `grap_pipeline` | 373 | 5814 / 15599 | 7124 / 21004 | 1350 (398 KB) | 204 MB | 18.7% at 32,768 inputs |
| `grap_limits` | 336 | 5835 / 15399 | 7018 / 25870 | 1445 (470 KB) | 178 MB | |
| `grap_highlight` | 2306 | 445 / 1408 | 694 / 3570 | 828 (239 KB) | 118 MB | |
| `grap_colour` | 1161 | 3022 / 4532 | 3033 / 4582 | 398 (43 KB) | 153 MB | 3.1% at 131,072 inputs (47.9% at 2,048) |
| `grap_hook` | 129 | 3865 / 9815 | 3888 / 10208 | 784 (166 KB) | 169 MB | 18.8% at 8,192 inputs |

The `grap_colour` and `grap_hook` rows are from runs after the Task 4 review, which
made grap clean a hook's message and the fake hook send raw ones, and seeded every CSS
name. Both started from the corpora of earlier runs. `grap_hook`'s earlier runs gave
272 and 136 exec/s and 14% to 16% `Ok`, and `grap_colour`'s first gave 1306 exec/s
and 1.9% `Ok`; none found anything.

### The one-hour gate

Each target runs for an hour, at most four at once, and on a machine without swap each
goes in a scope with a hard memory limit:

```sh
for t in grap_pipeline grap_limits grap_highlight grap_colour grap_hook; do
  systemd-run --user --scope -q -p MemoryMax=3G -p MemorySwapMax=0 timeout -k 10 3700 \
    env ASAN_OPTIONS=quarantine_size_mb=32 cargo +nightly fuzz run "$t" "fuzz/corpus/$t" -- \
      -rss_limit_mb=2048 -timeout=60 -dict=fuzz/grap.dict -max_total_time=3600
done
```

The loop runs the targets one after another. To run four at once, run each
`systemd-run … cargo +nightly fuzz run …` line as its own job. A target passes when it
exits 0 with `Done` and writes no artifact other than a `slow-unit-…`, which libFuzzer
writes for any input over 10 seconds, under the timeout.

These settings were chosen for eqn-svg's `eqn_pipeline`, and grap's targets take them
unchanged. Under the default limits, a few hundred bytes of an eqn expression can expand
to 12 MB of output, and the instrumented build, which renders it twice and checks every
output, takes up to 30 seconds over it: hence `-timeout=60`. That target's RSS also creeps
past 1 GB within the hour, and ASan holding freed memory is most of it: hence the small
quarantine (`quarantine_size_mb=32`) and `-rss_limit_mb=2048`. The grap targets came near
neither limit in the B5 gate, where their peaks were a sixth of the 2048 MB; its
measurements are in `docs/notes/grap-hardening.md`. The 2048 MB limit raises libFuzzer's
limit on one input's allocation to 2048 MB too, since `-malloc_limit_mb` defaults to
`-rss_limit_mb`; add `-malloc_limit_mb=1024` to keep that at 1 GB.

## Minimise a finding and make it a regression test

A finding is written to `fuzz/artifacts/<target>/crash-…` (or `timeout-…`, `oom-…`).

1. Reproduce it: `cargo +nightly fuzz run <target> fuzz/artifacts/<target>/crash-…`.
2. Minimise it: `cargo +nightly fuzz tmin <target> fuzz/artifacts/<target>/crash-…`,
   which writes `minimized-from-…` beside it. It writes nothing when the input is
   already minimal: it reports that it failed to minimise beyond the input and exits
   0, and the artifact itself is then the input to use.
3. Decode it into the entry point's arguments by the table above, for example with
   `xxd`: for `grap_pipeline`, the input splits at the first NUL into the source and the
   rows of the default data.
4. Fix the library, and add a test to the library's tests that calls the entry point
   with those arguments and asserts what the checker asserted: for a pipeline finding,
   `check_render(source, rows, &opts) == Ok(())` in `grap-svg/tests/properties.rs`, or
   the exact output in the test file of the module at fault. Write the input as a Rust
   string literal, escapes and all, not as a file: the test is the regression's record.
5. If the fix changes output, regenerate the snapshots in the same commit:
   `GRAP_SNAPSHOT_UPDATE=1 cargo test -p grap-svg --features math --test corpus`.

A finding that is a checker's false positive is a bug in `invariants.rs`: fix the
checker there, with a property or unit test that shows the case, and never weaken a
rule without that evidence.

## Is the harness live? The planted defect

No planted defect is recorded for a grap target. The check was made with `eqn_pipeline`,
eqn-svg's pipeline target, whose custom mutator works as `mutate_with` does here, with
eqn's own mending. On a scratch copy of the repository (never committed), this was put at
the top of eqn-svg's `parse`:

```rust
if source.contains("zzplant") {
    panic!()
}
```

and `eqn_pipeline` was run for 60 seconds from the one seed `\x00a + zzpl b`, with
eqn-svg's dictionary. It found the panic after about 1,040 inputs, in under a second: the
artifact was `muzzplant.b` (style byte `m`, source `uzzplant.b`). The same check can be
made here with the panic at the top of grap-svg's `expand`, which takes the source, and
a `grap_pipeline` seed that holds `zzpl`.

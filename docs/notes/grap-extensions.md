# grap-svg extensions (stage B4)

Stage B4 closed on 9 November 2026. It added colour, `fill` and `thickness`, `bar`, the standard macro library, the `LabelMath` hook and `grapsvg --features math`, and it moved the `Grid` colour. Decisions are in the design's §8 (entries marked B4); this note says what each feature is, how it is tested, and what was seen. The language rules are in `grap-language.md`, the corpus in `grap-corpus.md`.

## Colour

A description (`frame` and its sides, `draw`, `next`, `line`, `arrow`, `circle`, `grid`) may hold `color C` (or `colour C`), `thickness t` and, on `circle` and `bar`, `fill F`. `color C` after a string colours that text.

- C is an unquoted role word (`fg`, `muted`, `grid`, `series1`…`series8`), which is written as a class so that a page's `--figure-*` theme restyles it, or a quoted literal: one of the 148 CSS named colours in any case, `#rgb` or `#rrggbb`. Anything else, `"fg"` quoted and `red` unquoted included, is `grap.bad-colour`.
- F is a role word, a quoted literal, or a shade from 0 (white) to 1 (black), as pic shades; outside that range is `grap.bad-colour`.
- `thickness t` is in points (`t * 96/72` units); not above 0 is `grap.bad-size`.
- A colour from a data field (`color "$3"`) is checked by the same grammar, is never a role and is located at the field.
- Tests: `grap-svg/tests/colour.rs` (22 tests: roles, literals, shades, data fields, order of parts, errors and their locations), `injection.rs`, and the corpus cases `colour-roles`, `colour-literals`, `colour-text`, `colour-fill-circle`, `colour-fill-shade`, `colour-thickness`, `colour-from-data`, `lines-draw-colour` and `injection-colour-semicolon` (a cell `red;stroke:url(#x)` is refused).
- Fuzzing the colour strings is B5's.

## Bar

`bar up|right [coord] OFFSET ht H [wid W] [base B] [desc]` (width 1 and base 0 by default) and `bar [coord] X1, Y1, [coord] X2, Y2 [desc]`. A bar is a closed four-point path, stroked, unfilled unless `fill` is given, and its two corners (the base included) count towards the automatic ranges. `wid` must be above 0; `ht` may be 0 or negative. A bar is clipped to the frame and one wholly outside is dropped. All bars are drawn first, in program order among themselves, beneath every line, marker, circle, segment and text, so a box can be a band behind its line (design §8; Faber draws in program order, so there a later bar covers earlier marks).

Checked against Faber (the oracle, `bar-*` cases, viewed side by side): vertical and horizontal bars, stacking by `base`, shaded fills, the two-corner form, the automatic range (Faber also reaches below the base by a margin) and the clipping all agree in geometry; tick steps differ as they do for lines. Of Faber's own `example.ms`, the bar blocks 33, 34 and 35 now render; 36 stops on a string field substituted as source and 37 on `rad` (`grap-corpus.md`, "Compatibility"). `grap.unsupported` is retired (`codes::RETIRED`). `bar_charges_items` pins that bars count towards `limit.items` (located at 0..0).

## The standard macro library

Before the program, ten macros are defined from `grap-svg/src/library.grap`, with the names of Faber's grap and our own text, each a plotted string at an absolute size:

| name | glyph | size | name | glyph | size |
| --- | --- | --- | --- | --- | --- |
| `bullet` | • | 9 | `times` | × | 8 |
| `delta` | Δ | 8 | `htick` | — | 8 |
| `vtick` | \| | 8 | `plus` | + | 8 |
| `square` | □ | 8 | `star` | ∗ | 8 |
| `box` | ■ | 8 | `dot` | · | 8 |

So `draw solid delta` marks a line and `delta at 1, 2` plots one. A user `define` replaces a name and `undefine` removes it (a later use is `grap.syntax`; `tests/library.rs`). The library costs 26 tokens, pinned by a test, and no steps; its tokens take the call's span, so no diagnostic is ever located in library text. These names are now macros, as in Faber, so a program that used `dot` as a variable sees the string instead (`bccb-out-plots-fig-cloud`). Cases: `macro-library-markers` and `macro-library-override`, against Faber.

## The `LabelMath` hook

`Options::label_math: Option<&dyn LabelMath>` typesets a `math "…"` string's content at its size in points and returns a `MathBox` (a sub-scene with width, ascent and descent in scene units).

- The box goes in a `Group { class: "math" }` in the group the text would be in (`labels`, `tick-labels` or `series`), moved so the box's baseline origin is the text's start for its anchor. Its metrics replace the text's in stacking, `above`/`below` and side-label spacing, with no 30% slack. A string's `color` recolours the box's `Foreground` items only. Each string is typeset once per size.
- A box that is not finite or is negative, a scene with a bad coordinate, radius, size, stroke width or dash, or an `Err` with no error in it is `grap.bad-math-box`; scene groups nested deeper than `max_depth` are `limit.depth`. Both are found by an iterative walk before anything recurses into the scene. Every item of the hook's scene, groups included, is charged to `max_items` each time the box is placed.
- Rebasing: a hook diagnostic's span in the string's content is mapped back to the grap source through the literal's escape map (`\"` and `\\` take two source bytes), so it is reported in the grap source; one with no span, or from a string that is not what its literal decodes to, is located at the whole string.
- Tests: `grap-svg/tests/label_math.rs` (13 tests, with a fake hook; 3 unit tests in `src/label_math.rs`) and the cases `math-typeset-labels`, `math-typeset-defs`, `math-typeset-error`. Fuzzing the rebasing is B5's.

## The `math` feature

`grapsvg --features math` links eqn-svg into the binary alone (the library keeps no dependency on it). A `math "…"` string is typeset in `Style::Inline` at the string's size times 96/72 units per em under grap-svg's `Limits`. `--defs FILE` (repeatable) compiles eqn definitions as `eqnsvg --defs` does, each file its own origin. Without the feature `--defs` is a usage error naming `--features math` and `--help` does not list it (byte-identical to before); with it `--help` lists `--defs` among the options. A hidden `--no-math` keeps the source-text fallback in both builds: the corpus runs every case not tagged `math-typeset` with it. The `math-typeset` cases need the feature, and `bccb-out-mechanics-fig-orbit` is extracted from `corpus/grap/bccb/mechanics.bccb`. `--defs` follows symbolic links and opens FIFOs (B5).

## The `Grid` change

grap-svg draws grid lines in the `Grid` role again, and figure-base's default `Grid` is #8c8c8c (3.4:1 against white; the old #d9d9d9 was 1.4:1 and a dotted grid vanished). Every themeable SVG's style block carries every role, so all 1088 `svg` rows of eqn-svg's snapshot manifest changed, each only in the `--figure-grid` fallback (checked byte for byte against the old output); `cargo test -p eqn-svg --test snapshots` passes against the updated manifest. Every grap corpus SVG changed in that fallback too, and the six grid cases also in the lines' class.

## What was viewed

All 28 cases B4 added were viewed on the review page (pages of six, `--window-size 1400,4000`, a fresh Firefox profile under `systemd-run` limits; typeset cases rendered with `--features math`; Faber's PNGs beside the `faber` ones, made by `oracle.py`). Nothing was a fault.

- `b4-circle-outside`, `b4-percent`, `b4-through`: as Faber's (a circle outside the frame gone, a modulo zigzag, the same curve). `bar-auto-range`, `bar-box-highlight` (grey band beneath the line), `bar-clipped`: as Faber's, with the cut bars on the frame edge.
- `bar-grouped` (blue and orange pairs), `bar-horizontal`, `bar-minimal`, `bar-shaded` (white to black), `bar-stacked`, `bar-vertical`: as Faber's, other than tick steps and Faber's serif face.
- `bccb-out-mechanics-fig-orbit`: a closed curve with a typeset H = const, p with subscript theta on the left, theta below. `colour-fill-circle`: role and literal fills and greys, the `invis` circle filled. `colour-fill-shade`, `colour-literals`, `colour-from-data`: as Faber's; in `colour-from-data` some labels sit on the line, as they do in Faber's.
- `colour-roles`: eight series in eight roles with their markers, small and dense but legible. `colour-text`: coloured side labels, tick labels and strings; Faber turns its left label, ours is horizontal (a `Scene` has no rotation). `colour-thickness`, `lines-draw-colour`: as Faber's.
- `injection-colour-semicolon`: the refusal text only. `layout-text-below-ticks`: the below text now sits beneath the tick labels, where Faber's overlaps them. `macro-library-markers` and `macro-library-override`: ten markers, each as the mark of its line and as a plotted string, glyphs differing from Faber's troff ones in shape as design §8 says; the override shows `D` and the library's `box`.
- `math-typeset-defs`: m v squared over 2 and omega-0 t typeset on the axes. `math-typeset-error`: the refusal text, located at 7:20 in the grap source. `math-typeset-labels`: p-theta, t with its unit, and an omega-0 mark on the curve.

## What is not covered

B5's hardening: fuzz targets for colour strings and for the hook's rebasing; the snapshot job covering `--features math`; the quadratic name and dedupe lookups; `--defs` (grapsvg and eqnsvg) and symbolic links or FIFOs; `rad` for `radius`. The fonts of the typeset labels follow eqn-svg's, and the by-eye check was in one face. Platforms other than x86-64 Linux were not run.

## Evidence

The done-means of the gate, run at the gate commit (default targets unless stated):

- `cargo test --workspace`: 44 test binaries ok, 709 passed, 0 failed (2 m 23 s, 94 s of it eqn-svg's limits tests).
- `cargo test -p grap-svg --features math`: 286 passed, 0 failed, exit 0.
- `cargo test --release -p grap-svg --test corpus --features math`: `test result: ok. 9 passed; 0 failed`.
- `cargo test -p grap-svg --test corpus`: `test result: ok. 9 passed; 0 failed`.
- `cargo clippy --workspace --all-targets -- -D warnings`: exit 0, no warnings. The same with `-p grap-svg --features math`: exit 0.
- `cargo fmt --check`: exit 0.
- `RUSTDOCFLAGS=-Dwarnings cargo doc --workspace --no-deps`: exit 0.
- `python3 -I -m unittest discover -s tools/grap -p 'test_*.py'`: `Ran 62 tests ... OK`.
- `python3 -I tools/grap/gen_data.py --check` and `python3 -I tools/grap/bccb_extract.py --check`: both exit 0.
- `bccb check` (Lamina's release build) on `corpus/grap/bccb/latency.bccb`, `mechanics.bccb` and `plots.bccb`: all three exited 0, with 1, 1 and 3 warnings (latency, mechanics, plots; each `:alt`, not a core key in that stale build; as at A5), no errors.
- `cargo test -p eqn-svg --test snapshots`: `test result: ok. 4 passed; 0 failed`.
- The review page for the 28 new cases, five pages: viewed, no fault (above).
- Faber's examples, default build: 36 of 54 render (B3: 20).

After the final-review fixes (`grap-svg: B4 final review fixes`), the counts that changed:

- `cargo test --workspace`: 44 test binaries ok, 714 passed, 0 failed.
- `cargo test -p grap-svg --features math`: 292 passed, 0 failed, exit 0.

The rest of the gate gave the same results as above: the corpus in both builds (9 passed, no snapshot changed), clippy in both builds, `cargo fmt --check`, `cargo doc` and the tools' 62 tests.

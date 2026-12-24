# grap-svg: the language stage (B2)

Stage B2 built grap-svg's lexer and macro expander, parser, interpreter, layout and the `grapsvg` tool. It closed on 9 November 2026. This note records the geometry, the range and tick rules with their tests, what was seen when the samples were viewed, and what B2 does not cover.

## Geometry

Every length in a source is in inches, at 96 scene units an inch and 96/72 units a point (spec §3.4).

| Constant | Value | Source |
| --- | --- | --- |
| Frame | `ht 2 wid 3` by default | Faber's grap(1) ("2 inches high by 3 inches wide"); his output measures 288 × 192 px at 96 dpi (B3) |
| Tick length | 0.125 in, out from the frame | not in Faber's grap(1); his output measures 12 px at 96 dpi, 0.125 in (B3) |
| Circle radius | 0.025 in, stroked | Faber's grap(1) ("By default, the circle is small, 0.025 inches") |
| Bullet | a filled circle of 0.025 in | our choice, the size of a circle; Faber's is troff's `\(bu` at 9 pt, about 4 px across, so ours is about a fifth larger, on purpose (design §8) |
| Arrowhead | 0.1 in long, 0.05 in wide | pic's `arrowht` and `arrowwid`, 0.1 and 0.05 in groff's pic.ms |
| Dash and dot spacing | 0.05 in | pic's `dashwid` (0.05, groff's pic.ms); our pattern runs along the whole path and our dot spacing is the gap, where pic fits dashes to each segment and spaces dots centre to centre (design §8) |
| Tick label gap | 0.05 in beyond the tick's end | our choice; Faber's measures 3 to 7 px (0.03 to 0.07 in) to the ink, depending on the glyph's side bearing |
| Side label gap | 0.1 in beyond the widest tick label, counted 30% wider (B3) | our choice, on purpose: Faber sets a side label a fixed distance out, about 0.35 in from the frame, whatever the tick labels' width, so his overlap them (`layout-label-two-line`, `layout-label-stacked`) |
| Text `above`/`below` gap | 0.02 in | our choice; Faber's measures 3 px (0.03 in) from the descender to the point |
| Scene margin | 2 units round the box of all items | our choice |
| Text slack | a `Text`-role string counts 30% wider in that box, on its far side | our choice (fix round 1, below; 30% since B3, for DejaVu Serif) |
| Stroke | 1 unit, `Foreground`; grid lines in `Grid`, #8c8c8c by default (B4; B3's stopgap was `Muted`, while `Grid` was #d9d9d9 and too faint) | our choice; Faber draws grids black, which `Grid` lightens on purpose (design §8) |
| Base text size | 10 pt (`FONT_SIZE`) | our choice |
| Furthest coordinate | 10^15 units from the frame | our choice (`grap.range-overflow` beyond it) |

**Colour (B4).** `color C` (or `colour C`) in a line description or after any string; C is an unquoted role word (`fg`, `muted`, `grid`, `series1`…`series8`, written as a class so a page's `--figure-*` theme restyles it) or a quoted CSS named colour, `#rgb` or `#rrggbb` (a fixed colour). `fill F`/`fillcolor F` on a circle or a `bar` takes a role, a quoted colour or a shade from 0 (white) to 1 (black). `thickness t` is in points. Anything else is `grap.bad-colour`, and a colour from a data field is checked by the same grammar and never becomes a role. Text markers keep their own colour, not their line's; write `delta color series2` to colour one. Design §8 has the details.

**Text clear of tick labels.** A text mark placed `below` that would overlap a tick label moves down until a tick-label gap (0.05 in) separates the two boxes; `above` text moves up in the same way. Faber lets them overlap (`layout-text-below-ticks`, `layout-text-at-edge`); screen legibility outranks matching it.

**Faber against CSTR 114.** The plan names Faber's grap(1) as the reference where the spec is silent. B3 checked every row above against Faber's grap(1) (1.47, `man -P cat grap`), his `/usr/share/grap/grap.defines` (which defines only plot-string macros: `bullet`, `square`, `delta` and the like, no geometry); grap-svg preloads those marker names (B4: `bullet`, `square`, `delta`, `box` and the rest, in its own text, `grap-svg/src/library.grap`; design §8), groff's pic.ms for pic's defaults, and his measured output (the oracle PNGs at 96 dpi; `docs/notes/grap-corpus.md`). The manual gives the frame and the circle radius; the tick length, which the manual does not state, was measured. CSTR 114 is not available, so it was not checked. Two of our choices depart from Faber: left and right labels are horizontal, because a `Scene` has no rotation, and several labels on one side stack outward (design §8).

**`rad` (B5).** `rad` is a synonym of `radius` in a `circle`, as in Faber's grap (his examples 37 and 51). It is a keyword, so it cannot be a variable name any more: `-D rad=…` is refused (`grapsvg/args.rs`), and a data field headed `rad` is no longer taken as a line name (`expand.rs`) (design §8).

## Ranges

An axis takes its range from `coord`, used exactly, or else from its data (`layout::range::auto_range`):

- all-equal data, a single point included: v ± max(|v|/10, 1), with no margin (spec §6). On a log axis it is v/10 to 10v.
- otherwise a 7% margin each side, as in Faber's grap: `(min - 0.07 r, max + 0.07 r)`, or on a log axis `(min / f, max * f)` with `f = (max/min)^0.07`.
- no data: (0, 1), or (1, 10) on a log axis.
- an end that is not finite, or a log lower end that underflows to 0, is `grap.range-overflow`. A value not above 0 on a log axis is `grap.log-nonpositive`, at the first one in program order, located in the source or at `Location::Data`.

## Data

A line of one number is a y, at x equal to the count of number lines before it (from 0), as in Faber's grap (B3).

## Ticks

- Linear (`layout::ticks::linear_ticks`): the step is the smallest `{1, 2, 5} × 10ⁿ` with at most 6 intervals, found by exact search over the powers of ten parsed from `"1e{n}"`, never `floor(log10(range))` (spec §6). The ticks are the multiples of the step in the range, at most 64. Along x, if the `%g` labels, centred and counted 30% wider than measured, would come within 0.05 in of each other, the search allows at most 5, then 4, 3, 2 and 1 intervals until they do not (B3). Automatic grid lines are drawn at these same thinned ticks, so a bottom grid with no labels is thinned by labels it does not draw; the grid stays on the tick positions.
- Log (`log_ticks`): with 3 or more decades in the range, the decades, thinned to every d-th (d from 1, 2, 5, 10, 20, 50, 100) to leave at most 7; otherwise 1, 2, 5 × 10ⁿ if that gives 2 or more; otherwise the linear ticks.
- Labels are `%g`. A tick label string is a printf format only if it contains `%`; a `sprintf` label is not formatted again.

## The tests

- `grap-svg/tests/degenerate.rs` has one test for each case in spec §6. Each reads the range back from the scene (the ticks and their labels fix the map from values to positions) and checks the tick labels:
  - all-equal `5`, `5`, `5` gives 4 to 6, ticks 4, 4.5, 5, 5.5, 6;
  - a single point `1 2` gives x 0 to 2 and y 1 to 3, and `50` gives 45 to 55;
  - all-zero data gives -1 to 1 on both axes;
  - 1e-3 to 1e6, linear, gives the 7% margin and ticks 0 to 1e+06 by 5e5 (by 2e5 until B3, whose labels ran together in DejaVu Serif);
  - `coord log y` over 1e-3 to 1e6 gives the 0.07th-power margin and ticks 0.01, 1, 100, 10000, 1e+06;
  - zero and negative values on a log axis give `grap.log-nonpositive`, at the number in the source, and at the field for a `copy`, with or without `thru`;
  - an empty data source gives a frame with no `series` group, axes of 0 to 1, and the warning `grap.empty-data` at the `copy`.
- `grap-svg/tests/injection.rs` puts each cell of spec §10.3's list (braces, keywords, `print 1`, `1; 2`, `1 } frame invis {`, quotes, `$1`, `$$`, line breaks, an escape sequence, `#`, `1e999`, `−3`, `.5`) in each of four positions: `$1` as a number, as a line name, in a string and in `math "$1"`. The result is the model of the same program with that one value in place, or an error located at the field. Each cell that a raw source line can hold gives the same result from `copy until` lines and from a `data` block, located at its span.
- `grap-svg/tests/properties.rs`: `render_keeps_the_invariants`, `the_hook_is_exercised_and_the_invariants_hold` (straight-line programs with `math` strings, through a `LabelMath` hook) and the nesting properties run random programs from a grammar of the statements (frames, coords with random `log`, ticks, grids, labels, lines, plots, circles, assignments, `print`, `srand`, `for`, `if`, `copy` and a macro), with numbers that include ±0, the huge, the tiny and the negative, over random data rows. Each checks that every span lies on char boundaries in the source, that no message has a control character, that every scene coordinate is finite, and that two runs are equal. Each through `check_render` (`tests/common/invariants.rs`). 91 of the 257 programs of `render_keeps_the_invariants` render `Ok` (35%; the test asserts at least 15%), and the rest stop at a range of different errors.
- `grap-svg/tests/diagnostics.rs` checks that every code in `codes::ALL` has a case, in `CASES` (through `check`) or `OPTION_CASES` (through `render_svg_with` with options other than the defaults).

## Viewed by eye

Five hand-written graphs were rendered with `grapsvg --resolved` and viewed in headless Firefox (`firefox --headless --screenshot`), on 9 November 2026. B3 does the corpus review.

1. **A line plot**: two series, solid and dashed, the second read with `copy until`. Both lines are right, the ticks are 0 to 10 by 2 and 0 to 5 by 1, and the labels are in place. The left label "Speed (m/s)" loses part of its first letter at the scene's left edge.
2. **A scatter with `rand`**, `srand(7)` and 60 points round y = x. The bullets are filled and the ticks are 0 to 10 by 2 and 0, 5, 10 (the range is about -1.9 to 12.5, so a step of 2 would give more than 6 intervals). The top label is centred.
3. **A log-log plot** of x² and 10x for x = 1 to 512 by `*2`: two straight lines, slopes 2 and 1, ticks at the decades 1, 10, 100 and 1 to 100000. Correct.
4. **Ticks and grids**: explicit left ticks by 25, bottom ticks labelled "zero", "five", "ten", short unlabelled top ticks, a dotted left grid and a dashed bottom grid line in the grid colour. All as written.
5. **Two coordinate systems**: temperature on the left (0 to 30) and rainfall on the right (0 to 200), each series in its own system, both mapped correctly. The left label "Temperature" loses its first letter and the right label "Rainfall" its last at the scene's edges.

The clipped labels have one cause. The `Text` role has no `font-family` in the SVG (by figure-base's design it takes the page's font), and grap-svg measures it with the `Text` role's approximate widths. Firefox's default serif here is Noto Serif, which is wider: "Speed (m/s)" is measured at 4.99 em and drawn wider. Tick labels are not affected, since they are short and have room inside the margin. **Fixed the same day (Task 9, fix round 1):** the scene's box now gives each `Text`-role string 20% more width than measured, on its far side from its anchor (half each side when centred), without moving the text, so a fallback serif up to about 20% wider cannot clip (design §8). The role keeps the page's font. Re-rendered, graphs 1 and 5 show "Speed (m/s)", "Temperature" and "Rainfall" whole, with a little blank space beyond them.

## Not covered

- **No oracle.** Neither the original grap nor Faber's was run, so the layout was judged by eye on five samples. The corpus and its snapshots are B3.
- **No fuzzing.** Only the property tests ran. The fuzz targets are B5.
- **Text widths are approximate in the `Text` role**, as above; the slack covers a face up to about 30% wider (20% until the B3 font check), not more.
- `cargo build --target thumbv7em-none-eabi` was not run: the target is not installed here. The crate is `no_std` with `alloc` by its attributes, and the library has no `std` use.

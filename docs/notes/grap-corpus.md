# grap-svg: the corpus review against Faber (B3)

B3 Task 7 put every case in `corpus/grap` beside Faber's grap 1.47 (through `tools/grap/oracle.py`, groff and gs, at 96 dpi) and against `docs/notes/grap-language.md`'s rules. It fixed the grap-svg faults it found, checked the geometry table, ran the font-clipping check in three faces and counted how much of Faber's own `example.ms` grap-svg renders.

The corpus had 130 cases at the end of B3: 68 with `oracle` `faber` and 62 with a `none:` oracle (B4 added 28 and renamed `math-bar-refused` to `bar-minimal`, for 157; see "B4's cases" below). Six were added in this task: `lines-clipped-points`, `lines-one-number`, `axes-ticks-sides`, `axes-ticks-negative-zero` and `macro-nested-args` (all `faber`), and `axes-ticks-in-all-sides` (`none:faber-syntax`).

## Cases by topic

By directory under `corpus/grap` (an id begins with its directory's name, `bccb-out` included): `axes` 18, `injection` 44, `degenerate` 17, `layout` 12, `lines` 9, `macro` 7, `scatter` 5, `log` 5, `basic` 2, `coord` 3, `math` 4, `bccb-out` 4. That is 130 cases: 68 compared with Faber and 62 judged against `grap-language.md` alone. The plan's count of 136 was an estimate; 130 is what the manifest holds.

## What counts as a match

A case matches when the frame, the ranges, the tick positions and labels, the marks and lines, and the labels' sides are the same. The font face and pic's arrowhead shape are ignored. So are four differences that are deliberate and recur across the corpus; a row names them only by these short names:

- **tick step** (design §8, "automatic tick step"): our step is the smallest `{1, 2, 5} × 10ⁿ` with at most 6 intervals, so where Faber steps by 2.5 we step by 2, and by 20 where he steps by 25. The tick positions differ; the range does not.
- **side labels** (design §8, "left and right labels are set horizontally"): Faber rotates left and right labels; a `Scene` has no rotation.
- **dash geometry** (design §8, "dashes, dots and bullets are its own geometry"): one dash pattern along the whole path, and a bullet a fifth larger than troff's `\(bu`.
- **grid colour** (design §8, "grid lines in the `Muted` colour role"): Faber's grid lines are black; ours are lighter on purpose.

The by-eye review used the review page (`tools/grap/page.py`), screenshotted in batches of 6 to 8 cases at the end of the task, after every fix.

## The `faber` cases

| id | what differs | verdict | evidence |
| --- | --- | --- | --- |
| `basic-line` | side labels only | match | same frame, ranges, ticks 1–6 and 0–30 by 10, one solid line |
| `basic-bad-data` | both refuse the file | match | ours `grap.data-not-number` at `bad.d` row 1 field 2; Faber reports a syntax error at `bad.d` line 1 and draws nothing |
| `lines-one-series` | y ticks by 50, Faber's by 25 | deliberate §8 (tick step) | same range 0–122.5 and line |
| `lines-three-styles` | none beyond side labels | match | ticks 0–8 by 2 and 0–15 by 5 in both; solid, dashed and dotted in order |
| `lines-spacings` | ticks by 2 against 2.5; Faber's `dashed 0.1` dashes look longer on the short segments | deliberate §8 (tick step; dash geometry) | a straight `dashed 0.1` measures 10 px on, 10 px off in both; pic fits dashes per segment |
| `lines-invis-markers` | none | match | nine `+` markers, no line, the same ticks |
| `lines-new-line` | none | match | two runs, solid and dashed, not joined |
| `lines-next-desc` | y ticks by 0.2 against 0.25 | deliberate §8 (tick step) | segments solid, dashed, dotted, solid in both |
| `lines-sine-loop` | x ticks by 5 against 2.5 | deliberate §8 (tick step) | same two periods, range 0–4π and −1.2–1.2 |
| `lines-clipped-points` | we drew lines outside the frame | fixed 018c7d8 | both now clip the line, the dashed arc, the `line` and the `arrow` at the frame; y ticks by 2 against 2.5 (tick step) |
| `lines-one-number` | we refused a line of one number | fixed d8c219a | both plot y at x = 0, 1, … in the order of the number lines (12.5 … 10.4 at 0–5) |
| `scatter-markers` | bullet size | deliberate §8 (dash geometry) | rows of x, +, o and bullets at y 1–4, the `bullet` string at (0.2, 4) |
| `scatter-bullets` | bullet size | deliberate §8 (dash geometry) | six bullets at the same places |
| `scatter-rand-42` | a different cloud; x ticks by 2 against 2.5 | deliberate §8 (`srand` seeds `SplitMix64`; tick step) | 50 bullets near y = x in both; the case says to compare the frame and markers only |
| `scatter-rand-7` | as `scatter-rand-42` | deliberate §8 (`srand`; tick step) | a cloud distinct from seed 42 in both |
| `scatter-points200` | none beyond side labels | match | 200 bullets, ticks 0–20 by 5 and 5–15 by 5 |
| `log-log-x` | none | match | decades 1–10000 on x, 0–6 by 2 on y |
| `log-log-y` | none beyond side labels | match | decades 1–1000 on y |
| `log-loglog` | we label every second decade; Faber labels all ten, and they overlap at both ends | deliberate §8 (log ticks) | ours 0.01, 1, 100, 10000, 1e+06 on each axis; lines identical |
| `log-narrow-decade` | we tick 2 and 5; Faber has no y ticks | deliberate §8 (log ticks) | range 1.5–6.5 inside one decade; spec §6 asks for log ticks, Faber gives none |
| `log-explicit-range` | y ticks by 2 against 2.5 | deliberate §8 (tick step) | x exactly 1–1000 in decades in both |
| `coord-two-systems` | left ticks by 5 against 10, bottom by 2 against 2.5; side labels | deliberate §8 (tick step; side labels) | temp on the left, rain on the right 0–200 by 50 in both |
| `coord-own-range` | left ticks by 20 against 25, bottom by 2 against 2.5 | deliberate §8 (tick step) | system b exactly −1–1 by 0.5 on the right in both |
| `coord-at-name` | ticks by 2 against 2.5 (left, bottom), 20 against 25 (right) | deliberate §8 (tick step) | strings u, v, u1, v1 and the circles at the same places |
| `axes-ticks-in-out` | ticks by 2 against 2.5 | deliberate §8 (tick step) | left ticks inward, bottom outward in both |
| `axes-ticks-off` | none | match | no ticks on any side |
| `axes-ticks-from-by` | left ticks by 2 against 2.5 | deliberate §8 (tick step) | bottom 0–10 by 2 as written in both |
| `axes-ticks-log-by` | none | match | bottom 1–100000 by ×10 |
| `axes-ticks-labelled-list` | left ticks by 2 against 2.5 | deliberate §8 (tick step) | Jan, Feb, Mar at 1, 2, 3 in both |
| `axes-ticks-format` | none | match | left 0.0–1.0 by 0.25 `%.1f` (so 0.2 and 0.8, as `%.1f` rounds), bottom `%.2f` |
| `axes-ticks-empty-label` | none | match | unlabelled bottom ticks at 0, 5, 10 |
| `axes-ticks-shift` | none | match | labels shifted down and left 0.1 in |
| `axes-ticks-sides` | we had no automatic ticks on the right and top | fixed db74fc0 | both now tick all four sides, right and top outward and labelled; by 2 against 2.5 (tick step) |
| `axes-ticks-negative-zero` | Faber labels the middle ticks `-0` | fixed 318a19c (ours printed `-0` too); Faber quirk now | spec §3.4 asks `%g` labels of the value, and a tick at zero is labelled 0 (`layout::ticks::tick_label`) |
| `axes-grid-styles` | ticks by 2 against 2.5; grid colour | deliberate §8 (tick step; grid colour) | dotted left grid, dashed bottom grid at the ticks in both |
| `axes-grid-labels` | bottom ticks by 2 against 2.5 | deliberate §8 (tick step) | low, mid, high at 25, 50, 75, no left ticks |
| `axes-grid-from-to-by` | left ticks by 2 against 2.5 | deliberate §8 (tick step) | grid 0–10 by 2.5, labelled, no bottom ticks |
| `axes-grid-coincident-label` | Faber drops the left automatic ticks where a grid list is given; we keep them, and draw 0 and 10 once | Faber quirk | grap(1): `grid` puts lines at the places given and does not say that automatic ticks on that side go; `ticks left off` is how a source asks for that (`axes-grid-labels`) |
| `layout-label-sides` | side labels | match | four labels on four sides |
| `layout-label-two-line` | Faber's first line overlaps the bottom tick labels | Faber quirk | Faber sets the label a fixed distance out whatever the tick labels' height; ours sits beyond them (geometry table, "Side label gap") |
| `layout-label-shift` | side labels | match | both shifts applied |
| `layout-plot-text-justify` | none | match | ljust, rjust, above and below about the points |
| `layout-label-size` | side labels | match | bigger at +2, smaller at −2 |
| `layout-label-stacked` | Faber prints one, two and three over each other | Faber quirk | design §8, "several `label` statements on one side stack outward" |
| `layout-label-long` | Faber's left label is cut at the top and bottom of the page | Faber quirk | ours fits the scene box (spec §7: the box holds every item); side labels |
| `layout-margin-bare-frame` | none | match | a bare 1 × 1 in frame |
| `layout-text-at-edge` | none | match | `bottom edge` overlaps the tick labels in both: text the author placed at the frame |
| `layout-invis-side` | ticks by 2 against 2.5 | deliberate §8 (tick step) | no top side in both |
| `layout-in-tick-label-gap` | ticks by 2 against 2.5 | deliberate §8 (tick step) | inward ticks, labels the same gap from the frame |
| `layout-dash-arrays` | ticks by 0.2 against 0.25 (so more grid lines) | deliberate §8 (tick step; dash geometry) | dashed frame, dashed and dotted lines, dotted grid |
| `macro-args` | none | match | four points through `pt` |
| `macro-copy-thru` | none | match | four rows through `pt` |
| `macro-defines-macro` | none | match | `sq` adds (3, 9) |
| `macro-nested-args` | we lost the outer `$1` in the inner define | fixed b611239 | both plot (3, 9) |
| `macro-if-else` | none | match | rises to (4, 4), falls to (8, 0) |
| `macro-sprintf-labels` | ticks by 2 against 2.5 | deliberate §8 (tick step) | 0.7, 1.7 and 2.7 on the line, `range up to 10` below |
| `axes-ticks-four-sides-at` | none | match | 0, 5, 10 on all four sides |
| `degenerate-all-equal` | Faber's y is 5–6 and the points sit on the frame | Faber quirk | spec §6: all-equal data opens to v ± max(\|v\|/10, 1), so 4–6 with the points centred |
| `degenerate-all-equal-x` | as above, along x | Faber quirk | spec §6 |
| `degenerate-all-equal-both` | as above, on both axes | Faber quirk | spec §6 |
| `degenerate-single-point` | Faber's ranges are 1–2 and 2–3, ours 0–2 and 1–3 | Faber quirk | spec §6 |
| `degenerate-all-zero` | Faber's ranges are 0–1, ours −1–1 | Faber quirk | spec §6 |
| `degenerate-many-decades-linear` | x ticks 0, 500000, 1e+06 against Faber's by 250000; y by 0.2 against 0.25 | deliberate §8 (tick step: the x label rule, 4c8dd23) | Faber's `%g` labels nearly touch; in DejaVu Serif ours ran together until 4c8dd23 |
| `degenerate-all-equal-log` | Faber's y has no ticks and the points sit on the top edge | Faber quirk | spec §6 (log: v/10 to 10v, so 0.5–50 with decades and 1, 2, 5) |
| `degenerate-many-decades-log` | every second decade labelled, against all ten | deliberate §8 (log ticks) | the same two points |
| `degenerate-log-negative` | Faber plots the 5 and drops −3 and 0 on an axis to 1e-05 | Faber quirk | spec §6 refuses a value not above 0 on a log axis: ours `grap.log-nonpositive` at 4:3 |
| `degenerate-log-zero-copy` | as above, for copied data | Faber quirk | ours `grap.log-nonpositive` at `log-zero.d` row 2 field 2 |
| `degenerate-log-zero-copy-thru` | as above, through `thru` | Faber quirk | as `degenerate-log-zero-copy` |

Counts: 24 match, 26 deliberate §8, 13 Faber quirk and 5 fixed, 68 in all (`axes-ticks-negative-zero` counts as fixed).

## The `none:` cases

Each was viewed beside `grap-language.md`'s rules, as Faber has no answer for them (refused syntax, our extensions, or loops Faber cannot survive). All 62 behave as the rules say. `injection-string-math-all` is correct but unreadable, as its 21 strings stack at one point; that is the case's purpose (no cell becomes a statement) and was a Task 6 minor.

| id | oracle | expected | verdict |
| --- | --- | --- | --- |
| `axes-ticks-no-side` | none:faber-syntax | ok | as the rules say. A list with no side goes on the bottom (B2 ruling): ticks at 2, 4, 6 below only. |
| `axes-ticks-in-all-sides` | none:faber-syntax | ok | as the rules say. `ticks in` with no side: inward automatic ticks on all four sides (B2 ruling; fixed db74fc0). |
| `axes-grid-ticks-off` | none:faber-syntax | ok | as the rules say. `grid left ticks off dotted`: grid lines labelled, no left ticks, as grap(1) lists. |
| `macro-recursive` | none:faber-limit | error:limit.depth | as the rules say. Stops at `limit.depth` (spec §10.1); Faber is killed (-9) at the memory limit. |
| `math-label` | none:extension | ok | as the rules say. Source text `p_theta` in MathItalic below the frame (spec §3.5 fallback). |
| `math-plotted` | none:extension | ok | as the rules say. `omega_0` in MathItalic at (5, 5). |
| `math-plot-expr` | none:extension | ok | as the rules say. `x^2` in MathItalic at (5, 5). |
| `bccb-out-latency-fig-latency` | none:csv | ok | as the rules say. Log x 50 to 5000, p50 solid under p99 dashed, labels in place. |
| `bccb-out-plots-fig-inline` | none:csv | ok | as the rules say. Four points from the inline pic, solid. |
| `bccb-out-plots-fig-readings` | none:csv | ok | as the rules say. Five readings from the table, peak 7.9 at 3. |
| `bccb-out-plots-fig-cloud` | none:csv | ok | as the rules say. 30 bullets falling left to right. |
| `degenerate-log-zero` | none:faber-limit | error:grap.log-nonpositive | as the rules say. `grap.log-nonpositive` at the 0 (spec §6); Faber loops to the memory limit. |
| `degenerate-log-zero-x` | none:faber-limit | error:grap.log-nonpositive | as the rules say. `grap.log-nonpositive` at the 0 on a log x (spec §6); Faber loops to the memory limit. |
| `degenerate-log-zero-default` | none:default-data | error:grap.log-nonpositive | as the rules say. `grap.log-nonpositive` at data row 2 field 2 of the `-d` file. |
| `degenerate-empty-copy` | none:faber-empty | ok | as the rules say. Frame 0 to 1 on both axes, no series, warning `grap.empty-data` (spec §6). |
| `degenerate-empty-copy-plain` | none:faber-empty | ok | as the rules say. As empty-copy, for a plain copy. |
| `degenerate-empty-default` | none:default-data | ok | as the rules say. As empty-copy, for the `-d` default data. |
| `injection-number-brace-close` | none:csv | error:grap.data-not-number | as the rules say. `grap.data-not-number` at the field: the cell is not one number, so it never becomes tokens (spec §5.2). |
| `injection-number-brace-open` | none:csv | error:grap.data-not-number | as the rules say. `grap.data-not-number` at the field: the cell is not one number, so it never becomes tokens (spec §5.2). |
| `injection-number-frame-invis` | none:csv | error:grap.data-not-number | as the rules say. `grap.data-not-number` at the field: the cell is not one number, so it never becomes tokens (spec §5.2). |
| `injection-number-copy` | none:csv | error:grap.data-not-number | as the rules say. `grap.data-not-number` at the field: the cell is not one number, so it never becomes tokens (spec §5.2). |
| `injection-number-define` | none:csv | error:grap.data-not-number | as the rules say. `grap.data-not-number` at the field: the cell is not one number, so it never becomes tokens (spec §5.2). |
| `injection-number-sh` | none:csv | error:grap.data-not-number | as the rules say. `grap.data-not-number` at the field: the cell is not one number, so it never becomes tokens (spec §5.2). |
| `injection-number-print` | none:csv | error:grap.data-not-number | as the rules say. `grap.data-not-number` at the field: the cell is not one number, so it never becomes tokens (spec §5.2). |
| `injection-number-semicolon` | none:csv | error:grap.data-not-number | as the rules say. `grap.data-not-number` at the field: the cell is not one number, so it never becomes tokens (spec §5.2). |
| `injection-number-brace-frame` | none:csv | error:grap.data-not-number | as the rules say. `grap.data-not-number` at the field: the cell is not one number, so it never becomes tokens (spec §5.2). |
| `injection-number-quote` | none:csv | error:grap.data-not-number | as the rules say. `grap.data-not-number` at the field: the cell is not one number, so it never becomes tokens (spec §5.2). |
| `injection-number-backslash-quote` | none:csv | error:grap.data-not-number | as the rules say. `grap.data-not-number` at the field: the cell is not one number, so it never becomes tokens (spec §5.2). |
| `injection-number-dollar-1` | none:csv | error:grap.data-not-number | as the rules say. `grap.data-not-number` at the field: the cell is not one number, so it never becomes tokens (spec §5.2). |
| `injection-number-dollar-dollar` | none:csv | error:grap.data-not-number | as the rules say. `grap.data-not-number` at the field: the cell is not one number, so it never becomes tokens (spec §5.2). |
| `injection-number-newline` | none:csv | error:grap.data-not-number | as the rules say. `grap.data-not-number` at the field: the cell is not one number, so it never becomes tokens (spec §5.2). |
| `injection-number-cr` | none:csv | error:grap.data-not-number | as the rules say. `grap.data-not-number` at the field: the cell is not one number, so it never becomes tokens (spec §5.2). |
| `injection-number-escape` | none:csv | error:grap.data-not-number | as the rules say. `grap.data-not-number` at the field: the cell is not one number, so it never becomes tokens (spec §5.2). |
| `injection-number-hash` | none:csv | error:grap.data-not-number | as the rules say. `grap.data-not-number` at the field: the cell is not one number, so it never becomes tokens (spec §5.2). |
| `injection-number-huge` | none:csv | error:grap.data-not-number | as the rules say. `grap.data-not-number` at the field: the cell is not one number, so it never becomes tokens (spec §5.2). |
| `injection-number-minus` | none:csv | ok | as the rules say. U+2212 −3 read as the number -3 (spec §5.2): one bullet at (-3, 2). |
| `injection-number-dot5` | none:csv | ok | as the rules say. .5 read as 0.5: one bullet. |
| `injection-number-p50` | none:csv | error:grap.data-not-number | as the rules say. `grap.data-not-number` at the field: the cell is not one number, so it never becomes tokens (spec §5.2). |
| `injection-name-brace-close` | none:csv | error:grap.syntax | as the rules say. `grap.syntax` at the field: the cell is not a plain name, so it is one string token and cannot name a line (spec §5.2). |
| `injection-name-brace-open` | none:csv | error:grap.syntax | as the rules say. `grap.syntax` at the field: the cell is not a plain name, so it is one string token and cannot name a line (spec §5.2). |
| `injection-name-frame-invis` | none:csv | error:grap.syntax | as the rules say. `grap.syntax` at the field: the cell is not a plain name, so it is one string token and cannot name a line (spec §5.2). |
| `injection-name-copy` | none:csv | error:grap.syntax | as the rules say. `grap.syntax` at the field: the cell is not a plain name, so it is one string token and cannot name a line (spec §5.2). |
| `injection-name-define` | none:csv | error:grap.syntax | as the rules say. `grap.syntax` at the field: the cell is not a plain name, so it is one string token and cannot name a line (spec §5.2). |
| `injection-name-sh` | none:csv | error:grap.syntax | as the rules say. `grap.syntax` at the field: the cell is not a plain name, so it is one string token and cannot name a line (spec §5.2). |
| `injection-name-print` | none:csv | error:grap.syntax | as the rules say. `grap.syntax` at the field: the cell is not a plain name, so it is one string token and cannot name a line (spec §5.2). |
| `injection-name-semicolon` | none:csv | error:grap.syntax | as the rules say. `grap.syntax` at the field: the cell is not a plain name, so it is one string token and cannot name a line (spec §5.2). |
| `injection-name-brace-frame` | none:csv | error:grap.syntax | as the rules say. `grap.syntax` at the field: the cell is not a plain name, so it is one string token and cannot name a line (spec §5.2). |
| `injection-name-quote` | none:csv | error:grap.syntax | as the rules say. `grap.syntax` at the field: the cell is not a plain name, so it is one string token and cannot name a line (spec §5.2). |
| `injection-name-backslash-quote` | none:csv | error:grap.syntax | as the rules say. `grap.syntax` at the field: the cell is not a plain name, so it is one string token and cannot name a line (spec §5.2). |
| `injection-name-dollar-1` | none:csv | error:grap.syntax | as the rules say. `grap.syntax` at the field: the cell is not a plain name, so it is one string token and cannot name a line (spec §5.2). |
| `injection-name-dollar-dollar` | none:csv | error:grap.syntax | as the rules say. `grap.syntax` at the field: the cell is not a plain name, so it is one string token and cannot name a line (spec §5.2). |
| `injection-name-newline` | none:csv | error:grap.syntax | as the rules say. `grap.syntax` at the field: the cell is not a plain name, so it is one string token and cannot name a line (spec §5.2). |
| `injection-name-cr` | none:csv | error:grap.syntax | as the rules say. `grap.syntax` at the field: the cell is not a plain name, so it is one string token and cannot name a line (spec §5.2). |
| `injection-name-escape` | none:csv | error:grap.syntax | as the rules say. `grap.syntax` at the field: the cell is not a plain name, so it is one string token and cannot name a line (spec §5.2). |
| `injection-name-hash` | none:csv | error:grap.syntax | as the rules say. `grap.syntax` at the field: the cell is not a plain name, so it is one string token and cannot name a line (spec §5.2). |
| `injection-name-huge` | none:csv | error:grap.syntax | as the rules say. `grap.syntax` at the field: the cell is not a plain name, so it is one string token and cannot name a line (spec §5.2). |
| `injection-name-minus` | none:csv | error:grap.syntax | as the rules say. `grap.syntax` at the field: the cell is not a plain name, so it is one string token and cannot name a line (spec §5.2). |
| `injection-name-dot5` | none:csv | error:grap.syntax | as the rules say. `grap.syntax` at the field: the cell is not a plain name, so it is one string token and cannot name a line (spec §5.2). |
| `injection-name-p50` | none:csv | ok | as the rules say. p50 is a plain name, so it names the line: one bullet. |
| `injection-string-math-all` | none:csv | ok | as the rules say. All 21 cells as text in a string and as math source text, never statements; the 21 strings stack at (1, 1), unreadable but correct (Task 6 minor). |
| `injection-name-line` | none:csv | ok | as the rules say. Two named lines, p50 solid and p99 dashed. |

## The faults fixed

Each has a failing test in grap-svg's own tests first, then the fix, then a re-snapshot whose changed ids were checked against those expected and viewed again.

| commit | fault | test | cases |
| --- | --- | --- | --- |
| 018c7d8 | lines were drawn outside the frame; Faber clips them | `render.rs` `lines_are_clipped_at_the_frame` | `lines-clipped-points` added |
| db74fc0 | `ticks right out` and `ticks top out` with no list gave no automatic ticks; and `ticks in` / `ticks out` with no side now reach all four sides | `interp.rs` `ticks_with_a_side_and_no_list_are_automatic`, `ticks_in_or_out_with_no_side_reach_all_four_sides` | `axes-ticks-sides`, `axes-ticks-in-all-sides` added |
| 318a19c | a tick listed at −0 was labelled `-0` | `interp.rs` `a_tick_at_minus_zero_is_labelled_zero` | `axes-ticks-negative-zero` added |
| b611239 | a `define` inside a macro lost the outer call's `$n` | `expand.rs` `an_inner_define_takes_the_outer_arguments` | `macro-nested-args` added |
| 4c20ace | grid lines in `Grid`, #d9d9d9, were 1.4:1 against white and vanished when dotted | `render.rs` `grid_lines_are_legible` (3:1 or more) | grid cases re-snapshotted |
| f0f6b1d | text clipped at the scene edge in DejaVu Serif (`log-loglog`, `degenerate-many-decades-log`, `layout-label-long`, `injection-string-math-all`): slack 20% to 30% | `render.rs` text-slack test at 1.3 | most snapshots move by the wider box |
| 1c72c5e | a side label crowded its tick labels in a wider face | `render.rs` `side_label_gap_survives_a_wider_face` | |
| 4c8dd23 | automatic x tick labels ran together in a wider face (`degenerate-many-decades-linear`) | `render.rs` `automatic_x_tick_labels_do_not_run_together` | |
| d8c219a | a line of one number was refused; Faber plots it as y at its count (and Step 5's block 01 needs it) | `interp.rs` `numbers`; `data.rs` `errors_in_a_row_are_at_the_field` updated | `lines-one-number` added |

## Other differences, classified

| difference | verdict |
| --- | --- |
| `dashed 0.1` looks longer in Faber on short segments | deliberate §8 (dash geometry): straight lines measure the same |
| Faber's bullet is about 4 px, ours 4.8 px | deliberate §8 (dash geometry) |
| no `pi` | no change: Faber has none either ("pi is uninitialized, using 0.0"); the cases assign it |
| `%g` puts 10000 and 1e+06 on one axis | Faber does the same; recorded in design §8 (log ticks) |
| `%` (modulo) is refused; Faber accepts it | Faber quirk: not in grap(1), and spec §3.1 lists `+ - * / ^`; carry-over |
| `below` text at the frame meets the tick labels | Faber collides the same way; the author placed it (`layout-text-at-edge`); carry-over idea |
| Faber needs `coord x … y … log x` in that order | Faber quirk |
| Faber draws a circle only when its centre is in the frame; we always draw it | recorded in design §8 (clipping); carry-over |

## The geometry check

Every row of the geometry table in `grap-language.md` was checked against Faber's grap(1) (1.47, `man -P cat grap`), `/usr/share/grap/grap.defines`, groff's pic.ms and the oracle PNGs, and its Source cell corrected. Measured at 96 dpi: frame 288 × 192 px, tick length 12 px, tick-label gap 3 to 7 px to the ink, side labels about 0.35 in out whatever the tick labels' width, `above`/`below` gap about 3 px, bullet about 4 px. pic's `arrowht` 0.1, `arrowwid` 0.05 and `dashwid` 0.05 come from pic.ms. Where ours differs on purpose (horizontal side labels, the side-label gap, stacked labels, the bullet, the dash pattern, grid colour) the table and design §8 say so. CSTR 114 is not available, so it was not checked.

## The font-clipping check

The review page was rendered with `--font "DejaVu Serif"`, `"Noto Serif"` and `"Liberation Serif"`. A measuring script read each face with PIL and measured all 982 strings of every case against the scene box and against neighbouring tick labels. Before the fixes DejaVu Serif clipped four cases at the scene edge and ran x tick labels together in one; f0f6b1d, 1c72c5e and 4c8dd23 fixed them. Now no string clips and no tick labels overlap in any of the three faces; the least room left is 2.27 units, on `scatter-markers`' `5`. Twelve edge-critical cases were also screenshotted in each face and viewed. The remaining cases were checked by measurement, not by eye in each face.

## Compatibility with Faber's examples

Faber's `/usr/share/doc/grap/examples/` was copied to `target/tmp/grap-faber-examples/`, its 54 `.G1`…`.G2` blocks extracted with a `python3 -I` script (kept outside the repository), and `grapsvg` run on each in that directory under `grapcorpus.run_limited`'s default limits. None of Faber's text or data is committed, and only `grapsvg` was run on them.

B3: 20 rendered, 34 failed. After B4 (the default build, no feature): **36 render, 18 fail.** By code: `grap.syntax` 6, `grap.bad-char` 5, `grap.removed` 4, `grap.bad-define` 1, `grap.data-not-number` 1, `grap.undefined-coord` 1. By code, B3 had `grap.syntax` 16, `grap.unsupported` 6, `grap.bad-char` 5, `grap.removed` 4, and one each of the others. The `--features math` build gives the same 36 and the same failures: no example uses `math`.

Of B3's 18 blocks classified B4, 15 now render: the standard-macro-library blocks 10, 11, 13, 15, 17, 19, 24, 30, 32, 42, 44 and 50, and the bar blocks 33, 34 and 35. Three still fail, none for a B4 reason:

- 36 (`bar … fill $4`, then `$3 size -2 ljust at …` where field `$3` is a quoted string): `grap.syntax` at `size`. A string from a data field is a value, never source (spec §5.2), so `$3` is a name here, as in block 53. The bars themselves parse.
- 37 and 51 (`circle … rad 0.5`): `grap.syntax` at `rad`. Faber accepts `rad` for `radius`; grap-svg takes only `radius`. This was hidden behind the B4 features and is new in this count (a possible small extension; carried below).

Block 41 (`through`) now renders too. Block 54 fails with `grap.undefined-coord`: it plots `bar` before any `coord`, and its `strptime` is not a built-in either.

B3's 34 failures, classified now (41, which B3 called not planned, was done in B4 and is not in the table; 15 + 3 + 9 + 6 = the 33 others):

| classification | blocks | what |
| --- | --- | --- |
| B4, settled | 15 | macro library 10, 11, 13, 15, 17, 19, 24, 30, 32, 42, 44, 50; `bar` 33, 34, 35 |
| B4, still failing | 3 | 36 (string field as source), 37 and 51 (`rad`); `color` in 51 itself is accepted |
| §3.2 removed | 9 | troff lines (`.ft`, `.ps`): 05, 40, 45. `graph` placement: 16, 21, 38, 43, and 39, whose macro arguments are raw text with `.`. `pic` pass-through: 49 |
| not planned | 6 | 09 `copy thru {…} "file"` word order; 46 and 47 use the keywords `from` and `to` as variables; 48 `define bar`, as `bar` is a keyword; 53 compares string data (spec §5.2, §11); 54 `strptime` and no `coord` |

## B4's cases

B4 added 28 cases (`b4-*` 3, `bar-*` 9 with `bar-minimal` renamed from B3's `math-bar-refused`, `colour-*` 7, `injection-colour-semicolon`, `layout-text-below-ticks`, `lines-draw-colour`, `macro-library-*` 2, `math-typeset-*` 3 and `bccb-out-mechanics-fig-orbit`), for 157: 88 with `oracle` `faber` and 69 with a `none:` oracle. Every one was viewed on the review page with Faber's image beside it where there is one (`grap-extensions.md`, "What was viewed").

## Carry-overs

- Settled in B4: `%` as modulo, `through`, `below` text clear of the tick labels, circles outside the frame dropped, and `Grid` lines back in the `Grid` role (design §8).
- `rad` as an abbreviation of `radius` (Faber's blocks 37 and 51).
- `injection-string-math-all` is unreadable by design; a different layout of its strings would make it a better review case.

## Not covered

- CSTR 114, the original grap report, was not available; nothing here was checked against it.
- Platforms other than x86-64 Linux. The snapshots were made and checked there, in debug and release; the other platforms wait for B5's snapshot job.
- Faber's grap is trusted input only for the oracle; no untrusted program was run through it (`corpus/grap/README.md`).

# grap-svg

Bentley and Kernighan's grap language, which draws graphs from data, written as SVG. The source and any data are treated as untrusted: every resource is bounded by `Limits`, nothing panics, and equal inputs give equal bytes. The crate is `no_std` with `alloc`, and its only dependency is figure-base.

## Example

```rust
use grap_svg::{NoData, SvgOptions, render_svg};

let source = "frame ht 1 wid 1.5
label left \"y\"
label bot \"x\"
draw solid
0 0
1 1
2 4
";
let svg = render_svg(source, &NoData, &SvgOptions::default()).unwrap().value;
assert!(svg.starts_with("<svg"));
assert!(svg.contains(">x</text>"));
```

## Pipeline

`render` checks the input limit, expands macros and raw data lines, parses, runs the program into a model, and lays it out as a figure-base `Scene`. `render_svg` writes the scene as a standalone SVG document under the default `Options`, and `render_svg_with` under the caller's. `highlight` classifies a source for editors, and `codes` lists every diagnostic.

## API

- `Options { font_size, metrics, label_math, limits, variables }`, with `Default`: the base text size in points, the text metrics (DejaVu by default), the hook for `math "…"` strings (none by default), the `Limits`, and variables set before the program runs.
- `LabelMath` and `MathBox`: the caller's hook that typesets a `math "…"` string's content (eqn-svg notation) at its size in points, returning a sub-scene with its width, ascent and descent in scene units (96 to the inch). grap places the box where text of those extents would go, wraps its items in a `math` group, gives its foreground items the string's `color`, and rebases the hook's diagnostics onto the grap source. A bad box is `grap.bad-math-box`. Without a hook a `math` string is its source text in the `MathItalic` role.
- `math::EqnLabels`, with the `math` feature (off by default): the `LabelMath` hook backed by eqn-svg. `EqnLabels::compile` reads eqn definition files as `grapsvg --defs` does and measures with the built-in metrics; `EqnLabels::new` takes compiled `eqn_svg::Defs`, the `Limits` and the caller's `Metrics`, so an editor can typeset with the font it draws in. Without the feature the library depends on figure-base alone.
- `Graph { scene, width, height, used_default_data }`.
- `DataSource` (a default table and named ones) and `Rows` (rows of text fields); `TextRows::from_whitespace` reads grap's own format, and `NoData` is no data.

## Data

A field is a value, never source (spec §5.2). Substituted for `$n` in a `copy … thru` template it becomes exactly one token: a number if it matches the number grammar (a U+2212 minus included), a name if it is a word that is not a keyword, and otherwise a string. So no cell can open or close a block or add a statement. In a string, `$n` is the field's text; in `math "…"` it is not substituted. A string or an empty field where a number is needed is an error located at the field: `Location::Data` for a data source, or its span for raw lines in the source.

## Limits

`max_input_bytes` is checked before lexing; `max_tokens` counts expanded and substituted tokens; `max_depth` bounds macro, block, expression and `copy` nesting (a 2 MiB stack holds the ceiling); `max_steps` counts statements, loop iterations and data rows; `max_items` and `max_output_bytes` bound the scene and the SVG. A NaN or an infinity is the error `grap.not-finite`.

## The grapsvg tool

```text
grapsvg [-o FILE] [-d FILE] [--csv] [--header N] [-D NAME=VAL]... [--resolved] [--format json] [-h] [--] [input.grap]
```

With `--features math` the usage line also has `[--defs FILE]...`, eqn definitions for `math` labels as `eqnsvg --defs` takes them.

`-d` gives the default data, and `copy "name"` reads a file relative to the input's directory. A name must be a relative path of plain names with no empty, `.` or `..` part, and a symbolic link or anything but a regular file is refused. A diagnostic in data gives its row and field, counted from 1; rows count data rows only (after the `--header` rows, with empty lines skipped), not the file's line numbers.

## Later stages

B4 (extensions) is done, and `docs/notes/grap-extensions.md` records it. The library takes a `LabelMath` hook for `math "…"` labels, and with `--features math` provides one backed by eqn-svg, `math::EqnLabels`; `grapsvg` built with the feature typesets labels through it (and reads `--defs FILE`), and otherwise draws their source text. The standard macro library is here. `bar` draws a bar chart's bars. Colours (`color` with a role word such as `series2` or a quoted CSS colour), a circle's or a bar's `fill` and `thickness` in points are here. B5 (hardening) is done, and `docs/notes/grap-hardening.md` records its gate: five fuzz targets (`fuzz/README.md`), each run for an hour without a finding, the property tests at 20,000 cases, and the corpus in the Linux snapshot job (`tools/snapshot_job.py`), natively in both builds and under Miri on five other targets through the library. There is no C API (the owner dropped it).

## Licence

Apache-2.0: see `LICENSE` and `NOTICE` at the root of the repository. The crate is not published on crates.io yet.

//! The diagnostic codes of grap-svg, with the `limit.*` codes of figure-base.
//!
//! The catalogue is stable. A code is never renamed or reused, and a retired one
//! stays documented here as retired, in [`RETIRED`]. A retired code is no longer raised and
//! has no case; [`ALL`] lists only the codes that can still fire.
//!
//! Each constant says when its code fires and where the diagnostic is located, with
//! one example source.

use figure_base::Code;

pub use figure_base::codes::{
    LIMIT_DEPTH, LIMIT_INPUT, LIMIT_ITEMS, LIMIT_OUTPUT, LIMIT_STEPS, LIMIT_TOKENS,
};

/// A built-in function is called with the wrong number of arguments: `rand` takes none,
/// `atan2`, `min` and `max` take two, `sprintf` takes one or more, and every other
/// function takes one. Located over the call, from its name to its `)`. Example:
/// `x = atan2(1)`, located at `atan2(1)`.
pub const BAD_CALL: Code = Code("grap.bad-call");

/// The source contains a character grap does not use, or a `\` that does not end a
/// line. Located at the character. Example: `x ~ y`, located at the `~`.
pub const BAD_CHAR: Code = Code("grap.bad-char");

/// A `define` or `undefine` has no name, names a keyword, or was passed in as a macro
/// argument rather than written in a source or body. Located at the name, or at the
/// `define` when there is none. Example: `define frame { }`, located at `frame`.
pub const BAD_DEFINE: Code = Code("grap.bad-define");

/// A colour is not one: after `color`, `colour`, `fill` or `fillcolor`, an unquoted
/// word that is not a role (`fg`, `muted`, `grid`, `series1` to `series8`), a string
/// that is not a CSS named colour, `#rgb` or `#rrggbb`, or a number where a colour is
/// needed; or a `fill` shade outside [0, 1]. Located at the word, the string or the
/// shade's expression, or at the data field the value came from. Example:
/// `line from 0,0 to 1,1 color "#abcd"`, located at `"#abcd"`.
pub const BAD_COLOUR: Code = Code("grap.bad-colour");

/// A `math "…"` string's [`LabelMath`](crate::LabelMath) hook returned a box with a
/// number that is not finite, a width below 0, an ascent plus descent below 0, or a
/// scene with a coordinate that is not finite, a radius, text size, stroke width or
/// dash entry that is not finite or is below 0, or an empty dash; or it failed without
/// giving an error. Reached only with a hook in `Options`. Located at the
/// string, from `math` to the closing quote. Example: a hook whose box is NaN wide, for
/// `label bot math "x"`, located at `math "x"`.
pub const BAD_MATH_BOX: Code = Code("grap.bad-math-box");

/// A `$` is not followed by one or two digits making a value from 1 to 99. Located from
/// the `$` over the digits it has. Example: `$0`, located at all of it, or `$x`,
/// located at the `$`.
pub const BAD_DOLLAR: Code = Code("grap.bad-dollar");

/// The `font_size` a caller passes in `Options` is not a finite number above 0.
/// Located at an empty span, 0..0, since it is not in the source. Example: a
/// `font_size` of 0.
pub const BAD_FONT_SIZE: Code = Code("grap.bad-font-size");

/// A number has an exponent with no digits, or is too large to be finite. Located over
/// the whole number. Example: `1e+`, or `1e400`.
pub const BAD_NUMBER: Code = Code("grap.bad-number");

/// The value given to `srand`, truncated towards zero, is not a finite number within
/// `[-2^63, 2^63)`. Located at the argument. Example: `srand(1e300)`, located at
/// `1e300`. A literal of 2^63 - 1 reads as 2^63, so the largest accepted seed is
/// 2^63 - 1024.
pub const BAD_SEED: Code = Code("grap.bad-seed");

/// A length or size is out of range: a frame `ht` or `wid` not above 0, a circle's
/// `radius` below 0, a text size not above 0 points once `size` is applied, a
/// `dotted` or `dashed` spacing not above 0, or a `thickness` not above 0. Located at the expression. Example:
/// `frame ht 0`, located at `0`.
pub const BAD_SIZE: Code = Code("grap.bad-size");

/// A `for` loop or a tick or grid range steps by a value that cannot reach its bound:
/// `by` is not greater than 0 for `+` and `-`, or not greater than 1 for `*` and `/`,
/// or the first value is not greater than 0 for `*` and `/`, or the bound is not
/// greater than 0 for `/`. Always located at the `by` expression. Example:
/// `for i from 0 to 1 by 0 do { }`, located at the `0` after `by`.
pub const BAD_STEP: Code = Code("grap.bad-step");

/// A variable passed in by the caller before the program runs (`grapsvg -D`) has a
/// name that is not `[A-Za-z_][A-Za-z0-9_]*` or is a keyword, or its value is not
/// finite. Located at an empty span, 0..0, since it is
/// not in the source. Example: the variable `frame` = 1.
pub const BAD_VARIABLE: Code = Code("grap.bad-variable");

/// A warning: a text placed `at` a point outside the frame is dropped, because it is
/// clipped, which is the default. A point on the frame's edge is inside. `unclipped`
/// draws it. Located at the point's x: the statement for a point in the source, or the
/// data field. Example: `coord x 0,1 y 0,1` then `"a" at 2, 2`, located at
/// `"a" at 2, 2`.
pub const CLIPPED_TEXT: Code = Code("grap.clipped-text");

/// A data field used where a number is needed is empty, or holds only spaces and tabs
/// (spec §5.2). How gaps in data are handled is open, so for now one is an error.
/// Located at the field: `Location::Data` for a data source, or the field's span in a
/// raw row. Example: `copy until "E"` then the lines `"" 1` and `E`, located at `""`.
pub const DATA_EMPTY: Code = Code("grap.data-empty");

/// A `$n` in a `copy … thru` template comes straight after `math`, where a data field
/// would become eqn notation (spec §5.2). This holds also when a macro put the `$n`
/// there. Located at the `$n`. Example: `copy thru { plot math $1 at 1, 1 }`, located
/// at `$1`.
pub const DATA_IN_MATH: Code = Code("grap.data-in-math");

/// A data field used where a number is needed is not one: a field that is a string by
/// the field grammar (spec §5.2), or a name that is no variable with a value, in a
/// `copy … thru` row or in a row that `copy` without `thru` reads as a number line.
/// Located at the field: `Location::Data` for a data source, or the field's span in a
/// raw row. Example: `copy until "E" thru { next at $1, 1 }` then the lines `abc` and
/// `E`, located at `abc`.
pub const DATA_NOT_NUMBER: Code = Code("grap.data-not-number");

/// A `/` divides by zero. Located at the `/`. Example: `x = 1/0`, located at `/`.
pub const DIVIDE_BY_ZERO: Code = Code("grap.divide-by-zero");

/// A warning: a `copy` read no rows, from an empty data source, an empty block, or a
/// table whose first row matches its `until`. Located over the `copy` statement.
/// Example: `data "e"`, `end "e"`, then `copy "e"`, located at `copy "e"`.
pub const EMPTY_DATA: Code = Code("grap.empty-data");

/// A `coord` statement gives an axis a range whose two ends are equal. Located over the
/// `coord` statement. Example: `coord x 1, 1`, located at all of it.
pub const EMPTY_RANGE: Code = Code("grap.empty-range");

/// A `sprintf` format, or a tick format, is not one grap-svg can use: it has no
/// conversion, a conversion it does not have, a width or precision above 64, fewer
/// values than conversions, or a value of the wrong kind. Located over the format
/// string. Example: `print sprintf("%d %d", 1)`, located at `"%d %d"`.
pub const FORMAT: Code = Code("grap.format");

/// An axis that is logarithmic has an explicit bound, or a value, that is not greater
/// than 0. For a `coord` bound it is located over the `coord` statement. For data it
/// is the first such value in program order, located at the value: `Location::Data`
/// for a data source's field, or the number's span in the source or a raw row (a
/// point an expression gives is located over its statement). A tick or grid line at a
/// value not above 0 is located at the axis's range, as for `grap.range-overflow`.
/// Example: `coord x 0, 1 log x`, located at all of it, or `coord log y` then `1 0`,
/// located at the `0`.
pub const LOG_NONPOSITIVE: Code = Code("grap.log-nonpositive");

/// A `$n` in a `copy … thru` template names a field the row does not have. Located at the
/// `$n`. Example: `copy thru { next at $1, $3 }` over rows of two fields, located at
/// `$3`.
pub const MISSING_FIELD: Code = Code("grap.missing-field");

/// An unnamed `copy` runs, but the caller gave no default data source. Located over the
/// `copy` statement. Example: `copy` with no data, located at `copy`.
pub const NO_DATA: Code = Code("grap.no-data");

/// An expression's value is not a finite number, as for `sqrt(-1)`, `log(0)` or
/// `2^2000`. Located over the expression. Example: `x = sqrt(-1)`, located at
/// `sqrt(-1)`.
pub const NOT_FINITE: Code = Code("grap.not-finite");

/// A note, not an error: what a `print` statement printed, as `%g` of a number or as
/// the string, with control characters as spaces. Located over the statement. Example:
/// `print 1`, whose message is `1`.
pub const PRINT: Code = Code("grap.print");

/// An axis range, a point or a tick is too large to lay out. The range's ends are not
/// finite once the margin is added, or the lower end of a log axis's range is 0 once
/// its margin divides it, or the two ends are too far apart to subtract. That is
/// located over the `coord` statement for an explicit range, or at the axis's first
/// data value in program order (an empty span, 0..0, for an axis with no data). A point
/// that maps more than 10^15 units from the frame is located at its value, and a tick
/// or grid line at the axis's range as above. A frame too large to draw is reported at
/// the first point, tick or grid line that maps too far from it, located as above, or
/// at 0..0 when none does; text or a circle too large to draw is located at 0..0.
/// Example: data from `-1.7e308` to `1.7e308` on one axis, located at `-1.7e308`.
pub const RANGE_OVERFLOW: Code = Code("grap.range-overflow");

/// A `data "name"` or a `copy until "s"` with no file, which read raw data lines, came
/// from a macro body. Raw lines are read only from the source text itself. Located at
/// the `data` or `copy`. Example: `define m { data "x" }` then `m`, located at `data`.
pub const RAW_IN_MACRO: Code = Code("grap.raw-in-macro");

/// A feature of the original grap that grap-svg removed: `sh` (shell commands), `pic`,
/// `graph` and `svg` (pass-through), and a line whose first character is a `.` not
/// starting a number (a troff request such as `.G1`). Located at the word, or over the
/// line. Example: `sh { ls }`, located at `sh`.
pub const REMOVED: Code = Code("grap.removed");

/// A warning: a `sprintf` is given more values than its format converts, and the rest
/// are ignored. Located over the call. Example: `print sprintf("%g", 1, 2)`, located at
/// `sprintf("%g", 1, 2)`.
pub const SURPLUS_ARGS: Code = Code("grap.surplus-args");

/// The tokens do not make a statement: the message names what was expected, and it is
/// located at the token found there, or at an empty span at the end of the input. A
/// string where a number is needed, other than as an operand of `==` or `!=` or an
/// argument of `strlen` or `sprintf`, is one too, located at the string. Example: `frame ht`,
/// located at the end, 8..8.
pub const SYNTAX: Code = Code("grap.syntax");

/// A string is used where a number is needed (in arithmetic, a comparison other than
/// `==` and `!=`, a condition or a value), a number where a string is needed (a
/// `sprintf` format or `strlen`), or `==` or `!=` compares a string with a number. A
/// data field where a number is needed is `grap.data-not-number` or `grap.data-empty`
/// instead. Located at the operand. Example: `if "a" == 1 then { }`, located at `1`.
pub const TYPE: Code = Code("grap.type");

/// A macro body in braces, or one between delimiters, is not closed before the end of
/// its text, or a macro call's arguments have no closing `)`. Located at the `define`,
/// or at the call's `(`. Example: `define a {`, located at `define`.
pub const UNCLOSED_BLOCK: Code = Code("grap.unclosed-block");

/// The text ends inside raw data lines: no line `end "name"` closes a `data "name"`, or
/// no line starting with the `until` string closes a `copy until`. Located at the `data`
/// or `copy`. Example: `copy until "E"` then the line `1 2`, located at `copy`.
pub const UNCLOSED_DATA: Code = Code("grap.unclosed-data");

/// A quoted string has no closing quote before the end of its line. Located from the
/// opening quote to the end of the line. Example: a quote then `ab`.
pub const UNCLOSED_STRING: Code = Code("grap.unclosed-string");

/// A name given as a coordinate system in `ticks` or `grid`, after `on`, `auto`, `at` or
/// `from`, that no earlier `coord` statement declared. After `at` or `from` a name is
/// read as one only when an expression follows it. Located at the name. Example:
/// `ticks left on zz`, located at `zz`.
///
/// It is also reported when the program runs, for a name that a `coord` statement
/// declares but that has not run, as one inside `if 0 then { … }`. That is located
/// over the statement that uses the name. Example: `if 0 then { coord c }` and then
/// `next at c 1, 1`, located at `next at c 1, 1`.
pub const UNDEFINED_COORD: Code = Code("grap.undefined-coord");

/// A variable is used before any value is assigned to it. Located at the name. Example:
/// `print y`, located at `y`.
pub const UNDEFINED_VARIABLE: Code = Code("grap.undefined-variable");

/// A `copy "name"` names no inline `data` block that has run and no data source the
/// caller gave. Located at the quoted name. Example: `copy "zz"`, located at `"zz"`.
pub const UNKNOWN_DATA: Code = Code("grap.unknown-data");

/// A `thru` is followed by a word that names no macro. Located at the word. Example:
/// `copy thru nosuch`, located at `nosuch`.
pub const UNKNOWN_MACRO: Code = Code("grap.unknown-macro");

/// Retired in B4: no longer raised, since `bar` is supported. It was a word of an
/// extension that grap-svg did not have yet, located at the word; `bar up 3 ht 2` gave
/// it before B4. The name stays reserved and is never reused.
pub const UNSUPPORTED: Code = Code("grap.unsupported");

/// The retired codes, sorted by string. They are not in [`ALL`].
pub const RETIRED: &[Code] = &[UNSUPPORTED];

/// Every code that can still fire, `grap.*` and `limit.*`, sorted by string.
pub const ALL: &[Code] = &[
    BAD_CALL,
    BAD_CHAR,
    BAD_COLOUR,
    BAD_DEFINE,
    BAD_DOLLAR,
    BAD_FONT_SIZE,
    BAD_MATH_BOX,
    BAD_NUMBER,
    BAD_SEED,
    BAD_SIZE,
    BAD_STEP,
    BAD_VARIABLE,
    CLIPPED_TEXT,
    DATA_EMPTY,
    DATA_IN_MATH,
    DATA_NOT_NUMBER,
    DIVIDE_BY_ZERO,
    EMPTY_DATA,
    EMPTY_RANGE,
    FORMAT,
    LOG_NONPOSITIVE,
    MISSING_FIELD,
    NO_DATA,
    NOT_FINITE,
    PRINT,
    RANGE_OVERFLOW,
    RAW_IN_MACRO,
    REMOVED,
    SURPLUS_ARGS,
    SYNTAX,
    TYPE,
    UNCLOSED_BLOCK,
    UNCLOSED_DATA,
    UNCLOSED_STRING,
    UNDEFINED_COORD,
    UNDEFINED_VARIABLE,
    UNKNOWN_DATA,
    UNKNOWN_MACRO,
    LIMIT_DEPTH,
    LIMIT_INPUT,
    LIMIT_ITEMS,
    LIMIT_OUTPUT,
    LIMIT_STEPS,
    LIMIT_TOKENS,
];

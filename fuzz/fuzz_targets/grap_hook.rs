//! grap's `math` strings typeset by a hostile hook: `render` and `render_svg_with` of
//! `HOOK_PROGRAM` (`math` side labels, tick labels, a tick format, a macro's, a point's
//! and a plotted string) with a `FakeMath` built from any bytes by `arbitrary`. Each
//! string's answer is a `MathBox` of any scene (any items, groups nested up to 300 deep,
//! past `Limits::DEPTH_CEILING`, any `f64`s), or an `Err` of any diagnostics (any
//! origin, span, code, severity and message, control characters included).
//!
//! The render must pass `check_render_no_data`, which is `check_render` with no data
//! source: so every diagnostic, the hook's rebased ones among them, passes the checks of
//! `check_located` (in range and on char boundaries of the grap source, in `Origin(0)`,
//! never in data, and no control character in its message).
//! With `GRAP_FUZZ_STATS` set, it prints the share of its inputs that render `Ok`.
#![no_main]

use arbitrary::Unstructured;
use grap_fuzz::invariants::check_render_no_data;
use grap_fuzz::hook::{FakeMath, HOOK_PROGRAM};
use grap_fuzz::tally;
use grap_svg::{NoData, Options, render};
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let Ok(hook) = FakeMath::arbitrary(&mut Unstructured::new(data)) else {
        tally(|| false);
        return;
    };
    let opts = Options {
        label_math: Some(&hook),
        ..Options::default()
    };
    tally(|| render(HOOK_PROGRAM, &NoData, &opts).is_ok());
    if let Err(e) = check_render_no_data(HOOK_PROGRAM, &opts) {
        panic!("{e}");
    }
});

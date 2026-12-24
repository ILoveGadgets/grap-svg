//! grap's whole pipeline, `render` and `render_svg_with` under default `Options`,
//! through `grap_invariants::check_render` (or `check_render_no_data`). Input:
//! `GrapInput`, UTF-8: the source, then a NUL and the rows of the default data source;
//! no NUL, no data source. With `GRAP_FUZZ_STATS` set, it prints the share of its inputs
//! that render `Ok`, a non-UTF-8 one counted as not.
#![no_main]

use grap_fuzz::grap::{GrapInput, mend_grap_bad_chars};
use grap_fuzz::tally;
use grap_svg::{Options, render};
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let Some(input) = GrapInput::decode(data) else {
        tally(|| false);
        return;
    };
    let opts = Options::default();
    tally(|| input.with_data(|data| render(input.source, data, &opts).is_ok()));
    if let Err(e) = input.check(&opts) {
        panic!("{e}");
    }
});

// libFuzzer's mutation, then the input mended to UTF-8, so that no input is lost to the
// early return above, and on three in four the program's characters to grap's.
libfuzzer_sys::fuzz_mutator!(|data: &mut [u8], size: usize, max_size: usize, seed: u32| {
    grap_fuzz::mutate_with(data, size, max_size, seed, 0, mend_grap_bad_chars)
});

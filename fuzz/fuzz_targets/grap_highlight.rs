//! grap's `highlight` of any UTF-8 text, through `grap_invariants::check_highlight`, twice
//! alike.
#![no_main]

use grap_fuzz::grap::mend_grap_bad_chars;
use grap_fuzz::invariants::check_highlight;
use grap_svg::highlight;
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let Ok(source) = core::str::from_utf8(data) else {
        return;
    };
    if let Err(e) = check_highlight(source) {
        panic!("{e}");
    }
    assert_eq!(highlight(source), highlight(source), "not deterministic");
});

// As grap_pipeline's: UTF-8, and on three mutations in four grap's characters only
// outside strings and comments, up to a NUL.
libfuzzer_sys::fuzz_mutator!(|data: &mut [u8], size: usize, max_size: usize, seed: u32| {
    grap_fuzz::mutate_with(data, size, max_size, seed, 0, mend_grap_bad_chars)
});

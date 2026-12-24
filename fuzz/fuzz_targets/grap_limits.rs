//! grap's pipeline under caller limits. Input: 24 bytes of `Limits`
//! (`grap_limits_from`: `eqn_limits`'s, with `max_steps` held to its default too), then
//! a `GrapInput`. `check_render` runs under those limits; then `render_svg_with` under
//! them must give what it gives under the default limits, or fail where that fails,
//! and the limits it is given never exceed the defaults where they matter, so:
//!
//! - an `Ok` is the default's `Ok`, SVG and warnings alike;
//! - an `Err` with no `limit.*` code is the default's outcome exactly;
//! - in any other `Err`, the first error (a warning may come before it) has a
//!   `limit.*` code or the code of the default's first error.
//!
//! `max_depth` takes any `u32`, so a fuzzed limit may be wider than the default's. It
//! is no wider in effect only because grap holds it to `Limits::DEPTH_CEILING`, which
//! is the default's `max_depth`. The target asserts that the two are equal, so that if
//! either moves it fails at once with the reason, rather than report a false finding.
#![no_main]

use grap_fuzz::grap::{GrapInput, grap_limits_from, mend_grap_bad_chars};
use grap_fuzz::{LIMITS_BYTES, mutate_with};
use grap_svg::{Diagnostic, Limits, Options, Outcome, Severity, SvgOptions, render_svg_with};
use libfuzzer_sys::fuzz_target;

fn is_limit(d: &Diagnostic) -> bool {
    d.code.0.starts_with("limit.")
}

/// The first diagnostic of severity error of an `Err`.
fn first_error(o: &Outcome<String>) -> Option<&Diagnostic> {
    o.as_ref()
        .err()
        .and_then(|d| d.iter().find(|d| d.severity == Severity::Error))
}

fuzz_target!(|data: &[u8]| {
    assert_eq!(
        Limits::DEPTH_CEILING,
        Limits::default().max_depth,
        "the oracle needs the default max_depth at the ceiling: cap max_depth in grap_limits_from"
    );
    let Some((limits, rest)) = grap_limits_from(data) else {
        return;
    };
    let Some(input) = GrapInput::decode(rest) else {
        return;
    };
    let narrow_opts = Options {
        limits: limits.clone(),
        ..Options::default()
    };
    if let Err(e) = input.check(&narrow_opts) {
        panic!("{limits:?}: {e}");
    }

    let default = Options::default();
    // Only a source under the default's `max_input_bytes` is bounded by it alone.
    if input.source.len() > default.limits.max_input_bytes as usize {
        return;
    }
    let (wide, narrow) = input.with_data(|data| {
        let render = |o: &Options| render_svg_with(input.source, data, &SvgOptions::default(), o);
        (render(&default), render(&narrow_opts))
    });
    match &narrow {
        Ok(svg) => {
            if wide.as_ref() != Ok(svg) {
                panic!("{limits:?}: Ok under the limits, but {wide:?} under the defaults");
            }
        }
        Err(diags) if !diags.iter().any(is_limit) => {
            if narrow != wide {
                panic!(
                    "{limits:?}: {narrow:?}, with no limit crossed, but {wide:?} under the defaults"
                );
            }
        }
        Err(_) => {
            let Some(first) = first_error(&narrow) else {
                panic!("{limits:?}: an Err with no error: {narrow:?}");
            };
            if !is_limit(first) && first_error(&wide).map(|d| d.code) != Some(first.code) {
                panic!(
                    "{limits:?}: first error {}, but {wide:?} under the defaults",
                    first.code.0
                );
            }
        }
    }
});

// As grap_pipeline's, after the header of limits, which is left alone.
libfuzzer_sys::fuzz_mutator!(|data: &mut [u8], size: usize, max_size: usize, seed: u32| {
    mutate_with(
        data,
        size,
        max_size,
        seed,
        LIMITS_BYTES,
        mend_grap_bad_chars,
    )
});

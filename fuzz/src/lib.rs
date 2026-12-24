//! What the fuzz targets share: the invariant checkers of grap-svg's property tests,
//! included by `#[path]` so that a property test and a fuzz target cannot disagree
//! about what "correct" means, the decoding of each target's input ([`grap`]), the
//! fake `math` hook ([`hook`]) and the scenes built by `arbitrary` ([`scene`]).
//!
//! `fuzz/README.md` gives each target's input format; `fuzz/seed.py` writes seeds in
//! the same formats.

#[path = "../../grap-svg/tests/common/invariants.rs"]
pub mod invariants;

pub mod grap;
pub mod hook;
pub mod scene;

use grap_svg::Limits;

/// Counts the inputs a target runs and those that pass `ok`, and prints the share to
/// standard error at every power of two from 1,024 inputs, when `GRAP_FUZZ_STATS` is
/// set. So a run can show how many of its inputs reach a successful render, at no cost when it is not asked for: `ok` is called only then.
pub fn tally(ok: impl FnOnce() -> bool) {
    use std::sync::OnceLock;
    use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
    static ON: OnceLock<bool> = OnceLock::new();
    static RUN: AtomicU64 = AtomicU64::new(0);
    static OK: AtomicU64 = AtomicU64::new(0);
    if !*ON.get_or_init(|| std::env::var_os("GRAP_FUZZ_STATS").is_some()) {
        return;
    }
    let ok = if ok() {
        OK.fetch_add(1, Relaxed) + 1
    } else {
        OK.load(Relaxed)
    };
    let run = RUN.fetch_add(1, Relaxed) + 1;
    if run >= 1024 && run.is_power_of_two() {
        eprintln!(
            "grap-fuzz stats: {ok} of {run} inputs pass ({:.1}%)",
            100.0 * ok as f64 / run as f64
        );
    }
}

/// What stands in for each byte of an invalid UTF-8 sequence when [`repair_utf8`]
/// mends it: characters of the notation, so that a mended input still lexes, chosen by
/// the byte so that the mutator's choice still matters.
pub(crate) const MENDS: &[u8] = b"abxyz0123+-=*/^_()[]{},. ";

/// Mends `data[..size]` for a target that wants UTF-8 after a header of `header`
/// bytes, which it leaves alone: each byte of an invalid sequence is replaced by a
/// character of the notation, one byte for one, and the whole is cut to `max_size` on
/// a char boundary. Returns the new size. A custom mutator calls it after libFuzzer's
/// own mutation, so that no input is lost to a target's early return for bad UTF-8.
pub fn repair_utf8(data: &mut [u8], size: usize, max_size: usize, header: usize) -> usize {
    let size = size.min(data.len());
    let head = header.min(size);
    let mut out = Vec::with_capacity(size - head);
    let mut rest = &data[head..size];
    while !rest.is_empty() {
        match core::str::from_utf8(rest) {
            Ok(_) => {
                out.extend_from_slice(rest);
                break;
            }
            Err(e) => {
                let good = e.valid_up_to();
                let bad = e.error_len().unwrap_or(rest.len() - good);
                out.extend_from_slice(&rest[..good]);
                out.extend(
                    rest[good..good + bad]
                        .iter()
                        .map(|b| MENDS[*b as usize % MENDS.len()]),
                );
                rest = &rest[good + bad..];
            }
        }
    }
    let room = max_size.min(data.len()).saturating_sub(head);
    let mut cut = out.len().min(room);
    while cut > 0 && cut < out.len() && (out[cut] & 0xC0) == 0x80 {
        cut -= 1;
    }
    data[head..head + cut].copy_from_slice(&out[..cut]);
    head + cut
}

/// The custom mutator of a target whose input is UTF-8 after `header` bytes:
/// libFuzzer's own mutation, then [`repair_utf8`], and on three mutations in four (by
/// `seed`) `mend` too, so that most inputs get past the lexer while some still bring it
/// a bad character. `mend` is given the data, the size and the header, and returns the
/// new size, never larger.
///
/// A custom mutator turns off libFuzzer's `-len_control`, which lets inputs grow only
/// slowly, and then inputs soon reach `-max_len` (4096 by default), and a long mutated
/// input is seldom a program that runs. So most mutations may grow an input by at most
/// a quarter, and to 256 bytes at least. One in sixteen (by other bits of `seed`) may
/// grow it to `max_size`, so that long inputs are still tried.
pub fn mutate_with(
    data: &mut [u8],
    size: usize,
    max_size: usize,
    seed: u32,
    header: usize,
    mend: fn(&mut [u8], usize, usize) -> usize,
) -> usize {
    let grown = if (seed >> 2).is_multiple_of(16) {
        max_size
    } else {
        size.max(256).saturating_add(size / 4).min(max_size)
    };
    let size = libfuzzer_sys::fuzzer_mutate(data, size, grown);
    let size = repair_utf8(data, size, max_size, header);
    if seed.is_multiple_of(4) {
        size
    } else {
        mend(data, size, header)
    }
}

/// How many bytes [`limits_from`] reads.
pub const LIMITS_BYTES: usize = 24;

/// A `Limits` from the first [`LIMITS_BYTES`] of `data`, six little-endian `u32`s
/// drawn by `arbitrary`: `max_tokens`, `max_depth`, `max_steps`, `max_items`,
/// `max_output_bytes`, `max_input_bytes`, in that order. `max_depth` and
/// `max_input_bytes` take any `u32`, `u32::MAX` included. `max_tokens`, `max_items` and
/// `max_output_bytes` are taken modulo one more than their default, so that they never
/// exceed it: a caller who allows four billion tokens may be given four billion, and a
/// definition that doubles at each level would fill any memory. `max_steps` is the `u32` widened
/// ([`grap::grap_limits_from`] bounds it). `None` if `data` is shorter.
pub fn limits_from(data: &[u8]) -> Option<(Limits, &[u8])> {
    if data.len() < LIMITS_BYTES {
        return None;
    }
    let (head, rest) = data.split_at(LIMITS_BYTES);
    let mut u = arbitrary::Unstructured::new(head);
    let mut next = || u.arbitrary::<u32>().unwrap_or(0);
    let d = Limits::default();
    let at_most = |v: u32, max: u32| v % (max + 1);
    let limits = Limits {
        max_tokens: at_most(next(), d.max_tokens),
        max_depth: next(),
        max_steps: u64::from(next()),
        max_items: at_most(next(), d.max_items),
        max_output_bytes: at_most(next(), d.max_output_bytes),
        max_input_bytes: next(),
    };
    Some((limits, rest))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn limits_are_little_endian_and_bounded() {
        let mut data = Vec::new();
        for v in [7u32, u32::MAX, 5, u32::MAX, 100, u32::MAX] {
            data.extend(v.to_le_bytes());
        }
        data.extend(b"rest");
        let (l, rest) = limits_from(&data).unwrap();
        assert_eq!(rest, b"rest");
        let d = Limits::default();
        assert_eq!((l.max_tokens, l.max_depth, l.max_steps), (7, u32::MAX, 5));
        assert_eq!(l.max_items, u32::MAX % (d.max_items + 1));
        assert_eq!((l.max_output_bytes, l.max_input_bytes), (100, u32::MAX));
        assert!(limits_from(&data[..23]).is_none());
    }

    #[test]
    fn repair_keeps_the_header_and_mends_the_rest() {
        let mut data = *b"\xff\xffa\xce\xb1\xffb\xce";
        let n = repair_utf8(&mut data, 8, 8, 1);
        let body = core::str::from_utf8(&data[1..n]).unwrap();
        assert_eq!(data[0], 0xff);
        assert_eq!(body.chars().count(), 6, "{body:?}");
        assert!(body.starts_with(|c: char| MENDS.contains(&(c as u8))));
        assert!(body.contains("a\u{3b1}"));
        // Cut on a char boundary: `α` does not fit in 3 bytes after the header.
        let mut data = *b"\x00a\xce\xb1";
        assert_eq!(repair_utf8(&mut data, 4, 3, 1), 2);
        let mut data = *b"\x00a\xce\xb1";
        assert_eq!(repair_utf8(&mut data, 4, 4, 1), 4);
        // A header longer than the input is kept as it is.
        let mut data = [0xffu8; 3];
        assert_eq!(repair_utf8(&mut data, 3, 3, 24), 3);
    }
}

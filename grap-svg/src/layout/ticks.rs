//! Nice tick positions and their labels.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use figure_base::format::{Arg, FormatError, sprintf};
use figure_base::math;

/// The most ticks either function returns.
const MAX_TICKS: usize = 64;
/// The smallest and largest power of ten that the step search and the decades use.
const MIN_EXP: i32 = -323;
const MAX_EXP: i32 = 308;

/// `10^n` as `str::parse` reads `"1e{n}"`: correctly rounded, and the same on every
/// platform. `None` where that is zero or infinite.
fn pow10(n: i32) -> Option<f64> {
    let p: f64 = format!("1e{n}").parse().ok()?;
    (p != 0.0 && p.is_finite()).then_some(p)
}

/// The value `mult * 10^n` for a whole `mult`: `mult * 10^n` for `n >= 0`, and
/// `mult / 10^(-n)` below, so that `6 / 10` is the correctly rounded `0.6`. Where
/// `10^(-n)` itself overflows (`n < -308`) it multiplies by `10^n` instead. `None` if
/// the result is not finite. Zero is always `+0.0`.
fn scaled(mult: f64, n: i32) -> Option<f64> {
    let v = if n >= 0 {
        mult * pow10(n)?
    } else {
        match pow10(-n) {
            Some(d) => mult / d,
            None => mult * pow10(n)?,
        }
    };
    v.is_finite().then_some(v + 0.0)
}

/// Ticks for `lo < hi` on a linear axis, at most 64 and at most about 6 intervals apart.
///
/// The step is the smallest `m * 10^n` (`m` in 1, 2, 5) with `(hi - lo) / step <= 6`.
/// The ticks are the multiples of it within `[lo, hi]`. The result is empty when the
/// span overflows, is below the smallest step, or no step is large enough.
pub(crate) fn linear_ticks(lo: f64, hi: f64) -> Vec<f64> {
    linear_ticks_within(lo, hi, 6.0)
}

/// [`linear_ticks`] with at most `max` intervals in place of 6.
pub(crate) fn linear_ticks_within(lo: f64, hi: f64, max: f64) -> Vec<f64> {
    let span = hi - lo;
    if !span.is_finite() || span <= 0.0 {
        return Vec::new();
    }
    for n in MIN_EXP..=MAX_EXP {
        let Some(p) = pow10(n) else { continue };
        for m in [1.0, 2.0, 5.0] {
            let step = m * p;
            if step == 0.0 || !step.is_finite() {
                continue;
            }
            if n == MIN_EXP && m == 1.0 && span < step {
                return Vec::new();
            }
            let count = span / step;
            // An infinite count is too many steps, so the search goes on.
            if count <= max {
                return ticks_at(lo, hi, step, m, n);
            }
        }
    }
    Vec::new()
}

/// The multiples of `m * 10^n` in `[lo, hi]`. The index range is widened by one each
/// way to absorb rounding in `lo / step`, and the range test drops what falls outside.
fn ticks_at(lo: f64, hi: f64, step: f64, m: f64, n: i32) -> Vec<f64> {
    let first = math::ceil(lo / step) - 1.0;
    let last = math::floor(hi / step) + 1.0;
    let mut out: Vec<f64> = Vec::new();
    if !first.is_finite() || !last.is_finite() {
        return out;
    }
    let count = ((last - first).max(0.0)).min(MAX_TICKS as f64 + 2.0) as usize;
    for i in 0..=count {
        // An index past 2^53 may not advance; the strict test below drops repeats.
        let k = first + i as f64;
        let Some(v) = scaled(k * m, n) else { continue };
        if v < lo || v > hi {
            continue;
        }
        if out.last().is_some_and(|&last| v <= last) {
            continue;
        }
        if out.len() == MAX_TICKS {
            break;
        }
        out.push(v);
    }
    out
}

/// Ticks for `0 < lo < hi` on a log axis.
///
/// With 3 or more decades (`10^k` within the range), the decades, thinned to every
/// d-th (`k` divisible by `d`, the smallest of 1, 2, 5, 10, 20, 50, 100 that leaves at
/// most 7). Otherwise `m * 10^k` for `m` in 1, 2, 5, if that gives 2 or more. Otherwise
/// the linear ticks.
pub(crate) fn log_ticks(lo: f64, hi: f64) -> Vec<f64> {
    if !(lo > 0.0 && lo < hi && hi.is_finite()) {
        return Vec::new();
    }
    let mut decades: Vec<(i32, f64)> = Vec::new();
    for k in MIN_EXP..=MAX_EXP {
        if let Some(p) = pow10(k)
            && p >= lo
            && p <= hi
        {
            decades.push((k, p));
        }
    }
    if decades.len() >= 3 {
        for d in [1, 2, 5, 10, 20, 50, 100] {
            let kept: Vec<f64> = decades
                .iter()
                .filter(|(k, _)| k % d == 0)
                .map(|&(_, p)| p)
                .collect();
            if kept.len() <= 7 {
                return kept;
            }
        }
        // Not reachable: 632 decades thinned by 100 leave at most 7.
        return decades.iter().map(|&(_, p)| p).take(7).collect();
    }
    let mut out = Vec::new();
    for k in MIN_EXP..=MAX_EXP {
        for m in [1.0, 2.0, 5.0] {
            if let Some(v) = scaled(m, k)
                && v >= lo
                && v <= hi
            {
                out.push(v);
            }
        }
    }
    if out.len() >= 2 {
        return out;
    }
    linear_ticks(lo, hi)
}

/// A tick's text under `format` (`%g` by default). A value that prints as zero never
/// prints with a `-`: `-0.04` under `%.1f` is `0.0`, not `-0.0`.
pub(crate) fn tick_label(format: &str, v: f64) -> Result<String, FormatError> {
    let text = sprintf(format, &[Arg::Num(v)])?;
    if v.is_sign_negative() {
        let zero = sprintf(format, &[Arg::Num(0.0)])?;
        if sprintf(format, &[Arg::Num(v.abs())])? == zero {
            return Ok(zero);
        }
    }
    Ok(text)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bits(v: &[f64]) -> Vec<u64> {
        v.iter().map(|x| x.to_bits()).collect()
    }

    #[test]
    fn linear_basic() {
        assert_eq!(
            bits(&linear_ticks(-0.7, 10.7)),
            bits(&[0.0, 2.0, 4.0, 6.0, 8.0, 10.0])
        );
        assert_eq!(
            bits(&linear_ticks(0.0, 1.0)),
            bits(&[0.0, 0.2, 0.4, 0.6, 0.8, 1.0])
        );
        assert_eq!(
            bits(&linear_ticks(-1.0, 1.0)),
            bits(&[-1.0, -0.5, 0.0, 0.5, 1.0])
        );
    }

    #[test]
    fn linear_extremes() {
        let t = linear_ticks(1e15, 1e15 + 2.0);
        assert!(!t.is_empty() && t.len() <= 7);
        assert!(t.iter().all(|&v| (1e15..=1e15 + 2.0).contains(&v)));
        assert_eq!(
            bits(&linear_ticks(-1e300, 1e300)),
            bits(&[-1e300, -5e299, 0.0, 5e299, 1e300])
        );
        let t = linear_ticks(1e-300, 1.1e-300);
        assert!(!t.is_empty() && t.iter().all(|v| v.is_finite()));
        assert!(linear_ticks(-1.7e308, 1.7e308).is_empty());
        // Subnormal: the step is below 1e-308, whose reciprocal overflows, so `scaled`
        // multiplies by `10^n` instead of dividing.
        assert_eq!(pow10(322), None);
        assert_eq!(scaled(3.0, -322), Some(3.0 * 1e-322));
        let want: Vec<f64> = (1..=5).map(|k| f64::from(k) * 1e-322).collect();
        assert_eq!(bits(&linear_ticks(1e-322, 5e-322)), bits(&want));
    }

    #[test]
    fn log_decades() {
        assert_eq!(log_ticks(1.0, 1e6).len(), 7);
        assert_eq!(bits(&log_ticks(1.0, 1e9)), bits(&[1.0, 1e2, 1e4, 1e6, 1e8]));
        assert_eq!(
            bits(&log_ticks(1.0, 50.0)),
            bits(&[1.0, 2.0, 5.0, 10.0, 20.0, 50.0])
        );
        assert_eq!(log_ticks(2.0, 3.0), linear_ticks(2.0, 3.0));
    }

    #[test]
    fn labels() {
        assert_eq!(tick_label("%g", -0.0).unwrap(), "0");
        assert_eq!(tick_label("%.1f", -0.04).unwrap(), "0.0");
        assert_eq!(tick_label("%.0f", -0.4).unwrap(), "0");
        assert_eq!(tick_label("%g", -2.0).unwrap(), "-2");
        assert_eq!(tick_label("%g", 1e6).unwrap(), "1e+06");
        assert!(tick_label("nope", 1.0).is_err());
    }
}

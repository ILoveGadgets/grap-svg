//! Axis ranges from data.

use figure_base::math;

/// The range an axis takes from its data, when `coord` does not set it.
///
/// A single value (`min == max`) gives `(v - d, v + d)` with `d = max(|v| / 10, 1)` on a
/// linear axis, and `(v / 10, v * 10)` on a log axis. Otherwise a 7% margin goes on each
/// side, as in Faber's grap: `(min - 0.07 * r, max + 0.07 * r)` for `r = max - min`, or
/// `(min / f, max * f)` for `f = (max / min)^0.07` on a log axis. The result is `None`
/// when any end is not finite, or, on a log axis, when the lower end underflows to 0
/// (the caller reports `grap.range-overflow`).
pub(crate) fn auto_range(min: f64, max: f64, log: bool) -> Option<(f64, f64)> {
    let (lo, hi) = if min == max {
        if log {
            (min / 10.0, min * 10.0)
        } else {
            let d = (min.abs() / 10.0).max(1.0);
            (min - d, min + d)
        }
    } else if log {
        let f = math::pow(max / min, 0.07);
        (min / f, max * f)
    } else {
        let r = max - min;
        (min - 0.07 * r, max + 0.07 * r)
    };
    (lo.is_finite() && hi.is_finite() && (!log || lo > 0.0)).then_some((lo, hi))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn single_values() {
        assert_eq!(auto_range(5.0, 5.0, false), Some((4.0, 6.0)));
        assert_eq!(auto_range(50.0, 50.0, false), Some((45.0, 55.0)));
        assert_eq!(auto_range(0.0, 0.0, false), Some((-1.0, 1.0)));
        assert_eq!(auto_range(100.0, 100.0, true), Some((10.0, 1000.0)));
    }

    #[test]
    fn margin_is_exact() {
        let (lo, hi) = auto_range(0.0, 10.0, false).unwrap();
        assert_eq!(lo.to_bits(), (0.0 - 0.07 * 10.0f64).to_bits());
        assert_eq!(hi.to_bits(), (10.0 + 0.07 * 10.0f64).to_bits());
    }

    #[test]
    fn log_margin() {
        let (lo, hi) = auto_range(1.0, 100.0, true).unwrap();
        assert!(lo < 1.0 && lo > 0.0 && hi > 100.0);
    }

    #[test]
    fn overflow_is_none() {
        assert_eq!(auto_range(-1.7e308, 1.7e308, false), None);
    }

    #[test]
    fn log_underflow_is_none() {
        // The smallest subnormal over 10, and over a margin factor above 1, is 0.
        assert_eq!(auto_range(5e-324, 5e-324, true), None);
        assert_eq!(auto_range(5e-324, 1.0, true), None);
        assert!(auto_range(1e-300, 1e-300, true).is_some());
    }
}

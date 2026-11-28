//! Choose a supported same-resolution rate for the Android window preference.

const PREFERRED: f32 = 120.0;
const NOMINAL_TOLERANCE: f32 = 0.5;

pub(crate) fn choose(rates: &[f32]) -> Option<f32> {
    let available = rates
        .iter()
        .copied()
        .filter(|rate| rate.is_finite() && *rate > 60.0);
    // Preserve the proven 120 Hz mode when available, including fractional variants.
    available
        .clone()
        .filter(|rate| (rate - PREFERRED).abs() <= NOMINAL_TOLERANCE)
        .min_by(|a, b| {
            (a - PREFERRED)
                .abs()
                .total_cmp(&(b - PREFERRED).abs())
                .then_with(|| a.total_cmp(b))
        })
        .or_else(|| {
            available
                .clone()
                .filter(|rate| *rate < PREFERRED)
                .max_by(f32::total_cmp)
        })
        .or_else(|| available.min_by(f32::total_cmp))
}

#[cfg(test)]
mod tests {
    use super::choose;

    #[test]
    fn prefers_nominal_120_over_144() {
        assert_eq!(choose(&[60.0, 90.0, 119.88, 120.0, 144.0]), Some(120.0));
        assert_eq!(choose(&[60.0, 90.0, 119.88, 144.0]), Some(119.88));
    }

    #[test]
    fn selects_the_fastest_lower_high_refresh_rate() {
        assert_eq!(choose(&[144.0, 60.0, 90.0, 100.0]), Some(100.0));
        assert_eq!(choose(&[60.0, 90.0, 144.0]), Some(90.0));
    }

    #[test]
    fn uses_the_lowest_higher_rate_if_no_other_high_refresh_rate_exists() {
        assert_eq!(choose(&[165.0, 144.0, 60.0]), Some(144.0));
    }

    #[test]
    fn leaves_the_system_default_without_a_valid_high_refresh_rate() {
        assert_eq!(choose(&[f32::INFINITY, f32::NAN, 60.0, 59.94]), None);
        assert_eq!(choose(&[]), None);
    }
}

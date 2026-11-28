//! Choose a supported refresh rate without changing resolution or switch strategy.

pub(crate) fn choose(rates: &[f32], test_target: Option<f32>) -> Option<f32> {
    let available = rates
        .iter()
        .copied()
        .filter(|rate| rate.is_finite() && *rate > 60.0);
    match test_target {
        None => available.max_by(f32::total_cmp),
        Some(target) => available
            // Reported nominal rates can be fractional, for example 119.88 Hz.
            .filter(|rate| (rate - target).abs() <= 0.5)
            .min_by(|a, b| {
                (a - target)
                    .abs()
                    .total_cmp(&(b - target).abs())
                    .then_with(|| a.total_cmp(b))
            }),
    }
}

#[cfg(test)]
mod tests {
    use super::choose;

    #[test]
    fn default_requests_fastest_high_refresh_mode() {
        assert_eq!(
            choose(&[90.0, 60.0, 144.0, 120.0, f32::INFINITY, f32::NAN], None),
            Some(144.0)
        );
        assert_eq!(choose(&[60.0, 59.94], None), None);
    }

    #[test]
    fn comparison_requests_120_even_when_144_is_available() {
        assert_eq!(
            choose(&[60.0, 90.0, 119.88, 120.0, 144.0], Some(120.0)),
            Some(120.0)
        );
        assert_eq!(choose(&[90.0, 119.88, 144.0], Some(120.0)), Some(119.88));
    }

    #[test]
    fn comparison_does_not_fall_back_to_another_nominal_rate() {
        assert_eq!(choose(&[60.0, 90.0, 121.0, 144.0], Some(120.0)), None);
    }
}

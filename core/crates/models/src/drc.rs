//! DRC curve transform carried by the equalizer writes of some models.
//!
//! The A3944, A3948 and A3959 writes repeat the requested curve as a
//! DRC-adjusted copy. The coefficients, the order of the arithmetic and the
//! reset of the invisible bands follow the legacy
//! `lib/src/devices/soundcore/common/structures/volume_adjustments.rs::apply_drc`.

use crate::{EQUALIZER_BANDS, EQUALIZER_MAX_GAIN, EQUALIZER_MIN_GAIN};

const SMALLER_COEFFICIENT: f64 = 0.85;
const LARGER_COEFFICIENT: f64 = 0.95;

const BAND_COEFFICIENTS: [[f64; 8]; 8] = [
    [
        1.26,
        -0.71 * SMALLER_COEFFICIENT,
        0.177,
        -0.0494,
        0.0345,
        -0.0197,
        0.0075,
        -0.00217,
    ],
    [
        -0.71 * SMALLER_COEFFICIENT,
        1.73 * LARGER_COEFFICIENT,
        0.0, // subtraction
        0.204,
        -0.068,
        0.045,
        -0.0235,
        0.0075,
    ],
    [
        0.177,
        -0.81 * SMALLER_COEFFICIENT,
        1.73 * LARGER_COEFFICIENT,
        -0.81 * SMALLER_COEFFICIENT,
        0.208,
        -0.07,
        0.045,
        -0.0197,
    ],
    [
        -0.0494,
        0.204,
        0.0, // subtraction
        1.73 * LARGER_COEFFICIENT,
        -0.82 * SMALLER_COEFFICIENT,
        0.208,
        -0.068,
        0.0345,
    ],
    [
        0.0345,
        -0.068,
        0.208,
        -0.82 * SMALLER_COEFFICIENT,
        1.73 * LARGER_COEFFICIENT,
        0.0, // subtraction
        0.204,
        -0.0494,
    ],
    [
        -0.0197,
        0.045,
        -0.07,
        0.208,
        -0.81 * SMALLER_COEFFICIENT,
        1.73 * LARGER_COEFFICIENT,
        -0.81 * SMALLER_COEFFICIENT,
        0.177,
    ],
    [
        0.0075,
        -0.0235,
        0.045,
        -0.068,
        0.204,
        0.0, // subtraction
        1.83 * LARGER_COEFFICIENT,
        -0.71 * SMALLER_COEFFICIENT,
    ],
    [
        -0.00217,
        0.0075,
        -0.0197,
        0.0345,
        -0.0494,
        0.177,
        -0.71 * SMALLER_COEFFICIENT,
        1.5,
    ],
];

/// The default tenths-of-a-decibel values the legacy transform keeps for the
/// two invisible bands.
const INVISIBLE_BANDS: [i16; 2] = [0, EQUALIZER_MIN_GAIN];

/// The number of active bands the shared DRC matrix transforms.
pub const ACTIVE_BAND_COUNT: usize = 8;

/// Runs the shared coefficient matrix over the first eight requested bands.
///
/// The result is the unrounded accumulated value of each band in decibels.
/// Rounding, clamping, result width and hidden-band defaults stay explicit at
/// the call sites because they differ between implementations.
pub fn active_band_totals<const N: usize>(gains: &[i16; N]) -> [f64; ACTIVE_BAND_COUNT] {
    const {
        assert!(N >= ACTIVE_BAND_COUNT);
    }
    // The legacy curve keeps one fractional digit, so its integers are tenths
    // of a decibel and the matrix expects decibels.
    let adjustments: [f64; ACTIVE_BAND_COUNT] =
        std::array::from_fn(|index| f64::from(gains[index]) / 10.0);
    let lows_subtraction = adjustments[2] * 0.81 * SMALLER_COEFFICIENT;
    let highs_subtraction = adjustments[5] * 0.81 * SMALLER_COEFFICIENT;

    std::array::from_fn(|band| {
        let coefficients = BAND_COEFFICIENTS[band];
        adjustments
            .iter()
            .enumerate()
            .fold(0.0, |accumulated, (index, adjustment)| {
                // The legacy transform replaces two coefficients with the
                // subtracted low/high band values.
                if (band == 1 || band == 3) && index == 2 {
                    accumulated - lows_subtraction
                } else if (band == 4 || band == 6) && index == 5 {
                    accumulated - highs_subtraction
                } else {
                    accumulated + adjustment * coefficients[index]
                }
            })
    })
}

/// Rounds the eight accumulated bands through the legacy divide-then-scale step.
///
/// The result is still in tenths of a decibel and is not clamped. Seven
/// implementations use this step; A3949 rounds its accumulator directly and
/// must keep doing so.
pub fn legacy_rounded_tenths(totals: [f64; ACTIVE_BAND_COUNT]) -> [i16; ACTIVE_BAND_COUNT] {
    totals.map(|value| ((value / 10.0) * 10.0).round() as i16)
}

/// Applies the legacy DRC transform to one curve.
pub fn apply_drc(gains: [i16; EQUALIZER_BANDS]) -> [i16; EQUALIZER_BANDS] {
    let mut transformed = [0_i16; EQUALIZER_BANDS];
    transformed[..ACTIVE_BAND_COUNT]
        .copy_from_slice(&legacy_rounded_tenths(active_band_totals(&gains)));
    transformed[ACTIVE_BAND_COUNT..].copy_from_slice(&INVISIBLE_BANDS);
    transformed.map(|gain| gain.clamp(EQUALIZER_MIN_GAIN, EQUALIZER_MAX_GAIN))
}
#[cfg(test)]
mod tests {
    use super::*;

    /// The shared rounding vector in tenths of a decibel.
    const ROUNDING_VECTOR: [i16; EQUALIZER_BANDS] = [56, -50, -33, 37, -112, -4, 126, -14, 0, -120];
    /// Independent expectations of the divide-then-scale rounding step.
    const ROUNDED_VECTOR: [i16; EQUALIZER_BANDS] = [9, -8, -5, 14, -18, -1, 21, -9, 0, -120];

    #[test]
    fn rounding_vector_uses_the_divide_then_scale_step() {
        // Band 6 accumulates to 20.499999999999996. Dividing by ten and
        // multiplying by ten turns it into 20.5, which rounds to 21. A direct
        // round would give 20; this records arithmetic, not a device fault.
        let rounded = apply_drc(ROUNDING_VECTOR);
        assert_eq!(rounded, ROUNDED_VECTOR);
        assert_eq!(rounded[6], 21);
    }

    #[test]
    fn zero_curve_keeps_the_two_invisible_band_defaults() {
        assert_eq!(
            apply_drc([0; EQUALIZER_BANDS]),
            [0, 0, 0, 0, 0, 0, 0, 0, 0, -120]
        );
    }

    #[test]
    fn shared_range_bounds_are_preserved() {
        assert_eq!(
            apply_drc([EQUALIZER_MIN_GAIN; EQUALIZER_BANDS]),
            [-10, -6, -7, -7, -7, -7, -7, -13, 0, -120]
        );
        assert_eq!(
            apply_drc([EQUALIZER_MAX_GAIN; EQUALIZER_BANDS]),
            [11, 7, 8, 8, 8, 8, 8, 14, 0, -120]
        );
    }

    #[test]
    fn invisible_band_inputs_are_replaced_with_the_defaults() {
        let mut curve = ROUNDING_VECTOR;
        curve[8] = 100;
        curve[9] = 100;
        assert_eq!(apply_drc(curve), ROUNDED_VECTOR);
    }

    #[test]
    fn shared_totals_keep_both_recorded_roundings() {
        let totals = active_band_totals(&ROUNDING_VECTOR);
        assert_eq!(
            legacy_rounded_tenths(totals),
            [9, -8, -5, 14, -18, -1, 21, -9]
        );
        assert_eq!(
            totals.map(|value| value.round() as i16),
            [9, -8, -5, 14, -18, -1, 20, -9]
        );
    }

    #[test]
    fn results_are_clamped_to_the_shared_range() {
        assert_eq!(
            apply_drc([i16::MAX; EQUALIZER_BANDS]),
            [134, 134, 134, 134, 134, 134, 134, 134, 0, -120]
        );
        assert_eq!(
            apply_drc([i16::MIN; EQUALIZER_BANDS]),
            [-120, -120, -120, -120, -120, -120, -120, -120, 0, -120]
        );
    }
}

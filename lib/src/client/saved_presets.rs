//! Conversions of persisted 1.x equalizer profiles and quick presets into measured write values.
//!
//! Both clients keep their equalizer profiles and quick presets in the shared versioned
//! [`openscl4_profiles`] store with the OpenSCL4 1.x field spelling: `ambientSoundMode`,
//! `manualNoiseCanceling`, `manualTransparency` and `volumeAdjustments`. The custom-curve marker, the
//! sound-mode scale, the writable strength range and the shared band count are one contract, so the
//! conversion back into a session write lives here instead of being reimplemented by each client. The
//! platform clients still own where the persisted data comes from and how they project the rest.

use openscl4_models::{EQUALIZER_BANDS, EqualizerSetting, SoundMode};

use super::sound_mode::{ambient_mode, scale_position};

/// The 1.x marker for a user-defined equalizer curve.
///
/// The value lives once in the modular core ([`openscl4_models::LEGACY_CUSTOM_PRESET_ID`]); this alias
/// only names it for the saved-preset conversions, so the lib does not spell the marker literal. The
/// measured write carries it in front of the shared bands; it is only used to build the write of a custom
/// curve, not for availability, which the session decides.
pub use openscl4_models::LEGACY_CUSTOM_PRESET_ID as LEGACY_CUSTOM_EQUALIZER_PRESET_ID;

/// The session write of a saved 1.x equalizer curve.
///
/// The shared curve always carries [`EQUALIZER_BANDS`] bands: a shorter saved curve is padded with flat
/// bands and a longer one keeps its leading bands, exactly as the 1.x client normalized a stored curve. The
/// gain values are written as saved; the wire range stays the session's own admission rule, which refuses an
/// out-of-range curve before a frame instead of the client silently changing the stored value.
pub fn saved_curve(gains: &[i16]) -> EqualizerSetting {
    let mut volume_adjustments = [0; EQUALIZER_BANDS];
    for (band, gain) in volume_adjustments.iter_mut().zip(gains) {
        *band = *gain;
    }
    EqualizerSetting {
        preset_id: LEGACY_CUSTOM_EQUALIZER_PRESET_ID,
        volume_adjustments,
    }
}

/// The core sound mode a stored 1.x name stands for.
///
/// 1.x stored the enum variant name (`NoiseCanceling`); older captures may hold a lower-case or padded
/// variant, so the comparison ignores case and surrounding whitespace. Any other value is not a mode this
/// client can write.
pub fn stored_mode(name: &str) -> Option<SoundMode> {
    let name = name.trim();
    if name.eq_ignore_ascii_case(ambient_mode::NORMAL) {
        Some(SoundMode::Normal)
    } else if name.eq_ignore_ascii_case(ambient_mode::NOISE_CANCELING) {
        Some(SoundMode::NoiseCanceling)
    } else if name.eq_ignore_ascii_case(ambient_mode::TRANSPARENCY) {
        Some(SoundMode::Transparency)
    } else if name.eq_ignore_ascii_case(ambient_mode::AIRPLANE) {
        Some(SoundMode::AirplaneMode)
    } else {
        None
    }
}

/// The stored 1.x name of a core sound mode.
///
/// The airplane mode has no stored name a selectable preset may write: the shared scale does not show it.
pub fn stored_mode_name(mode: SoundMode) -> Option<&'static str> {
    match mode {
        SoundMode::Normal => Some(ambient_mode::NORMAL),
        SoundMode::NoiseCanceling => Some(ambient_mode::NOISE_CANCELING),
        SoundMode::Transparency => Some(ambient_mode::TRANSPARENCY),
        SoundMode::AirplaneMode => None,
    }
}

/// The measured scale position of a stored mode and its manual strength.
///
/// The strength is stored user input, so it is clamped to the writable `1..=5` range here, in the client
/// layer; the shared scale keeps reading a measured device value exactly as measured. A mode the scale does
/// not show has no position.
pub fn stored_position(mode: SoundMode, strength: Option<i32>) -> Option<u8> {
    let position = scale_position(
        stored_mode_name(mode)?,
        strength.map(|strength| strength.clamp(1, 5)),
    )?;
    u8::try_from(position).ok()
}

#[cfg(test)]
mod tests {
    use openscl4_models::EQUALIZER_BANDS;

    use super::*;
    use crate::client::sound_mode::scale_mode;

    #[test]
    fn a_saved_curve_is_padded_or_cut_to_the_shared_bands() {
        let mut expected = [0; EQUALIZER_BANDS];
        expected[0] = -120;
        expected[1] = 30;
        let curve = saved_curve(&[-120, 30]);
        assert_eq!(curve.volume_adjustments, expected);
        assert_eq!(curve.preset_id, LEGACY_CUSTOM_EQUALIZER_PRESET_ID);

        let gains = [60; EQUALIZER_BANDS + 4];
        let curve = saved_curve(&gains);
        assert_eq!(curve.volume_adjustments.len(), EQUALIZER_BANDS);
        assert_eq!(curve.volume_adjustments, [60; EQUALIZER_BANDS]);
    }

    #[test]
    fn a_saved_curve_carries_the_core_custom_preset_marker() {
        use openscl4_models::LEGACY_CUSTOM_PRESET_ID;

        assert_eq!(LEGACY_CUSTOM_EQUALIZER_PRESET_ID, LEGACY_CUSTOM_PRESET_ID);
        assert_eq!(saved_curve(&[60, -30]).preset_id, LEGACY_CUSTOM_PRESET_ID);
    }

    #[test]
    fn a_saved_gain_is_written_as_saved_for_the_session_to_check() {
        let curve = saved_curve(&[i16::MIN, i16::MAX]);
        assert_eq!(curve.volume_adjustments[0], i16::MIN);
        assert_eq!(curve.volume_adjustments[1], i16::MAX);
    }

    #[test]
    fn every_scale_position_round_trips_through_the_stored_mode_name() {
        for position in 1..=11 {
            let (name, strength) =
                scale_mode(position).expect("every position is on the shared scale");
            let mode = stored_mode(name).expect("the scale only names stored modes");
            assert_eq!(stored_mode_name(mode), Some(name));
            assert_eq!(
                stored_position(mode, strength),
                Some(u8::try_from(position).expect("the shared scale fits a byte"))
            );
        }
    }

    #[test]
    fn a_stored_mode_name_ignores_case_and_whitespace() {
        assert_eq!(
            stored_mode(" NoiseCanceling "),
            Some(SoundMode::NoiseCanceling)
        );
        assert_eq!(stored_mode("normal"), Some(SoundMode::Normal));
        assert_eq!(stored_mode("TRANSPARENCY"), Some(SoundMode::Transparency));
        assert_eq!(stored_mode("AirplaneMode"), Some(SoundMode::AirplaneMode));
        assert_eq!(stored_mode("SomethingElse"), None);
    }

    #[test]
    fn a_stored_strength_is_clamped_to_the_writable_range() {
        assert_eq!(
            stored_position(SoundMode::NoiseCanceling, Some(9)),
            Some(11)
        );
        assert_eq!(stored_position(SoundMode::NoiseCanceling, Some(0)), Some(7));
        assert_eq!(stored_position(SoundMode::Transparency, Some(0)), Some(5));
        assert_eq!(stored_position(SoundMode::Normal, Some(3)), Some(6));
        assert_eq!(stored_position(SoundMode::AirplaneMode, None), None);
    }
}

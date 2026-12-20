#![forbid(unsafe_code)]

//! Liberty Air 2 Pro (A3951) sound-mode sub-mode evidence.
//!
//! The state body is the derived 84-byte A3951 fixture from `core/data/`; no
//! physical capture exists. The expected `06 81` bodies come from the legacy
//! `SoundModesStateModifier` ordering and the A3951 registration in
//! `lib/src/devices/soundcore/a3951.rs`.

use openscl4_models::{
    A3951SoundModes, AmbientNoiseCancelingMode, DeviceState, ModelDriver, ModelError, SoundMode,
    TransparencyMode,
};
use openscl4_protocol::{Direction, FrameDecoder};

const A3951_STATE: &[u8] = include_bytes!("../../../data/a3951-state.bin");
const A3930_STATE: &[u8] = include_bytes!("../../../data/a3930-state.bin");

fn fixture_body(fixture: &[u8]) -> Vec<u8> {
    let mut decoder = FrameDecoder::default();
    decoder.push(fixture);
    let frame = decoder
        .next_frame()
        .expect("valid fixture")
        .expect("complete fixture");
    assert_eq!(frame.direction, Direction::Inbound);
    assert_eq!(frame.command, [0x01, 0x01]);
    frame.body.to_vec()
}

fn state_body() -> Vec<u8> {
    fixture_body(A3951_STATE)
}

fn state_with(block: [u8; 4]) -> DeviceState {
    let mut body = state_body();
    body[77..81].copy_from_slice(&block);
    ModelDriver::A3951
        .decode_state(&body)
        .expect("the derived A3951 state")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a3951_typed_submodes_distinguish_absent_custom_level_from_zero() {
        let state = ModelDriver::A3951
            .decode_state(&state_body())
            .expect("the derived A3951 state");
        assert_eq!(
            state.a3951_sound_modes(),
            Some(A3951SoundModes {
                ambient_sound_mode: SoundMode::Normal,
                noise_canceling_mode: AmbientNoiseCancelingMode::Transport,
                transparency_mode: TransparencyMode::VocalMode,
                custom_noise_canceling: Some(0),
            })
        );
        assert_eq!(state.ambient_custom_noise_canceling(), Some(0));

        let absent = state_with([2, 0, 1, u8::MAX]);
        assert_eq!(
            absent
                .a3951_sound_modes()
                .map(|modes| modes.custom_noise_canceling),
            Some(None),
            "0xFF is an absent custom level, never the real zero level"
        );
        assert_eq!(absent.ambient_custom_noise_canceling(), None);
        assert_eq!(
            state_with([2, 0, 1, 0]).ambient_custom_noise_canceling(),
            Some(0)
        );

        // Echoing the block while changing another field keeps the 0xFF marker.
        assert_eq!(
            absent.ambient_sound_mode_write(SoundMode::NoiseCanceling),
            Ok(vec![0, 0, 1, u8::MAX])
        );
        assert_eq!(
            absent.ambient_transparency_write_steps(TransparencyMode::FullyTransparent),
            Ok(vec![[2, 0, 0, u8::MAX]])
        );
    }

    #[test]
    fn a3951_registers_all_legacy_submodes_without_widening_neighbours() {
        let capabilities = ModelDriver::A3951.capabilities();
        assert!(capabilities.ambient_noise_canceling_mode_write);
        assert!(capabilities.ambient_transparency_mode_write);
        assert_eq!(
            ModelDriver::A3951.ambient_noise_canceling_modes(),
            &[
                AmbientNoiseCancelingMode::Transport,
                AmbientNoiseCancelingMode::Indoor,
                AmbientNoiseCancelingMode::Outdoor,
                AmbientNoiseCancelingMode::Custom,
            ],
            "the legacy AvailableSoundModes order, including the A3951-only Custom mode"
        );
        assert_eq!(
            ModelDriver::A3951.ambient_transparency_modes(),
            &[
                TransparencyMode::FullyTransparent,
                TransparencyMode::VocalMode,
            ]
        );
        assert!(
            ModelDriver::A3951
                .supports_ambient_noise_canceling_mode(AmbientNoiseCancelingMode::Custom)
        );
        assert!(ModelDriver::A3951.supports_ambient_transparency_mode(TransparencyMode::VocalMode));

        for model in [ModelDriver::A3909, ModelDriver::A3926, ModelDriver::A3930] {
            let capabilities = model.capabilities();
            assert!(
                !capabilities.ambient_noise_canceling_mode_write,
                "{model:?}"
            );
            assert!(!capabilities.ambient_transparency_mode_write, "{model:?}");
            assert!(
                model.ambient_noise_canceling_modes().is_empty(),
                "{model:?}"
            );
            assert!(model.ambient_transparency_modes().is_empty(), "{model:?}");
            let mut shared_layout_state = state_with([2, 0, 1, 3]);
            shared_layout_state.model = model;
            assert_eq!(
                shared_layout_state.a3951_sound_modes(),
                None,
                "{model:?} must not gain A3951 sub-mode capabilities from the shared layout"
            );
            assert_eq!(shared_layout_state.ambient_noise_canceling_mode(), None);
            assert_eq!(shared_layout_state.ambient_transparency_mode(), None);
        }
        let a3930 = ModelDriver::A3930
            .decode_state(&fixture_body(A3930_STATE))
            .expect("the derived A3930 state");
        assert_eq!(a3930.ambient_noise_canceling_mode(), None);
        assert_eq!(
            a3930.ambient_transparency_mode(),
            None,
            "the A3930 registration has no transparency sub-mode"
        );
        assert!(
            !ModelDriver::A3028
                .supports_ambient_noise_canceling_mode(AmbientNoiseCancelingMode::Custom),
            "Custom is selectable on A3951 only"
        );
    }

    #[test]
    fn a3951_matches_legacy_submode_transition_bodies_and_preserves_neighbours() {
        let normal = state_with([2, 0, 1, 0]);
        assert_eq!(
            normal.ambient_noise_canceling_write_steps(AmbientNoiseCancelingMode::Indoor),
            Ok(vec![[0, 0, 1, 0], [0, 2, 1, 0], [2, 2, 1, 0],]),
            "legacy temporary noise-canceling sequence restores Normal"
        );

        let transparency = state_with([1, 0, 1, 0]);
        assert_eq!(
            transparency.ambient_noise_canceling_write_steps(AmbientNoiseCancelingMode::Outdoor),
            Ok(vec![[0, 0, 1, 0], [0, 1, 1, 0], [1, 1, 1, 0],]),
            "legacy temporary noise-canceling sequence restores Transparency"
        );

        let noise_canceling = state_with([0, 0, 1, 0]);
        assert_eq!(
            noise_canceling.ambient_noise_canceling_write_steps(AmbientNoiseCancelingMode::Custom),
            Ok(vec![[0, 3, 1, 0]]),
            "already in NoiseCanceling, changing to Custom needs one body"
        );
        assert_eq!(
            noise_canceling
                .ambient_noise_canceling_write_steps(AmbientNoiseCancelingMode::Transport),
            Ok(Vec::new()),
            "the legacy modifier returns before a frame for the reported sub-mode"
        );

        assert_eq!(
            normal.ambient_transparency_write_steps(TransparencyMode::FullyTransparent),
            Ok(vec![[2, 0, 0, 0]])
        );
        assert_eq!(
            state_with([2, 0, 0, 0])
                .ambient_transparency_write_steps(TransparencyMode::FullyTransparent),
            Ok(Vec::new())
        );

        let custom_selected = state_with([0, 3, 1, 0]);
        assert_eq!(
            custom_selected.ambient_custom_noise_canceling_write_steps(10),
            Ok(vec![[0, 3, 1, 10]])
        );
        assert_eq!(
            custom_selected.ambient_custom_noise_canceling_write_steps(0),
            Ok(Vec::new())
        );
        let custom_absent = state_with([0, 3, 1, u8::MAX]);
        assert_eq!(
            custom_absent.ambient_custom_noise_canceling_write_steps(0),
            Ok(vec![[0, 3, 1, 0]]),
            "setting zero from the absent marker is a real write"
        );
        assert_eq!(
            custom_absent.ambient_custom_noise_canceling_write_steps(10),
            Ok(vec![[0, 3, 1, 10]])
        );
    }

    #[test]
    fn a3951_refuses_invalid_custom_levels_and_unknown_controls() {
        let custom = state_with([0, 3, 1, 2]);
        assert_eq!(
            custom.ambient_custom_noise_canceling_write_steps(11),
            Err(ModelError::InvalidSoundModeWrite)
        );
        assert_eq!(
            state_with([2, 0, 1, 0]).ambient_custom_noise_canceling_write_steps(0),
            Ok(Vec::new()),
            "legacy exposes the custom level regardless of the selected noise-canceling sub-mode"
        );
        let mut other_model = state_with([0, 3, 1, 2]);
        other_model.model = ModelDriver::A3028;
        assert_eq!(
            other_model.ambient_custom_noise_canceling_write_steps(3),
            Err(ModelError::InvalidSoundModeWrite)
        );
        let mut unknown = state_body();
        unknown[78] = 4;
        assert_eq!(
            ModelDriver::A3951.decode_state(&unknown),
            Err(ModelError::UnknownSoundMode)
        );
    }

    #[test]
    fn a3951_raw_unknown_custom_byte_is_not_clamped_to_ten() {
        let mut raw = state_body();
        raw[80] = 0x0B;
        assert_eq!(
            ModelDriver::A3951.decode_state(&raw),
            Err(ModelError::UnknownSoundMode),
            "an out-of-range custom byte is unknown, not a real level 10"
        );
    }
}

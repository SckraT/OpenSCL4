//! Characterization of the five ordered sound-mode migration schedulers.
//!
//! The expected byte sequences below are independent golden data. They pin
//! both `bfs_bidirectional` search directions, the equal-shortest-path
//! neighbour order, no-op writes and the treatment of unknown control bytes.

#![forbid(unsafe_code)]

#[cfg(test)]
mod tests {
    use openscl4_models::{
        A3947_SOUND_MODE_FIELDS, A3952_SOUND_MODE_FIELDS, A3955_SOUND_MODE_FIELDS,
        A3957_SOUND_MODE_FIELDS, A3959_SOUND_MODE_FIELDS, A3959MultiScene, A3959NoiseCancelingMode,
        A3959SoundModeSetting, DeviceState, ExtendedSoundModeSetting, ModelDriver, ModelError,
        NoiseCancelingMode, TransparencyMode,
    };

    const A3947_FRAME: &[u8] = include_bytes!("../../../data/a3947-pilot-state.bin");
    const A3955_FRAME: &[u8] = include_bytes!("../../../data/a3955-pilot-state.bin");
    const A3957_FRAME: &[u8] = include_bytes!("../../../data/a3957-pilot-state.bin");
    const A3959_FRAME: &[u8] = include_bytes!("../../../data/a3959-pilot-state.bin");
    const A3952_FRAME: &[u8] = include_bytes!("../../../data/a3952-pilot-state.bin");

    fn body(frame: &[u8]) -> Vec<u8> {
        assert_eq!(frame[5..7], [0x01, 0x01]);
        frame[9..frame.len() - 1].to_vec()
    }

    fn a3947(block: [u8; 7]) -> DeviceState {
        let mut body = body(A3947_FRAME);
        body[A3947_SOUND_MODE_FIELDS].copy_from_slice(&block);
        ModelDriver::A3947
            .decode_confirmed_state(&body)
            .expect("A3947 state with the requested control block")
    }

    fn a3955(block: [u8; 7]) -> DeviceState {
        let mut body = body(A3955_FRAME);
        body[A3955_SOUND_MODE_FIELDS].copy_from_slice(&block);
        ModelDriver::A3955
            .decode_confirmed_state(&body)
            .expect("A3955 state with the requested control block")
    }

    fn a3957(block: [u8; 7]) -> DeviceState {
        let mut body = body(A3957_FRAME);
        body[A3957_SOUND_MODE_FIELDS].copy_from_slice(&block);
        ModelDriver::A3957
            .decode_confirmed_state(&body)
            .expect("A3957 state with the requested control block")
    }

    /// Builds the A3959 state from its seven-byte control block in the wire
    /// order: ambient, packed manual/adaptive, repeated ambient, noise
    /// canceling, wind, adaptive sensitivity, multi-scene.
    fn a3959(block: [u8; 7]) -> DeviceState {
        debug_assert_eq!(block[0], block[2], "the two ambient bytes agree");
        let mut body = body(A3959_FRAME);
        let start = A3959_SOUND_MODE_FIELDS.start;
        body[start] = block[0];
        body[start + 1] = block[1];
        body[start + 2] = block[0];
        body[start + 3] = block[3];
        body[start + 4] = block[4];
        body[start + 5] = block[5];
        body[start + 6] = block[6];
        ModelDriver::A3959
            .decode_confirmed_state(&body)
            .expect("A3959 state with the requested control block")
    }

    fn a3952(block: [u8; 6]) -> DeviceState {
        let mut body = body(A3952_FRAME);
        body[A3952_SOUND_MODE_FIELDS].copy_from_slice(&block);
        ModelDriver::A3952
            .decode_confirmed_state(&body)
            .expect("A3952 state with the requested control block")
    }

    #[test]
    fn a3947_scheduler_pins_search_directions_ties_and_refusals() {
        // Equal shortest paths: from the Normal ambient both the Transparency
        // ambient (1) and the NoiseCanceling ambient (0) enable wind. The
        // ambient children are declared Transparency, NoiseCanceling, Wind, so
        // the successor order picks the ambient-1 detour of the same length 3.
        assert_eq!(
            a3947([0x02, 0x50, 0x01, 0x00, 0x01, 0x01, 0x03])
                .extended_submode_writes(ExtendedSoundModeSetting::WindNoiseSuppression(false)),
            Ok(vec![
                vec![0x01, 0x50, 0x01, 0x00, 0x01, 0x01, 0x03],
                vec![0x01, 0x50, 0x01, 0x00, 0x00, 0x01, 0x03],
                vec![0x02, 0x50, 0x01, 0x00, 0x00, 0x01, 0x03],
            ])
        );

        // Forward search meets the target: enter the Transparency ambient,
        // change the sub-mode and restore the NoiseCanceling ambient.
        assert_eq!(
            a3947([0x00, 0x50, 0x00, 0x00, 0x01, 0x01, 0x03]).extended_submode_writes(
                ExtendedSoundModeSetting::Transparency(TransparencyMode::VocalMode)
            ),
            Ok(vec![
                vec![0x01, 0x50, 0x00, 0x00, 0x01, 0x01, 0x03],
                vec![0x01, 0x50, 0x01, 0x00, 0x01, 0x01, 0x03],
                vec![0x00, 0x50, 0x01, 0x00, 0x01, 0x01, 0x03],
            ])
        );

        // Reverse search meets the forward frontier: from the Transparency
        // ambient the plan enters NoiseCanceling, changes the sub-mode and
        // restores Transparency. The ambient change precedes the child change.
        assert_eq!(
            a3947([0x01, 0x50, 0x01, 0x00, 0x01, 0x01, 0x03]).extended_submode_writes(
                ExtendedSoundModeSetting::NoiseCanceling(NoiseCancelingMode::Adaptive)
            ),
            Ok(vec![
                vec![0x00, 0x50, 0x01, 0x00, 0x01, 0x01, 0x03],
                vec![0x00, 0x50, 0x01, 0x01, 0x01, 0x01, 0x03],
                vec![0x01, 0x50, 0x01, 0x01, 0x01, 0x01, 0x03],
            ])
        );

        // A request the state already reports emits no frame, including when
        // an untouched neighbour byte is unknown.
        assert_eq!(
            a3947([0x00, 0x50, 0x01, 0x00, 0x01, 0x01, 0x03]).extended_submode_writes(
                ExtendedSoundModeSetting::Transparency(TransparencyMode::VocalMode)
            ),
            Ok(Vec::new())
        );
        assert_eq!(
            a3947([0x00, 0x50, 0x01, 0x09, 0x01, 0x01, 0x03]).extended_submode_writes(
                ExtendedSoundModeSetting::Transparency(TransparencyMode::VocalMode)
            ),
            Ok(Vec::new())
        );

        // An unknown byte the plan does not rewrite is echoed byte-for-byte.
        assert_eq!(
            a3947([0x00, 0x50, 0x07, 0x00, 0x01, 0x01, 0x03])
                .extended_submode_writes(ExtendedSoundModeSetting::ManualNoiseCanceling(2)),
            Ok(vec![vec![0x00, 0x20, 0x07, 0x00, 0x01, 0x01, 0x03]])
        );

        // The plan would rewrite the unknown noise-canceling parent byte, so
        // it refuses before returning any step.
        for setting in [
            ExtendedSoundModeSetting::ManualNoiseCanceling(2),
            ExtendedSoundModeSetting::EnvironmentDetection(false),
        ] {
            assert_eq!(
                a3947([0x00, 0x50, 0x01, 0x09, 0x01, 0x01, 0x03]).extended_submode_writes(setting),
                Err(ModelError::UnknownSoundModeField("noise canceling mode")),
                "{setting:?}"
            );
        }
    }

    #[test]
    fn a3955_scheduler_pins_search_directions_ties_and_refusals() {
        // Equal shortest paths from Normal: the P40i child order is the same
        // Transparency, NoiseCanceling, Wind order, so wind is reached through
        // the Transparency ambient (1), not through the equal ambient-0 path.
        assert_eq!(
            a3955([0x02, 0x51, 0x01, 0x00, 0x01, 0xff, 0x01])
                .extended_submode_writes(ExtendedSoundModeSetting::WindNoiseSuppression(false)),
            Ok(vec![
                vec![0x01, 0x51, 0x01, 0x00, 0x01, 0xff, 0x01],
                vec![0x01, 0x51, 0x01, 0x00, 0x00, 0xff, 0x01],
                vec![0x02, 0x51, 0x01, 0x00, 0x00, 0xff, 0x01],
            ])
        );

        // Forward search meeting point: Transparency is entered, changed and
        // the NoiseCanceling ambient restored.
        assert_eq!(
            a3955([0x00, 0x51, 0x00, 0x00, 0x01, 0xff, 0x01]).extended_submode_writes(
                ExtendedSoundModeSetting::Transparency(TransparencyMode::VocalMode)
            ),
            Ok(vec![
                vec![0x01, 0x51, 0x00, 0x00, 0x01, 0xff, 0x01],
                vec![0x01, 0x51, 0x01, 0x00, 0x01, 0xff, 0x01],
                vec![0x00, 0x51, 0x01, 0x00, 0x01, 0xff, 0x01],
            ])
        );

        // Reverse search meeting point: from Transparency the NoiseCanceling
        // ambient is entered, the noise-canceling sub-mode changes and the
        // Transparency ambient is restored.
        assert_eq!(
            a3955([0x01, 0x51, 0x01, 0x00, 0x01, 0xff, 0x01]).extended_submode_writes(
                ExtendedSoundModeSetting::NoiseCanceling(NoiseCancelingMode::Adaptive)
            ),
            Ok(vec![
                vec![0x00, 0x51, 0x01, 0x00, 0x01, 0xff, 0x01],
                vec![0x00, 0x51, 0x01, 0x01, 0x01, 0xff, 0x01],
                vec![0x01, 0x51, 0x01, 0x01, 0x01, 0xff, 0x01],
            ])
        );

        // Already matching values (valid and with an unknown neighbour) emit
        // no frame.
        assert_eq!(
            a3955([0x00, 0x51, 0x01, 0x00, 0x01, 0xff, 0x01])
                .extended_submode_writes(ExtendedSoundModeSetting::ManualNoiseCanceling(5)),
            Ok(Vec::new())
        );
        assert_eq!(
            a3955([0x00, 0x51, 0x01, 0x09, 0x01, 0xff, 0x01]).extended_submode_writes(
                ExtendedSoundModeSetting::Transparency(TransparencyMode::VocalMode)
            ),
            Ok(Vec::new())
        );

        // An unknown transparency byte the one-step plan does not touch is
        // echoed unchanged.
        assert_eq!(
            a3955([0x00, 0x51, 0x07, 0x00, 0x01, 0xff, 0x01])
                .extended_submode_writes(ExtendedSoundModeSetting::ManualNoiseCanceling(2)),
            Ok(vec![vec![0x00, 0x21, 0x07, 0x00, 0x01, 0xff, 0x01]])
        );

        // The unknown noise-canceling parent byte would be rewritten as a
        // prerequisite, so the plan refuses before any frame.
        assert_eq!(
            a3955([0x00, 0x51, 0x01, 0x09, 0x01, 0xff, 0x01])
                .extended_submode_writes(ExtendedSoundModeSetting::ManualNoiseCanceling(2)),
            Err(ModelError::UnknownSoundModeField("noise canceling mode"))
        );
    }

    #[test]
    fn a3957_scheduler_pins_search_directions_ties_and_refusals() {
        // Equal shortest paths from Normal: wind is reached through the
        // Transparency ambient (1) because the child order puts Transparency
        // before NoiseCanceling; the length-3 path through ambient 0 is not
        // emitted.
        assert_eq!(
            a3957([0x02, 0x50, 0x00, 0x00, 0x00, 0x00, 0x00])
                .extended_submode_writes(ExtendedSoundModeSetting::WindNoiseSuppression(true)),
            Ok(vec![
                vec![0x01, 0x50, 0x00, 0x00, 0x00, 0x00, 0x00],
                vec![0x01, 0x50, 0x00, 0x00, 0x01, 0x00, 0x00],
                vec![0x02, 0x50, 0x00, 0x00, 0x01, 0x00, 0x00],
            ])
        );

        // Forward search meeting point: enter Transparency, change it, restore
        // the NoiseCanceling ambient.
        assert_eq!(
            a3957([0x00, 0x50, 0x00, 0x00, 0x00, 0x00, 0x00]).extended_submode_writes(
                ExtendedSoundModeSetting::Transparency(TransparencyMode::VocalMode)
            ),
            Ok(vec![
                vec![0x01, 0x50, 0x00, 0x00, 0x00, 0x00, 0x00],
                vec![0x01, 0x50, 0x01, 0x00, 0x00, 0x00, 0x00],
                vec![0x00, 0x50, 0x01, 0x00, 0x00, 0x00, 0x00],
            ])
        );

        // Reverse search meeting point: from Transparency enter NoiseCanceling,
        // select Transportation and restore Transparency.
        assert_eq!(
            a3957([0x01, 0x50, 0x00, 0x00, 0x00, 0x00, 0x00]).extended_submode_writes(
                ExtendedSoundModeSetting::NoiseCanceling(NoiseCancelingMode::Transportation)
            ),
            Ok(vec![
                vec![0x00, 0x50, 0x00, 0x00, 0x00, 0x00, 0x00],
                vec![0x00, 0x50, 0x00, 0x02, 0x00, 0x00, 0x00],
                vec![0x01, 0x50, 0x00, 0x02, 0x00, 0x00, 0x00],
            ])
        );

        // A matching request emits no frame when the block is fully documented.
        assert_eq!(
            a3957([0x00, 0x50, 0x00, 0x00, 0x00, 0x00, 0x00]).extended_submode_writes(
                ExtendedSoundModeSetting::NoiseCanceling(NoiseCancelingMode::Manual)
            ),
            Ok(Vec::new())
        );

        // Liberty 5 validates every control byte before it checks the no-op:
        // even a request whose field already matches is refused.
        assert_eq!(
            a3957([0x00, 0x50, 0x07, 0x00, 0x00, 0x00, 0x00])
                .extended_submode_writes(ExtendedSoundModeSetting::ManualNoiseCanceling(5)),
            Err(ModelError::UnknownSoundModeField("transparency mode"))
        );

        // An unknown transparency byte also refuses a changing request before
        // any step; an unknown manual strength is reported under its own name.
        assert_eq!(
            a3957([0x00, 0x50, 0x07, 0x00, 0x00, 0x00, 0x00])
                .extended_submode_writes(ExtendedSoundModeSetting::ManualNoiseCanceling(2)),
            Err(ModelError::UnknownSoundModeField("transparency mode"))
        );
        assert_eq!(
            a3957([0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00])
                .extended_submode_writes(ExtendedSoundModeSetting::WindNoiseSuppression(true)),
            Err(ModelError::UnknownSoundModeField(
                "manual noise canceling strength"
            ))
        );
    }

    #[test]
    fn a3959_scheduler_pins_search_directions_ties_and_refusals() {
        // Equal shortest paths from Normal: unlike the Liberty families, the
        // A3959 ambient children are NoiseCanceling then Wind (no Transparency
        // child), so wind is reached through ambient 0, not through ambient 1.
        assert_eq!(
            a3959([0x02, 0x55, 0x02, 0x00, 0x00, 0xff, 0x01])
                .a3959_submode_writes(A3959SoundModeSetting::WindNoiseSuppression(true)),
            Ok(vec![
                [0x00, 0x55, 0x00, 0x00, 0x00, 0xff, 0x01],
                [0x00, 0x55, 0x00, 0x00, 0x01, 0xff, 0x01],
                [0x02, 0x55, 0x02, 0x00, 0x01, 0xff, 0x01],
            ])
        );

        // Forward search meeting point: switch the noise-canceling mode to
        // MultiScene, change the multi-scene field and restore the original
        // noise-canceling mode.
        assert_eq!(
            a3959([0x00, 0x55, 0x00, 0x00, 0x01, 0xff, 0x01])
                .a3959_submode_writes(A3959SoundModeSetting::MultiScene(A3959MultiScene::Indoor)),
            Ok(vec![
                [0x00, 0x55, 0x00, 0x02, 0x01, 0xff, 0x01],
                [0x00, 0x55, 0x00, 0x02, 0x01, 0xff, 0x02],
                [0x00, 0x55, 0x00, 0x00, 0x01, 0xff, 0x02],
            ])
        );

        // Reverse search meeting point: from Transparency enter NoiseCanceling,
        // change the noise-canceling mode to Adaptive and restore Transparency.
        assert_eq!(
            a3959([0x01, 0x55, 0x01, 0x00, 0x01, 0xff, 0x01]).a3959_submode_writes(
                A3959SoundModeSetting::NoiseCanceling(A3959NoiseCancelingMode::Adaptive)
            ),
            Ok(vec![
                [0x00, 0x55, 0x00, 0x00, 0x01, 0xff, 0x01],
                [0x00, 0x55, 0x00, 0x01, 0x01, 0xff, 0x01],
                [0x01, 0x55, 0x01, 0x01, 0x01, 0xff, 0x01],
            ])
        );

        // A matching request emits no frame, even when the packed strengths
        // contain an undocumented nibble that decode preserves in `raw`.
        assert_eq!(
            a3959([0x00, 0x55, 0x00, 0x00, 0x01, 0xff, 0x01]).a3959_submode_writes(
                A3959SoundModeSetting::NoiseCanceling(A3959NoiseCancelingMode::Manual)
            ),
            Ok(Vec::new())
        );
        assert_eq!(
            a3959([0x00, 0x75, 0x00, 0x00, 0x01, 0xff, 0x01]).a3959_submode_writes(
                A3959SoundModeSetting::NoiseCanceling(A3959NoiseCancelingMode::Manual)
            ),
            Ok(Vec::new())
        );

        // An unknown packed strength the plan does not rewrite is preserved in
        // the changed noise-canceling step byte-for-byte.
        assert_eq!(
            a3959([0x00, 0x75, 0x00, 0x00, 0x01, 0xff, 0x01]).a3959_submode_writes(
                A3959SoundModeSetting::NoiseCanceling(A3959NoiseCancelingMode::Adaptive)
            ),
            Ok(vec![[0x00, 0x75, 0x00, 0x01, 0x01, 0xff, 0x01]])
        );
    }

    #[test]
    fn a3952_scheduler_pins_search_directions_ties_and_refusals() {
        // Equal shortest paths from Normal: the A3952 ambient children are
        // Transparency, NoiseCanceling, Wind, so wind is reached through the
        // Transparency ambient (1), not through the equal ambient-0 path.
        assert_eq!(
            a3952([0x02, 0x30, 0x00, 0x00, 0x01, 0x01])
                .extended_submode_writes(ExtendedSoundModeSetting::WindNoiseSuppression(false)),
            Ok(vec![
                vec![0x01, 0x30, 0x00, 0x00, 0x01, 0x01],
                vec![0x01, 0x30, 0x00, 0x00, 0x00, 0x01],
                vec![0x02, 0x30, 0x00, 0x00, 0x00, 0x01],
            ])
        );

        // Forward search meeting point: enter Transparency, change it and
        // restore the Normal ambient.
        assert_eq!(
            a3952([0x02, 0x30, 0x00, 0x00, 0x01, 0x01]).extended_submode_writes(
                ExtendedSoundModeSetting::Transparency(TransparencyMode::VocalMode)
            ),
            Ok(vec![
                vec![0x01, 0x30, 0x00, 0x00, 0x01, 0x01],
                vec![0x01, 0x30, 0x01, 0x00, 0x01, 0x01],
                vec![0x02, 0x30, 0x01, 0x00, 0x01, 0x01],
            ])
        );

        // Reverse search meeting point: from Transparency enter the
        // NoiseCanceling ambient, change the manual level and restore
        // Transparency.
        assert_eq!(
            a3952([0x01, 0x30, 0x00, 0x00, 0x01, 0x01])
                .extended_submode_writes(ExtendedSoundModeSetting::ManualNoiseCanceling(2)),
            Ok(vec![
                vec![0x00, 0x30, 0x00, 0x00, 0x01, 0x01],
                vec![0x00, 0x20, 0x00, 0x00, 0x01, 0x01],
                vec![0x01, 0x20, 0x00, 0x00, 0x01, 0x01],
            ])
        );

        // A matching request returns no frame. The no-op check happens before
        // validation, so an unknown adaptive nibble does not refuse it.
        assert_eq!(
            a3952([0x02, 0x30, 0x00, 0x00, 0x01, 0x01]).extended_submode_writes(
                ExtendedSoundModeSetting::Transparency(TransparencyMode::FullyTransparent)
            ),
            Ok(Vec::new())
        );
        assert_eq!(
            a3952([0x02, 0x37, 0x00, 0x00, 0x01, 0x01]).extended_submode_writes(
                ExtendedSoundModeSetting::Transparency(TransparencyMode::FullyTransparent)
            ),
            Ok(Vec::new())
        );

        // A changing request validates the whole block first: the unknown
        // adaptive nibble refuses before the ordered plan is built.
        assert_eq!(
            a3952([0x02, 0x37, 0x00, 0x00, 0x01, 0x01]).extended_submode_writes(
                ExtendedSoundModeSetting::Transparency(TransparencyMode::VocalMode)
            ),
            Err(ModelError::UnknownSoundModeField(
                "adaptive noise canceling"
            ))
        );
    }
}

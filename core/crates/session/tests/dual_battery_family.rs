#![forbid(unsafe_code)]

#[cfg(test)]
#[path = "support/capture_replay.rs"]
mod capture_replay;

#[cfg(test)]
mod tests {
    use std::{collections::VecDeque, time::Duration};

    use bytes::Bytes;
    use openscl4_models::{
        A3936_AMBIENT_SOUND_MODE_CYCLE, A3936_AUTO_POWER_OFF, A3936_BUTTONS,
        A3936_SOUND_MODE_FIELDS, A3952_AMBIENT_SOUND_MODE_CYCLE, A3952_AUTO_POWER_OFF,
        A3952_BUTTONS, A3952_SOUND_MODE_FIELDS, A3968_AMBIENT_SOUND_MODE_CYCLE,
        A3968_AUTO_POWER_OFF, A3968_BUTTONS, A3968_SOUND_MODE_FIELDS, AmbientSoundModeCycleState,
        AutoPowerOffSetting, BUTTON_CONFIGURATION_COMMAND, DualButton, ModelError,
        SOUND_MODE_CYCLE_COMMAND,
    };
    use openscl4_protocol::{Direction, encode_frame};
    use openscl4_session::{
        AmbientSoundModeCycle, CommandError, CommandOutcome, CommandResult, ConnectionState,
        DeviceState, DispatchError, EqualizerSetting, ModelDriver, PendingCommand,
        QuickPresetValues, SessionCommand, SessionHandle, SessionRunner, SoundMode,
        SoundModeSetting, UnidentifiedReason, UnidentifiedState,
    };
    use openscl4_transport::{ConnectTarget, RedactedMac};

    use super::capture_replay::ReplayWithEmptyPeerPages as Replay;

    // Reference wire opcodes from the legacy fixtures and packet builders.
    const IDENTITY_COMMAND: [u8; 2] = [0x01, 0x05];
    const STATE_COMMAND: [u8; 2] = [0x01, 0x01];
    const SOUND_MODE_COMMAND: [u8; 2] = [0x06, 0x81];
    const AUTO_POWER_OFF_COMMAND: [u8; 2] = [0x01, 0x86];
    const GAMING_MODE_COMMAND: [u8; 2] = [0x01, 0x87];
    /// The conditional multipoint peer-list read.
    const PEERS_COMMAND: [u8; 2] = [0x0b, 0x01];

    // Golden sound-mode bodies from the legacy sound-mode block layout. The
    // recorded state carries the block reported by the legacy test vectors; a
    // single ambient-mode change replaces the mode byte and keeps every other
    // byte as reported. The A3968 writer fixes the last byte at `FF`.
    const A3936_SOUND_MODE_BLOCK: [u8; 6] = [0x02, 0x30, 0x00, 0x01, 0x00, 0x00];
    const A3936_NOISE_CANCELING_WRITE: [u8; 6] = [0x00, 0x30, 0x00, 0x01, 0x00, 0x00];
    const A3952_SOUND_MODE_BLOCK: [u8; 6] = [0x02, 0x30, 0x00, 0x00, 0x01, 0x01];
    const A3952_NOISE_CANCELING_WRITE: [u8; 6] = [0x00, 0x30, 0x00, 0x00, 0x01, 0x01];
    const A3968_SOUND_MODE_BLOCK: [u8; 6] = [0x00, 0x32, 0x01, 0x00, 0x00, 0xff];
    const A3968_NORMAL_WRITE: [u8; 6] = [0x02, 0x32, 0x01, 0x00, 0x00, 0xff];

    // Golden write bodies from the legacy builders:
    // - `06 82` carries one cycle byte, low three bits per mode;
    // - `04 81` carries `[side, button id, TWS action byte]`, the disconnected
    //   action in the high nibble and the connected action in the low nibble.
    const A3936_CYCLE_WRITE: [u8; 1] = [0x06];
    const A3968_TWS_CYCLE_WRITE: [u8; 1] = [0x35];
    // Left double press: connected action 5, disconnected action 6 preserved.
    const A3936_LEFT_DOUBLE_VOICE_ASSISTANT: [u8; 3] = [0x00, 0x00, 0x65];
    const A3968_LEFT_SINGLE_DISABLED: [u8; 3] = [0x00, 0x02, 0x6f];
    const A3936_LEFT_DOUBLE_ACTION: usize = A3936_BUTTONS + 5;
    const A3968_LEFT_SINGLE_ACTION: usize = A3968_BUTTONS;

    const A3936_FRAME: &[u8] = include_bytes!("../../../data/a3936-pilot-state.bin");
    const A3952_FRAME: &[u8] = include_bytes!("../../../data/a3952-pilot-state.bin");
    const A3968_FRAME: &[u8] = include_bytes!("../../../data/a3968-pilot-state.bin");

    // Golden `04 83` enabled-flag and `04 81` action bodies from the legacy
    // `SetButtonConfigurationEnabled` and `SetButtonConfiguration` builders.
    const BUTTON_ENABLED_COMMAND: [u8; 2] = [0x04, 0x83];
    const EQUALIZER_COMMAND: [u8; 2] = [0x03, 0x87];
    /// Number of state requests the machine retries while a mismatched
    /// read-back stays before the confirmation deadline (1500 ms at 100 ms).
    const RETRIES_UNTIL_DEADLINE: usize = 15;
    // Left double press: connected enabled half cleared, disconnected half kept.
    const A3936_DISABLE_LEFT_DOUBLE: [u8; 3] = [0x00, 0x00, 0x10];
    // Left single press: action 6 with the disconnected action 1 preserved, then the
    // connected enabled half set and the disconnected half kept clear.
    const A3936_ENABLE_LEFT_SINGLE: [u8; 3] = [0x00, 0x02, 0x16];
    const A3936_ENABLE_LEFT_SINGLE_FLAG: [u8; 3] = [0x00, 0x02, 0x01];
    // A3952 left single press: disconnected action 6 preserved, connected action 6.
    const A3952_ENABLE_LEFT_SINGLE: [u8; 3] = [0x00, 0x02, 0x66];
    const A3952_ENABLE_LEFT_SINGLE_FLAG: [u8; 3] = [0x00, 0x02, 0x01];

    // Golden `03 87` bodies built by the legacy `SetEqualizerAndCustomHearId`
    // encoder from the recorded states and the SMALL_SPEAKERS curve. They are
    // fixed literals, not the output of the encoder under test.
    const SMALL_SPEAKERS: EqualizerSetting = EqualizerSetting {
        preset_id: 0x0012,
        volume_adjustments: [40, 30, 10, 0, -20, -30, -40, -40, 0, -120],
    };
    const SMALL_SPEAKERS_BANDS: [u8; 10] =
        [0xa0, 0x96, 0x82, 0x78, 0x64, 0x5a, 0x50, 0x50, 0x78, 0x00];
    const A3936_EQUALIZER_WRITE: [u8; 92] = [
        0x12, 0x00, 0x00, 0x00, 0xa0, 0x96, 0x82, 0x78, 0x64, 0x5a, 0x50, 0x50, 0x78, 0x00, 0xa0,
        0x96, 0x82, 0x78, 0x64, 0x5a, 0x50, 0x50, 0x78, 0x00, 0x00, 0xff, 0x00, 0xff, 0xff, 0xff,
        0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff,
        0xff, 0xff, 0x00, 0x00, 0x00, 0x00, 0x00, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff,
        0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x7b, 0x7a, 0x78,
        0x79, 0x76, 0x76, 0x75, 0x74, 0x78, 0x00, 0x7b, 0x7a, 0x78, 0x79, 0x76, 0x76, 0x75, 0x74,
        0x78, 0x00,
    ];
    const A3952_EQUALIZER_WRITE: [u8; 92] = [
        0x12, 0x00, 0x00, 0x00, 0xa0, 0x96, 0x82, 0x78, 0x64, 0x5a, 0x50, 0x50, 0x78, 0x00, 0xa0,
        0x96, 0x82, 0x78, 0x64, 0x5a, 0x50, 0x50, 0x78, 0x00, 0x00, 0x02, 0x00, 0x78, 0x96, 0xb4,
        0xb4, 0x78, 0x78, 0x78, 0xb4, 0x00, 0x00, 0x78, 0xb4, 0xb4, 0xb4, 0x78, 0x96, 0xb4, 0xb4,
        0x00, 0x00, 0x65, 0x56, 0x8a, 0xf4, 0x00, 0x78, 0x96, 0xb4, 0xb4, 0x78, 0x78, 0x78, 0xb4,
        0x00, 0x00, 0x78, 0xb4, 0xb4, 0xb4, 0x78, 0x96, 0xb4, 0xb4, 0x00, 0x00, 0x7b, 0x7a, 0x78,
        0x79, 0x76, 0x76, 0x75, 0x74, 0x78, 0x00, 0x7b, 0x7a, 0x78, 0x79, 0x76, 0x76, 0x75, 0x74,
        0x78, 0x00,
    ];
    const A3968_EQUALIZER_WRITE: [u8; 92] = [
        0x12, 0x00, 0x00, 0x00, 0xa0, 0x96, 0x82, 0x78, 0x64, 0x5a, 0x50, 0x50, 0x78, 0x00, 0xa0,
        0x96, 0x82, 0x78, 0x64, 0x5a, 0x50, 0x50, 0x78, 0x00, 0x00, 0x00, 0x00, 0x87, 0x72, 0x8c,
        0x8e, 0x96, 0x91, 0xa6, 0x86, 0x3c, 0x3c, 0x87, 0x72, 0x8c, 0x8e, 0x96, 0x91, 0xa6, 0x86,
        0x3c, 0x3c, 0xff, 0xff, 0xff, 0xff, 0x01, 0x97, 0x97, 0x8c, 0x8f, 0x97, 0x91, 0xa5, 0x86,
        0x3c, 0x00, 0x97, 0x97, 0x8c, 0x8f, 0x97, 0x91, 0xa5, 0x86, 0x3c, 0x00, 0x7b, 0x7a, 0x78,
        0x79, 0x76, 0x76, 0x75, 0x74, 0x78, 0x00, 0x7b, 0x7a, 0x78, 0x79, 0x76, 0x76, 0x75, 0x74,
        0x78, 0x00,
    ];

    fn body(frame: &[u8]) -> &[u8] {
        assert_eq!(frame[5..7], STATE_COMMAND);
        &frame[9..frame.len() - 1]
    }

    #[derive(Clone, Copy)]
    struct Model {
        driver: ModelDriver,
        frame: &'static [u8],
        sound_modes: usize,
        auto_power_off: usize,
        ambient_cycle: usize,
        buttons: usize,
        /// First band byte of the first equalizer channel.
        equalizer: usize,
        /// The hear-id enabled byte, which the legacy equalizer write clears.
        hear_id: usize,
        /// The ambient mode the recorded state reports.
        initial_mode: SoundMode,
        /// The ambient mode the golden write changes to.
        target_mode: SoundMode,
        /// The exact `06 81` body from the legacy block layout.
        target_write: &'static [u8; 6],
        /// The exact `06 81` body that restores the recorded mode.
        restore_write: &'static [u8; 6],
    }

    const MODELS: [Model; 3] = [
        Model {
            driver: ModelDriver::A3936,
            frame: A3936_FRAME,
            sound_modes: A3936_SOUND_MODE_FIELDS.start,
            auto_power_off: A3936_AUTO_POWER_OFF.start,
            ambient_cycle: A3936_AMBIENT_SOUND_MODE_CYCLE,
            buttons: A3936_BUTTONS,
            equalizer: 34,
            hear_id: 55,
            initial_mode: SoundMode::Normal,
            target_mode: SoundMode::NoiseCanceling,
            target_write: &A3936_NOISE_CANCELING_WRITE,
            restore_write: &A3936_SOUND_MODE_BLOCK,
        },
        Model {
            driver: ModelDriver::A3952,
            frame: A3952_FRAME,
            sound_modes: A3952_SOUND_MODE_FIELDS.start,
            auto_power_off: A3952_AUTO_POWER_OFF.start,
            ambient_cycle: A3952_AMBIENT_SOUND_MODE_CYCLE,
            buttons: A3952_BUTTONS,
            equalizer: 34,
            hear_id: 55,
            initial_mode: SoundMode::Normal,
            target_mode: SoundMode::NoiseCanceling,
            target_write: &A3952_NOISE_CANCELING_WRITE,
            restore_write: &A3952_SOUND_MODE_BLOCK,
        },
        Model {
            driver: ModelDriver::A3968,
            frame: A3968_FRAME,
            sound_modes: A3968_SOUND_MODE_FIELDS.start,
            auto_power_off: A3968_AUTO_POWER_OFF.start,
            ambient_cycle: A3968_AMBIENT_SOUND_MODE_CYCLE,
            buttons: A3968_BUTTONS,
            equalizer: 40,
            hear_id: 61,
            initial_mode: SoundMode::NoiseCanceling,
            target_mode: SoundMode::Normal,
            target_write: &A3968_NORMAL_WRITE,
            restore_write: &A3968_SOUND_MODE_BLOCK,
        },
    ];

    fn wire(mode: SoundMode) -> u8 {
        match mode {
            SoundMode::NoiseCanceling => 0x00,
            SoundMode::Transparency => 0x01,
            SoundMode::Normal => 0x02,
            SoundMode::AirplaneMode => 0x03,
        }
    }

    fn state(model: Model) -> DeviceState {
        model
            .driver
            .decode_confirmed_state(body(model.frame))
            .expect("confirmed state")
    }

    #[tokio::test(start_paused = true)]
    async fn reads_the_recorded_state_of_each_dual_battery_model() {
        for model in MODELS {
            let initial = inbound(body(model.frame));
            let replay = Replay(VecDeque::from([
                (request(IDENTITY_COMMAND, &[]), None),
                (request(STATE_COMMAND, &[]), Some(initial)),
            ]));
            let handle = SessionRunner::start(replay, target());
            let state = ready(&handle).await;
            assert_eq!(state.model, model.driver);
            assert!(state.battery.left.is_some(), "left battery");
            assert!(state.battery.right.is_some(), "right battery");
            assert_eq!(
                state.firmware_left.map(|version| version.to_string()),
                state.firmware_right.map(|version| version.to_string())
            );
            assert!(state.tws_status.is_some());
            assert!(state.ambient_sound_mode_cycle.is_some());
            handle.close().await.expect("close virtual link");
        }
    }

    #[tokio::test(start_paused = true)]
    async fn confirms_an_ambient_mode_change_from_an_independent_state_reply() {
        for model in MODELS {
            let initial_state = state(model);
            assert_eq!(initial_state.sound_mode, Some(model.initial_mode));
            let original = model.initial_mode;
            let target_mode = model.target_mode;
            let initial_reply = inbound(body(model.frame));
            // The "after" frame is the recorded legacy response with only the
            // documented sound-mode byte changed; it is not built from the
            // encoder under test.
            let changed_reply = inbound(&body_with_mode(model, target_mode));
            let restored_reply = inbound(body(model.frame));
            // The expected bodies are fixed golden values from the legacy
            // sound-mode block layout, not the encoder's own output.
            let expected_write = model.target_write.as_slice();
            let expected_restore = model.restore_write.as_slice();
            let replay = Replay(VecDeque::from([
                (request(IDENTITY_COMMAND, &[]), None),
                (request(STATE_COMMAND, &[]), Some(initial_reply.clone())),
                (request(STATE_COMMAND, &[]), Some(initial_reply)),
                (
                    request(SOUND_MODE_COMMAND, expected_write),
                    Some(inbound_command(SOUND_MODE_COMMAND, &[])),
                ),
                (request(STATE_COMMAND, &[]), Some(changed_reply.clone())),
                (request(STATE_COMMAND, &[]), Some(changed_reply)),
                (
                    request(SOUND_MODE_COMMAND, expected_restore),
                    Some(inbound_command(SOUND_MODE_COMMAND, &[])),
                ),
                (request(STATE_COMMAND, &[]), Some(restored_reply)),
            ]));
            let handle = SessionRunner::start(replay, target());
            assert_eq!(ready(&handle).await, initial_state);

            let CommandOutcome::Applied(changed) = wait(
                handle
                    .dispatch(SessionCommand::SetAmbientSoundMode(target_mode))
                    .expect("queue the ambient change"),
            )
            .await
            .expect("confirm the ambient change") else {
                panic!("expected a confirmed write")
            };
            assert_eq!(changed.sound_mode, Some(target_mode));
            assert_eq!(changed.battery, initial_state.battery);

            let CommandOutcome::Applied(restored) = wait(
                handle
                    .dispatch(SessionCommand::SetAmbientSoundMode(original))
                    .expect("queue the restore"),
            )
            .await
            .expect("confirm the restore") else {
                panic!("expected a confirmed write")
            };
            assert_eq!(restored.sound_mode, Some(original));
            assert_eq!(ready(&handle).await, restored);
            handle.close().await.expect("close virtual link");
        }
    }

    #[tokio::test(start_paused = true)]
    async fn keeps_the_sport_x20_sound_mode_tail_on_every_write() {
        let model = MODELS[2];
        let initial_reply = inbound(body(model.frame));
        let replay = Replay(VecDeque::from([
            (request(IDENTITY_COMMAND, &[]), None),
            (request(STATE_COMMAND, &[]), Some(initial_reply.clone())),
            (request(STATE_COMMAND, &[]), Some(initial_reply)),
            (
                request(SOUND_MODE_COMMAND, &[0x01, 0x32, 0x01, 0x00, 0x00, 0xff]),
                Some(inbound_command(SOUND_MODE_COMMAND, &[])),
            ),
            (
                request(STATE_COMMAND, &[]),
                Some(inbound(&body_with_mode(model, SoundMode::Transparency))),
            ),
        ]));
        let handle = SessionRunner::start(replay, target());
        ready(&handle).await;
        let CommandOutcome::Applied(state) = wait(
            handle
                .dispatch(SessionCommand::SetAmbientSoundMode(SoundMode::Transparency))
                .expect("queue transparency"),
        )
        .await
        .expect("confirm transparency") else {
            panic!("expected a confirmed write")
        };
        assert_eq!(state.sound_mode, Some(SoundMode::Transparency));
        handle.close().await.expect("close virtual link");
    }

    #[tokio::test(start_paused = true)]
    async fn confirms_the_space_a40_gaming_mode_flag_from_a_state_reply() {
        let model = MODELS[0];
        let initial_reply = inbound(body(model.frame));
        let enabled_reply = inbound(&body_with_gaming(model, true));
        let disabled_reply = inbound(body(model.frame));
        let replay = Replay(VecDeque::from([
            (request(IDENTITY_COMMAND, &[]), None),
            (request(STATE_COMMAND, &[]), Some(initial_reply.clone())),
            (request(STATE_COMMAND, &[]), Some(initial_reply)),
            (
                request(GAMING_MODE_COMMAND, &[0x01]),
                Some(inbound_command(GAMING_MODE_COMMAND, &[])),
            ),
            (request(STATE_COMMAND, &[]), Some(enabled_reply.clone())),
            (request(STATE_COMMAND, &[]), Some(enabled_reply)),
            (
                request(GAMING_MODE_COMMAND, &[0x00]),
                Some(inbound_command(GAMING_MODE_COMMAND, &[])),
            ),
            (request(STATE_COMMAND, &[]), Some(disabled_reply)),
        ]));
        let handle = SessionRunner::start(replay, target());
        let initial = ready(&handle).await;
        assert_eq!(initial.gaming_mode, Some(false));

        let CommandOutcome::Applied(enabled) = wait(
            handle
                .dispatch(SessionCommand::SetGamingMode(true))
                .expect("queue gaming mode"),
        )
        .await
        .expect("confirm gaming mode") else {
            panic!("expected a confirmed write")
        };
        assert_eq!(enabled.gaming_mode, Some(true));

        let CommandOutcome::Applied(disabled) = wait(
            handle
                .dispatch(SessionCommand::SetGamingMode(false))
                .expect("queue the restore"),
        )
        .await
        .expect("confirm the restore") else {
            panic!("expected a confirmed write")
        };
        assert_eq!(disabled.gaming_mode, Some(false));
        handle.close().await.expect("close virtual link");
    }

    #[tokio::test(start_paused = true)]
    async fn confirms_the_auto_power_off_pair_from_a_state_reply() {
        for model in MODELS {
            let initial = state(model);
            let reported = initial.auto_power_off.expect("reported auto power off");
            let initial_reply = inbound(body(model.frame));
            let disabled_reply = inbound(&body_with_auto_power_off(model, 0x00, reported.duration));
            let enabled_reply = inbound(&body_with_auto_power_off(model, 0x01, 0x03));
            let replay = Replay(VecDeque::from([
                (request(IDENTITY_COMMAND, &[]), None),
                (request(STATE_COMMAND, &[]), Some(initial_reply.clone())),
                (request(STATE_COMMAND, &[]), Some(initial_reply)),
                (
                    request(AUTO_POWER_OFF_COMMAND, &[0x00, reported.duration]),
                    Some(inbound_command(AUTO_POWER_OFF_COMMAND, &[])),
                ),
                (request(STATE_COMMAND, &[]), Some(disabled_reply.clone())),
                (request(STATE_COMMAND, &[]), Some(disabled_reply)),
                (
                    request(AUTO_POWER_OFF_COMMAND, &[0x01, 0x03]),
                    Some(inbound_command(AUTO_POWER_OFF_COMMAND, &[])),
                ),
                (request(STATE_COMMAND, &[]), Some(enabled_reply)),
            ]));
            let handle = SessionRunner::start(replay, target());
            assert_eq!(ready(&handle).await, initial);

            let CommandOutcome::Applied(disabled) = wait(
                handle
                    .dispatch(SessionCommand::SetAutoPowerOff(
                        AutoPowerOffSetting::Disabled,
                    ))
                    .expect("queue disable"),
            )
            .await
            .expect("confirm disable") else {
                panic!("expected a confirmed write")
            };
            assert_eq!(
                disabled.auto_power_off,
                Some(openscl4_session::AutoPowerOff {
                    enabled: false,
                    duration: reported.duration,
                })
            );

            let CommandOutcome::Applied(enabled) = wait(
                handle
                    .dispatch(SessionCommand::SetAutoPowerOff(
                        AutoPowerOffSetting::Enabled(3),
                    ))
                    .expect("queue enable"),
            )
            .await
            .expect("confirm enable") else {
                panic!("expected a confirmed write")
            };
            assert_eq!(
                enabled.auto_power_off,
                Some(openscl4_session::AutoPowerOff {
                    enabled: true,
                    duration: 3,
                })
            );
            handle.close().await.expect("close virtual link");
        }
    }

    #[tokio::test(start_paused = true)]
    async fn writes_the_shared_ambient_sound_mode_cycle_from_the_legacy_body() {
        // A3936 and A3952 carry one shared cycle byte written as `06 82`.
        for model in [MODELS[0], MODELS[1]] {
            let initial_reply = inbound(body(model.frame));
            let changed_reply = inbound(&body_with_byte(
                model,
                model.ambient_cycle,
                A3936_CYCLE_WRITE[0],
            ));
            let replay = Replay(VecDeque::from([
                (request(IDENTITY_COMMAND, &[]), None),
                (request(STATE_COMMAND, &[]), Some(initial_reply.clone())),
                (request(STATE_COMMAND, &[]), Some(initial_reply)),
                (
                    request(SOUND_MODE_CYCLE_COMMAND, &A3936_CYCLE_WRITE),
                    Some(inbound_command(SOUND_MODE_CYCLE_COMMAND, &[])),
                ),
                (request(STATE_COMMAND, &[]), Some(changed_reply)),
            ]));
            let handle = SessionRunner::start(replay, target());
            ready(&handle).await;
            let cycle = AmbientSoundModeCycle {
                noise_canceling: false,
                transparency: true,
                normal: true,
            };
            let CommandOutcome::Applied(state) = wait(
                handle
                    .dispatch(SessionCommand::SetAmbientSoundModeCycle(cycle))
                    .expect("queue the cycle write"),
            )
            .await
            .expect("confirm the cycle write") else {
                panic!("expected a confirmed write")
            };
            assert_eq!(
                state.ambient_sound_mode_cycle,
                Some(AmbientSoundModeCycleState::Shared(cycle))
            );
            handle.close().await.expect("close virtual link");
        }
    }

    #[tokio::test(start_paused = true)]
    async fn writes_the_tws_cycle_and_preserves_the_disconnected_cycle() {
        let model = MODELS[2];
        let initial_reply = inbound(body(model.frame));
        let changed_reply = inbound(&body_with_byte(
            model,
            model.ambient_cycle,
            A3968_TWS_CYCLE_WRITE[0],
        ));
        let replay = Replay(VecDeque::from([
            (request(IDENTITY_COMMAND, &[]), None),
            (request(STATE_COMMAND, &[]), Some(initial_reply.clone())),
            (request(STATE_COMMAND, &[]), Some(initial_reply)),
            (
                request(SOUND_MODE_CYCLE_COMMAND, &A3968_TWS_CYCLE_WRITE),
                Some(inbound_command(SOUND_MODE_CYCLE_COMMAND, &[])),
            ),
            (request(STATE_COMMAND, &[]), Some(changed_reply)),
        ]));
        let handle = SessionRunner::start(replay, target());
        ready(&handle).await;
        let enabled = AmbientSoundModeCycle {
            noise_canceling: true,
            transparency: false,
            normal: true,
        };
        let CommandOutcome::Applied(state) = wait(
            handle
                .dispatch(SessionCommand::SetAmbientSoundModeCycle(enabled))
                .expect("queue the TWS cycle write"),
        )
        .await
        .expect("confirm the TWS cycle write") else {
            panic!("expected a confirmed write")
        };
        assert_eq!(
            state.ambient_sound_mode_cycle,
            Some(AmbientSoundModeCycleState::Tws {
                enabled,
                disconnected: AmbientSoundModeCycle {
                    noise_canceling: true,
                    transparency: true,
                    normal: false,
                },
            })
        );
        handle.close().await.expect("close virtual link");
    }

    #[tokio::test(start_paused = true)]
    async fn writes_a_button_action_from_the_legacy_body() {
        // The golden body keeps the other TWS half: connected action 5,
        // disconnected action 6 from the recorded state.
        for model in [MODELS[0], MODELS[1]] {
            let initial_reply = inbound(body(model.frame));
            let changed_reply = inbound(&body_with_byte(model, A3936_LEFT_DOUBLE_ACTION, 0x65));
            let replay = Replay(VecDeque::from([
                (request(IDENTITY_COMMAND, &[]), None),
                (request(STATE_COMMAND, &[]), Some(initial_reply.clone())),
                (request(STATE_COMMAND, &[]), Some(initial_reply)),
                (
                    request(
                        BUTTON_CONFIGURATION_COMMAND,
                        &A3936_LEFT_DOUBLE_VOICE_ASSISTANT,
                    ),
                    Some(inbound_command(BUTTON_CONFIGURATION_COMMAND, &[])),
                ),
                (request(STATE_COMMAND, &[]), Some(changed_reply)),
            ]));
            let handle = SessionRunner::start(replay, target());
            ready(&handle).await;
            let CommandOutcome::Applied(state) = wait(
                handle
                    .dispatch(SessionCommand::SetDualButtonAction {
                        button: DualButton::LeftDoublePress,
                        action: Some(5),
                    })
                    .expect("queue the button write"),
            )
            .await
            .expect("confirm the button write") else {
                panic!("expected a confirmed write")
            };
            assert_eq!(
                state.dual_button_action(DualButton::LeftDoublePress),
                Some(5)
            );
            handle.close().await.expect("close virtual link");
        }
    }

    #[tokio::test(start_paused = true)]
    async fn disables_a_button_on_the_action_only_model() {
        let model = MODELS[2];
        let initial_reply = inbound(body(model.frame));
        let changed_reply = inbound(&body_with_byte(model, A3968_LEFT_SINGLE_ACTION, 0x6f));
        let replay = Replay(VecDeque::from([
            (request(IDENTITY_COMMAND, &[]), None),
            (request(STATE_COMMAND, &[]), Some(initial_reply.clone())),
            (request(STATE_COMMAND, &[]), Some(initial_reply)),
            (
                request(BUTTON_CONFIGURATION_COMMAND, &A3968_LEFT_SINGLE_DISABLED),
                Some(inbound_command(BUTTON_CONFIGURATION_COMMAND, &[])),
            ),
            (request(STATE_COMMAND, &[]), Some(changed_reply)),
        ]));
        let handle = SessionRunner::start(replay, target());
        ready(&handle).await;
        let CommandOutcome::Applied(state) = wait(
            handle
                .dispatch(SessionCommand::SetDualButtonAction {
                    button: DualButton::LeftSinglePress,
                    action: None,
                })
                .expect("queue the disable"),
        )
        .await
        .expect("confirm the disable") else {
            panic!("expected a confirmed write")
        };
        assert_eq!(state.dual_button_action(DualButton::LeftSinglePress), None);
        assert_eq!(
            state.dual_button_action(DualButton::RightSinglePress),
            Some(6)
        );
        handle.close().await.expect("close virtual link");
    }

    #[tokio::test(start_paused = true)]
    async fn disables_a_button_with_the_enabled_flag_frame() {
        // The recorded A3936 left double press is enabled in both TWS halves. The
        // legacy disable is a single `04 83` write that clears the connected half.
        let model = MODELS[0];
        let initial_reply = inbound(body(model.frame));
        let changed_reply = inbound(&body_with_byte(
            model,
            A3936_BUTTONS + 4,
            A3936_DISABLE_LEFT_DOUBLE[2],
        ));
        let replay = Replay(VecDeque::from([
            (request(IDENTITY_COMMAND, &[]), None),
            (request(STATE_COMMAND, &[]), Some(initial_reply.clone())),
            (request(STATE_COMMAND, &[]), Some(initial_reply)),
            (
                request(BUTTON_ENABLED_COMMAND, &A3936_DISABLE_LEFT_DOUBLE),
                Some(inbound_command(BUTTON_ENABLED_COMMAND, &[])),
            ),
            (request(STATE_COMMAND, &[]), Some(changed_reply)),
        ]));
        let handle = SessionRunner::start(replay, target());
        ready(&handle).await;
        let CommandOutcome::Applied(state) = wait(
            handle
                .dispatch(SessionCommand::SetDualButtonAction {
                    button: DualButton::LeftDoublePress,
                    action: None,
                })
                .expect("queue the disable"),
        )
        .await
        .expect("confirm the disable") else {
            panic!("expected a confirmed write")
        };
        assert_eq!(state.dual_button_action(DualButton::LeftDoublePress), None);
        assert_eq!(
            state.dual_button_action(DualButton::RightDoublePress),
            Some(6)
        );
        handle.close().await.expect("close virtual link");
    }

    #[tokio::test(start_paused = true)]
    async fn enables_a_disabled_button_with_two_confirmed_frames() {
        // The recorded A3936 left single press is disabled. Enabling it and setting
        // action 6 takes the legacy action frame followed by the enabled-flag frame;
        // the final read-back confirms both halves.
        let model = MODELS[0];
        let initial_reply = inbound(body(model.frame));
        let changed_reply = inbound(&body_with_bytes(
            model,
            &[
                (A3936_BUTTONS, A3936_ENABLE_LEFT_SINGLE_FLAG[2]),
                (A3936_BUTTONS + 1, A3936_ENABLE_LEFT_SINGLE[2]),
            ],
        ));
        let replay = Replay(VecDeque::from([
            (request(IDENTITY_COMMAND, &[]), None),
            (request(STATE_COMMAND, &[]), Some(initial_reply.clone())),
            (request(STATE_COMMAND, &[]), Some(initial_reply)),
            (
                request(BUTTON_CONFIGURATION_COMMAND, &A3936_ENABLE_LEFT_SINGLE),
                Some(inbound_command(BUTTON_CONFIGURATION_COMMAND, &[])),
            ),
            (
                request(BUTTON_ENABLED_COMMAND, &A3936_ENABLE_LEFT_SINGLE_FLAG),
                Some(inbound_command(BUTTON_ENABLED_COMMAND, &[])),
            ),
            (request(STATE_COMMAND, &[]), Some(changed_reply)),
        ]));
        let handle = SessionRunner::start(replay, target());
        ready(&handle).await;
        let CommandOutcome::Applied(state) = wait(
            handle
                .dispatch(SessionCommand::SetDualButtonAction {
                    button: DualButton::LeftSinglePress,
                    action: Some(6),
                })
                .expect("queue the enable"),
        )
        .await
        .expect("confirm the enable") else {
            panic!("expected a confirmed write")
        };
        assert_eq!(
            state.dual_button_action(DualButton::LeftSinglePress),
            Some(6)
        );
        assert_eq!(state.dual_button_action(DualButton::RightSinglePress), None);
        handle.close().await.expect("close virtual link");
    }

    #[tokio::test(start_paused = true)]
    async fn enables_a_disabled_liberty_3_pro_button_with_two_confirmed_frames() {
        let model = MODELS[1];
        let initial_reply = inbound(body(model.frame));
        let changed_reply = inbound(&body_with_bytes(
            model,
            &[
                (A3952_BUTTONS, A3952_ENABLE_LEFT_SINGLE_FLAG[2]),
                (A3952_BUTTONS + 1, A3952_ENABLE_LEFT_SINGLE[2]),
            ],
        ));
        let replay = Replay(VecDeque::from([
            (request(IDENTITY_COMMAND, &[]), None),
            (request(STATE_COMMAND, &[]), Some(initial_reply.clone())),
            (request(STATE_COMMAND, &[]), Some(initial_reply)),
            (
                request(BUTTON_CONFIGURATION_COMMAND, &A3952_ENABLE_LEFT_SINGLE),
                Some(inbound_command(BUTTON_CONFIGURATION_COMMAND, &[])),
            ),
            (
                request(BUTTON_ENABLED_COMMAND, &A3952_ENABLE_LEFT_SINGLE_FLAG),
                Some(inbound_command(BUTTON_ENABLED_COMMAND, &[])),
            ),
            (request(STATE_COMMAND, &[]), Some(changed_reply)),
        ]));
        let handle = SessionRunner::start(replay, target());
        ready(&handle).await;
        let CommandOutcome::Applied(state) = wait(
            handle
                .dispatch(SessionCommand::SetDualButtonAction {
                    button: DualButton::LeftSinglePress,
                    action: Some(6),
                })
                .expect("queue the enable"),
        )
        .await
        .expect("confirm the enable") else {
            panic!("expected a confirmed write")
        };
        assert_eq!(
            state.dual_button_action(DualButton::LeftSinglePress),
            Some(6)
        );
        assert_eq!(state.dual_button_action(DualButton::RightSinglePress), None);
        handle.close().await.expect("close virtual link");
    }

    #[tokio::test(start_paused = true)]
    async fn a_two_frame_enable_is_not_confirmed_by_the_action_frame_alone() {
        // The read-back reports the new action but the button is still disabled, so
        // the sequence must not be reported as applied.
        let model = MODELS[0];
        let action_only = body_with_byte(model, A3936_BUTTONS + 1, A3936_ENABLE_LEFT_SINGLE[2]);
        let handle = SessionRunner::start(StaticState { body: action_only }, target());
        ready(&handle).await;
        assert_eq!(
            wait(
                handle
                    .dispatch(SessionCommand::SetDualButtonAction {
                        button: DualButton::LeftSinglePress,
                        action: Some(6),
                    })
                    .expect("queue the enable"),
            )
            .await,
            Err(CommandError::ButtonMismatch {
                button: DualButton::LeftSinglePress,
                requested: Some(6),
                observed: None,
            })
        );
        handle.close().await.expect("close virtual link");
    }

    #[tokio::test(start_paused = true)]
    async fn a_disable_needs_the_enabled_flag_read_back() {
        // The `04 83` acknowledgement alone is not a confirmation: the fresh state
        // still reports the button enabled.
        let model = MODELS[0];
        let handle = SessionRunner::start(
            StaticState {
                body: body(model.frame).to_vec(),
            },
            target(),
        );
        ready(&handle).await;
        assert_eq!(
            wait(
                handle
                    .dispatch(SessionCommand::SetDualButtonAction {
                        button: DualButton::LeftDoublePress,
                        action: None,
                    })
                    .expect("queue the disable"),
            )
            .await,
            Err(CommandError::ButtonMismatch {
                button: DualButton::LeftDoublePress,
                requested: None,
                observed: Some(3),
            })
        );
        handle.close().await.expect("close virtual link");
    }

    #[tokio::test(start_paused = true)]
    async fn rejects_tws_dependent_writes_when_the_state_does_not_report_tws() {
        // An unrecognized TWS byte leaves the state readable, but neither a
        // button action nor the TWS cycle variant can be chosen from it.
        let model = MODELS[2];
        let unknown_tws = body_with_byte(model, 1, 0x02);
        let replay = Replay(VecDeque::from([
            (request(IDENTITY_COMMAND, &[]), None),
            (request(STATE_COMMAND, &[]), Some(inbound(&unknown_tws))),
        ]));
        let handle = SessionRunner::start(replay, target());
        let state = ready(&handle).await;
        assert_eq!(state.tws_status, None);
        assert_eq!(
            wait(
                handle
                    .dispatch(SessionCommand::SetDualButtonAction {
                        button: DualButton::LeftSinglePress,
                        action: Some(6),
                    })
                    .expect("queue the button write"),
            )
            .await,
            Err(CommandError::Unavailable)
        );
        assert_eq!(
            wait(
                handle
                    .dispatch(SessionCommand::SetAmbientSoundModeCycle(
                        AmbientSoundModeCycle {
                            noise_canceling: true,
                            transparency: false,
                            normal: true,
                        }
                    ))
                    .expect("queue the cycle write"),
            )
            .await,
            Err(CommandError::Unavailable)
        );
        assert_eq!(ready(&handle).await, state);
        handle.close().await.expect("close virtual link");
    }

    #[tokio::test(start_paused = true)]
    async fn rechecks_the_tws_state_before_sending_the_button_write() {
        // The command is accepted while the left double press reacts to both TWS
        // states, but the fresh read before the write reports a split pair where
        // the button is disabled in the disconnected half. The two-frame enable
        // then changes that half, not the connected one.
        let model = MODELS[0];
        let initial_reply = inbound(body(model.frame));
        let mut fresh_body = body(model.frame).to_vec();
        fresh_body[1] = 0;
        fresh_body[model.buttons + 4] = 0x01;
        let fresh = ModelDriver::A3936
            .decode_confirmed_state(&fresh_body)
            .expect("confirmed fresh state");
        assert_eq!(fresh.tws_status.map(|tws| tws.connected), Some(Some(false)));
        assert_eq!(fresh.dual_button_action(DualButton::LeftDoublePress), None);
        let mut after = fresh_body.clone();
        after[model.buttons + 4] = 0x11;
        after[model.buttons + 5] = 0x53;
        let replay = Replay(VecDeque::from([
            (request(IDENTITY_COMMAND, &[]), None),
            (request(STATE_COMMAND, &[]), Some(initial_reply)),
            (request(STATE_COMMAND, &[]), Some(inbound(&fresh_body))),
            (
                request(BUTTON_CONFIGURATION_COMMAND, &[0x00, 0x00, 0x53]),
                Some(inbound_command(BUTTON_CONFIGURATION_COMMAND, &[])),
            ),
            (
                request(BUTTON_ENABLED_COMMAND, &[0x00, 0x00, 0x11]),
                Some(inbound_command(BUTTON_ENABLED_COMMAND, &[])),
            ),
            (request(STATE_COMMAND, &[]), Some(inbound(&after))),
        ]));
        let handle = SessionRunner::start(replay, target());
        ready(&handle).await;
        let CommandOutcome::Applied(state) = wait(
            handle
                .dispatch(SessionCommand::SetDualButtonAction {
                    button: DualButton::LeftDoublePress,
                    action: Some(5),
                })
                .expect("queue the button write"),
        )
        .await
        .expect("confirm the button write") else {
            panic!("expected a confirmed write")
        };
        assert_eq!(
            state.dual_button_action(DualButton::LeftDoublePress),
            Some(5)
        );
        handle.close().await.expect("close virtual link");
    }

    #[tokio::test(start_paused = true)]
    async fn rejects_an_unsupported_button_action_before_sending_a_frame() {
        // The legacy A3936 double press offers `{0, 1, 2, 3, 4, 5, 6, 9}`.
        let model = MODELS[0];
        let replay = Replay(VecDeque::from([
            (request(IDENTITY_COMMAND, &[]), None),
            (
                request(STATE_COMMAND, &[]),
                Some(inbound(body(model.frame))),
            ),
        ]));
        let handle = SessionRunner::start(replay, target());
        let state = ready(&handle).await;
        let result = wait(
            handle
                .dispatch(SessionCommand::SetDualButtonAction {
                    button: DualButton::LeftDoublePress,
                    action: Some(7),
                })
                .expect("queue the button write"),
        )
        .await;
        assert_eq!(
            result,
            Err(CommandError::Model(ModelError::InvalidButtonWrite))
        );
        assert_eq!(ready(&handle).await, state);
        handle.close().await.expect("close virtual link");
    }

    #[tokio::test(start_paused = true)]
    async fn rejects_a_positioned_sound_mode_write_before_transmission() {
        for model in MODELS {
            let initial = inbound(body(model.frame));
            let replay = Replay(VecDeque::from([
                (request(IDENTITY_COMMAND, &[]), None),
                (request(STATE_COMMAND, &[]), Some(initial)),
            ]));
            let handle = SessionRunner::start(replay, target());
            ready(&handle).await;
            let result = wait(
                handle
                    .dispatch(SessionCommand::SetSoundMode(SoundModeSetting::NORMAL))
                    .expect("queue the typed rejection"),
            )
            .await;
            assert_eq!(
                result,
                Err(CommandError::Model(ModelError::InvalidSoundModeWrite))
            );
            handle.close().await.expect("close virtual link");
        }
    }

    #[tokio::test(start_paused = true)]
    async fn writes_the_family_equalizer_and_confirms_both_channels() {
        for (model, golden) in MODELS.into_iter().zip([
            A3936_EQUALIZER_WRITE,
            A3952_EQUALIZER_WRITE,
            A3968_EQUALIZER_WRITE,
        ]) {
            let initial_reply = inbound(body(model.frame));
            let changed_reply = inbound(&body_with_small_speakers(model));
            let replay = Replay(VecDeque::from([
                (request(IDENTITY_COMMAND, &[]), None),
                (request(STATE_COMMAND, &[]), Some(initial_reply.clone())),
                (request(STATE_COMMAND, &[]), Some(initial_reply)),
                (
                    request(EQUALIZER_COMMAND, &golden),
                    Some(inbound_command(EQUALIZER_COMMAND, &[])),
                ),
                (request(STATE_COMMAND, &[]), Some(changed_reply)),
            ]));
            let handle = SessionRunner::start(replay, target());
            ready(&handle).await;
            let CommandOutcome::Applied(state) = wait(
                handle
                    .dispatch(SessionCommand::ApplyQuickPreset(QuickPresetValues {
                        equalizer: Some(SMALL_SPEAKERS),
                        ..Default::default()
                    }))
                    .expect("queue the equalizer write"),
            )
            .await
            .expect("confirm the equalizer write") else {
                panic!("expected a confirmed write")
            };
            assert_eq!(state.equalizer, Some(SMALL_SPEAKERS), "{:?}", model.driver);
            assert_eq!(
                state.equalizer_right,
                Some(SMALL_SPEAKERS),
                "{:?}",
                model.driver
            );
            handle.close().await.expect("close virtual link");
        }
    }

    #[tokio::test(start_paused = true)]
    async fn a_family_equalizer_write_rejects_a_present_contradictory_second_channel() {
        // Only the first channel block reports the requested curve; the
        // recorded A3936 second channel stays present and keeps its previous
        // value, so the contradictory present block does not confirm the write.
        let model = MODELS[0];
        let mut left_only = body(model.frame).to_vec();
        left_only[model.equalizer - 2..model.equalizer]
            .copy_from_slice(&SMALL_SPEAKERS.preset_id.to_le_bytes());
        left_only[model.equalizer..model.equalizer + SMALL_SPEAKERS_BANDS.len()]
            .copy_from_slice(&SMALL_SPEAKERS_BANDS);
        left_only[model.hear_id] = 0;
        let handle = SessionRunner::start(StaticState { body: left_only }, target());
        ready(&handle).await;
        let result = wait(
            handle
                .dispatch(SessionCommand::ApplyQuickPreset(QuickPresetValues {
                    equalizer: Some(SMALL_SPEAKERS),
                    ..Default::default()
                }))
                .expect("queue the equalizer write"),
        )
        .await;
        assert!(
            matches!(result, Err(CommandError::EqualizerMismatch { .. })),
            "{result:?}"
        );
        handle.close().await.expect("close virtual link");
    }

    #[tokio::test(start_paused = true)]
    async fn confirms_the_a3936_equalizer_from_the_measured_first_channel() {
        // The recorded A3936 state reports both channel blocks; no measured
        // state with an absent second block or post-write capture exists. This
        // reconstructs the documented layout with the second block at the
        // absent marker (`FF`): the write must be admitted and confirmed from
        // the first channel alone. The replay lists exactly one `03 87`
        // exchange, and its close asserts every exchange ran.
        let model = MODELS[0];
        let initial = body_with_absent_second_channel(model);
        let applied = body_with_measured_first_channel(model);
        let initial_reply = inbound(&initial);
        let replay = Replay(VecDeque::from([
            (request(IDENTITY_COMMAND, &[]), None),
            (request(STATE_COMMAND, &[]), Some(initial_reply.clone())),
            (request(STATE_COMMAND, &[]), Some(initial_reply)),
            (
                request(EQUALIZER_COMMAND, &A3936_EQUALIZER_WRITE),
                Some(inbound_command(EQUALIZER_COMMAND, &[])),
            ),
            (request(STATE_COMMAND, &[]), Some(inbound(&applied))),
        ]));
        let handle = SessionRunner::start(replay, target());
        let ready_state = ready(&handle).await;
        assert_eq!(ready_state.equalizer_right, None);
        assert!(ready_state.equalizer_write_available());
        let CommandOutcome::Applied(state) = wait(
            handle
                .dispatch(SessionCommand::ApplyQuickPreset(QuickPresetValues {
                    equalizer: Some(SMALL_SPEAKERS),
                    ..Default::default()
                }))
                .expect("queue the equalizer write"),
        )
        .await
        .expect("confirm the a3936 write from the first channel") else {
            panic!("expected a confirmed write");
        };
        assert_eq!(state.equalizer_left, Some(SMALL_SPEAKERS));
        assert_eq!(state.equalizer_right, None);
        handle.close().await.expect("close virtual link");
    }

    #[tokio::test(start_paused = true)]
    async fn rejects_a_contradictory_second_channel_in_the_a3936_read_back() {
        // The recorded A3936 state reports both channel blocks; the reply
        // reconstructs the requested first channel and keeps a present second
        // block with a different curve. No post-write capture exists.
        let model = MODELS[0];
        let initial = body(model.frame).to_vec();
        let contradictory = body_with_contradictory_second_channel(model);
        let replay = Replay(equalizer_mismatch_exchanges(
            &A3936_EQUALIZER_WRITE,
            &initial,
            &contradictory,
        ));
        let handle = SessionRunner::start(replay, target());
        let ready_state = ready(&handle).await;
        assert!(ready_state.equalizer_write_available());
        let result = wait(
            handle
                .dispatch(SessionCommand::ApplyQuickPreset(QuickPresetValues {
                    equalizer: Some(SMALL_SPEAKERS),
                    ..Default::default()
                }))
                .expect("queue the equalizer write"),
        )
        .await;
        assert_eq!(
            result,
            Err(CommandError::EqualizerMismatch {
                requested: SMALL_SPEAKERS,
                observed_left: Some(SMALL_SPEAKERS),
                observed_right: Some(EqualizerSetting {
                    preset_id: SMALL_SPEAKERS.preset_id,
                    volume_adjustments: [0; 10],
                }),
            })
        );
        handle.close().await.expect("close virtual link");
    }

    #[tokio::test(start_paused = true)]
    async fn rejects_a_stale_first_channel_in_the_a3936_read_back() {
        // A stale first channel is never confirmed, even when the second block
        // is at the absent marker (`FF`).
        let model = MODELS[0];
        let initial = body(model.frame).to_vec();
        let stale = body_with_stale_first_channel(model);
        let replay = Replay(equalizer_mismatch_exchanges(
            &A3936_EQUALIZER_WRITE,
            &initial,
            &stale,
        ));
        let handle = SessionRunner::start(replay, target());
        ready(&handle).await;
        let result = wait(
            handle
                .dispatch(SessionCommand::ApplyQuickPreset(QuickPresetValues {
                    equalizer: Some(SMALL_SPEAKERS),
                    ..Default::default()
                }))
                .expect("queue the equalizer write"),
        )
        .await;
        assert_eq!(
            result,
            Err(CommandError::EqualizerMismatch {
                requested: SMALL_SPEAKERS,
                observed_left: Some(EqualizerSetting {
                    preset_id: SMALL_SPEAKERS.preset_id,
                    volume_adjustments: [-60; 10],
                }),
                observed_right: None,
            })
        );
        handle.close().await.expect("close virtual link");
    }

    #[tokio::test(start_paused = true)]
    async fn confirms_the_a3968_equalizer_from_the_measured_first_channel() {
        // The measured A3968 state reports the first equalizer channel and
        // leaves the second block at the absent marker (`FF`). The after-state
        // below is reconstructed from the recorded body at documented offsets;
        // no post-write capture exists. The replay lists exactly one `03 87`
        // exchange, and its close asserts every exchange ran.
        let model = MODELS[2];
        let initial = body(model.frame).to_vec();
        let applied = body_with_measured_first_channel(model);
        let initial_reply = inbound(&initial);
        let replay = Replay(VecDeque::from([
            (request(IDENTITY_COMMAND, &[]), None),
            (request(STATE_COMMAND, &[]), Some(initial_reply.clone())),
            (request(STATE_COMMAND, &[]), Some(initial_reply)),
            (
                request(EQUALIZER_COMMAND, &A3968_EQUALIZER_WRITE),
                Some(inbound_command(EQUALIZER_COMMAND, &[])),
            ),
            (request(STATE_COMMAND, &[]), Some(inbound(&applied))),
        ]));
        let handle = SessionRunner::start(replay, target());
        let ready_state = ready(&handle).await;
        assert_eq!(ready_state.equalizer_right, None);
        assert!(ready_state.equalizer_write_available());
        let CommandOutcome::Applied(state) = wait(
            handle
                .dispatch(SessionCommand::ApplyQuickPreset(QuickPresetValues {
                    equalizer: Some(SMALL_SPEAKERS),
                    ..Default::default()
                }))
                .expect("queue the equalizer write"),
        )
        .await
        .expect("confirm the a3968 write from the first channel") else {
            panic!("expected a confirmed write");
        };
        assert_eq!(state.equalizer_left, Some(SMALL_SPEAKERS));
        assert_eq!(state.equalizer_right, None);
        handle.close().await.expect("close virtual link");
    }

    #[tokio::test(start_paused = true)]
    async fn rejects_contradictory_and_stale_equalizer_read_backs_for_the_a3952_a3968_family() {
        // The measured A3952 and A3968 states leave the second equalizer block
        // absent (`FF`). Each reply below reconstructs the recorded body with
        // the documented offsets patched; no post-write capture exists. The
        // replay holds one `03 87` exchange: a missing or repeated frame fails.
        for (model, golden) in MODELS
            .into_iter()
            .zip([
                A3936_EQUALIZER_WRITE,
                A3952_EQUALIZER_WRITE,
                A3968_EQUALIZER_WRITE,
            ])
            .skip(1)
        {
            let initial = body(model.frame).to_vec();
            for (read_back, observed_left, observed_right) in [
                (
                    body_with_contradictory_second_channel(model),
                    SMALL_SPEAKERS,
                    Some(EqualizerSetting {
                        preset_id: SMALL_SPEAKERS.preset_id,
                        volume_adjustments: [0; 10],
                    }),
                ),
                (
                    body_with_stale_first_channel(model),
                    EqualizerSetting {
                        preset_id: SMALL_SPEAKERS.preset_id,
                        volume_adjustments: [-60; 10],
                    },
                    None,
                ),
            ] {
                let replay = Replay(equalizer_mismatch_exchanges(&golden, &initial, &read_back));
                let handle = SessionRunner::start(replay, target());
                ready(&handle).await;
                let result = wait(
                    handle
                        .dispatch(SessionCommand::ApplyQuickPreset(QuickPresetValues {
                            equalizer: Some(SMALL_SPEAKERS),
                            ..Default::default()
                        }))
                        .expect("queue the equalizer write"),
                )
                .await;
                assert_eq!(
                    result,
                    Err(CommandError::EqualizerMismatch {
                        requested: SMALL_SPEAKERS,
                        observed_left: Some(observed_left),
                        observed_right,
                    }),
                    "{:?}",
                    model.driver
                );
                handle.close().await.expect("close virtual link");
            }
        }
    }

    #[tokio::test(start_paused = true)]
    async fn refuses_a_family_equalizer_write_while_tws_is_disconnected() {
        // The legacy setting handler does not write the equalizer while the earbuds
        // are disconnected; the request is refused before a frame is sent.
        let model = MODELS[0];
        let mut disconnected = body(model.frame).to_vec();
        disconnected[1] = 0;
        let replay = Replay(VecDeque::from([
            (request(IDENTITY_COMMAND, &[]), None),
            (request(STATE_COMMAND, &[]), Some(inbound(&disconnected))),
            (request(STATE_COMMAND, &[]), Some(inbound(&disconnected))),
        ]));
        let handle = SessionRunner::start(replay, target());
        ready(&handle).await;
        assert_eq!(
            wait(
                handle
                    .dispatch(SessionCommand::ApplyQuickPreset(QuickPresetValues {
                        equalizer: Some(SMALL_SPEAKERS),
                        ..Default::default()
                    }))
                    .expect("queue the equalizer write"),
            )
            .await,
            Err(CommandError::Model(ModelError::InvalidEqualizerWrite))
        );
        handle.close().await.expect("close virtual link");
    }

    #[tokio::test(start_paused = true)]
    async fn rejects_an_unwritable_family_equalizer_curve_before_transmission() {
        let model = MODELS[0];
        let initial = inbound(body(model.frame));
        let replay = Replay(VecDeque::from([
            (request(IDENTITY_COMMAND, &[]), None),
            (request(STATE_COMMAND, &[]), Some(initial)),
        ]));
        let handle = SessionRunner::start(replay, target());
        ready(&handle).await;
        let invalid = EqualizerSetting {
            preset_id: 0,
            volume_adjustments: [0, 0, 0, 0, 0, 0, 0, 0, 0, i16::MAX],
        };
        assert_eq!(
            wait(
                handle
                    .dispatch(SessionCommand::ApplyQuickPreset(QuickPresetValues {
                        equalizer: Some(invalid),
                        ..Default::default()
                    }))
                    .expect("queue the typed rejection"),
            )
            .await,
            Err(CommandError::Model(ModelError::InvalidEqualizerWrite))
        );
        handle.close().await.expect("close virtual link");
    }

    #[tokio::test(start_paused = true)]
    async fn an_unrecognized_state_is_read_only() {
        let mut malformed = body(A3936_FRAME).to_vec();
        malformed[A3936_SOUND_MODE_FIELDS.start] = 0x03;
        let replay = Replay(VecDeque::from([
            (request(IDENTITY_COMMAND, &[]), None),
            (request(STATE_COMMAND, &[]), Some(inbound(&malformed))),
        ]));
        let handle = SessionRunner::start(replay, target());
        let view = tokio::time::timeout(Duration::from_secs(10), handle.confirmed_view())
            .await
            .expect("identity and state deadline")
            .expect("read-only view");
        assert_eq!(
            view.connection,
            ConnectionState::Unidentified(UnidentifiedState {
                model: Some(ModelDriver::A3936),
                reason: UnidentifiedReason::IncompatibleState,
            })
        );
        assert_eq!(
            handle
                .dispatch(SessionCommand::SetAmbientSoundMode(
                    SoundMode::NoiseCanceling,
                ))
                .err(),
            Some(DispatchError::ReadOnly)
        );
        handle.close().await.expect("close the read-only link");
    }

    #[tokio::test(start_paused = true)]
    async fn a_truncated_liberty_3_pro_state_is_not_confirmed() {
        let truncated = &body(A3952_FRAME)[..141];
        let replay = Replay(VecDeque::from([
            (request(IDENTITY_COMMAND, &[]), None),
            (request(STATE_COMMAND, &[]), Some(inbound(truncated))),
        ]));
        let handle = SessionRunner::start(replay, target());
        let view = tokio::time::timeout(Duration::from_secs(10), handle.confirmed_view())
            .await
            .expect("identity and state deadline")
            .expect("read-only view");
        assert_eq!(
            view.connection,
            ConnectionState::Unidentified(UnidentifiedState {
                model: Some(ModelDriver::A3952),
                reason: UnidentifiedReason::IncompatibleState,
            })
        );
        handle.close().await.expect("close the read-only link");
    }

    #[tokio::test(start_paused = true)]
    async fn reads_the_short_liberty_3_pro_layout_the_legacy_writer_produces() {
        let short = &body(A3952_FRAME)[..140];
        let state = ModelDriver::A3952
            .decode_confirmed_state(short)
            .expect("confirmed short layout");
        assert_eq!(
            state.ambient_sound_mode_cycle,
            Some(AmbientSoundModeCycleState::Shared(
                openscl4_session::AmbientSoundModeCycle {
                    noise_canceling: true,
                    transparency: true,
                    normal: false,
                }
            ))
        );
        let replay = Replay(VecDeque::from([
            (request(IDENTITY_COMMAND, &[]), None),
            (request(STATE_COMMAND, &[]), Some(inbound(short))),
        ]));
        let handle = SessionRunner::start(replay, target());
        assert_eq!(ready(&handle).await, state);
        handle.close().await.expect("close virtual link");
    }

    /// A transport that answers every state read with one fixed body and every
    /// write with an empty acknowledgement. The identity probe stays unanswered,
    /// so the session discovers the model from the state, as on the recorded
    /// family.
    struct StaticState {
        body: Vec<u8>,
    }

    struct StaticLink {
        body: std::sync::Arc<Vec<u8>>,
    }

    struct StaticTx {
        body: std::sync::Arc<Vec<u8>>,
        replies: tokio::sync::mpsc::UnboundedSender<Bytes>,
    }

    struct StaticRx(tokio::sync::mpsc::UnboundedReceiver<Bytes>);

    #[async_trait::async_trait]
    impl openscl4_transport::TransportProvider for StaticState {
        async fn connect(
            &self,
            _target: &ConnectTarget,
        ) -> Result<Box<dyn openscl4_transport::TransportLink>, openscl4_transport::TransportError>
        {
            Ok(Box::new(StaticLink {
                body: std::sync::Arc::new(self.body.clone()),
            }))
        }
    }

    impl openscl4_transport::TransportLink for StaticLink {
        fn split(
            self: Box<Self>,
        ) -> (
            Box<dyn openscl4_transport::LinkTx>,
            Box<dyn openscl4_transport::LinkRx>,
        ) {
            let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
            (
                Box::new(StaticTx {
                    body: self.body,
                    replies: tx,
                }),
                Box::new(StaticRx(rx)),
            )
        }
    }

    #[async_trait::async_trait]
    impl openscl4_transport::LinkTx for StaticTx {
        async fn send(&mut self, request: Bytes) -> Result<(), openscl4_transport::TransportError> {
            let mut decoder = openscl4_protocol::FrameDecoder::default();
            decoder.push(&request);
            while let Ok(Some(frame)) = decoder.next_frame() {
                let reply = match frame.command {
                    // The family identity is not recorded; the session probes the
                    // state after the identity deadline.
                    IDENTITY_COMMAND => continue,
                    STATE_COMMAND if frame.body.is_empty() => {
                        encode_frame(Direction::Inbound, STATE_COMMAND, &self.body)
                    }
                    // The captured states enable multipoint and no peer-list
                    // capture exists for these models: answer the conditional
                    // startup read with one empty page.
                    PEERS_COMMAND if frame.body.is_empty() => {
                        encode_frame(Direction::Inbound, PEERS_COMMAND, &[1, 1])
                    }
                    _ => encode_frame(Direction::Inbound, frame.command, &[]),
                }
                .map_err(|_| openscl4_transport::TransportError::Closed)?;
                self.replies
                    .send(reply)
                    .map_err(|_| openscl4_transport::TransportError::Closed)?;
            }
            Ok(())
        }

        async fn close(&mut self) {}
    }

    #[async_trait::async_trait]
    impl openscl4_transport::LinkRx for StaticRx {
        async fn recv(&mut self) -> Result<Bytes, openscl4_transport::TransportError> {
            self.0
                .recv()
                .await
                .ok_or(openscl4_transport::TransportError::Closed)
        }
    }

    fn body_with_mode(model: Model, mode: SoundMode) -> Vec<u8> {
        let mut changed = body(model.frame).to_vec();
        changed[model.sound_modes] = wire(mode);
        changed
    }

    /// The recorded state with one documented offset changed.
    fn body_with_byte(model: Model, offset: usize, value: u8) -> Vec<u8> {
        let mut changed = body(model.frame).to_vec();
        changed[offset] = value;
        changed
    }

    fn body_with_gaming(model: Model, enabled: bool) -> Vec<u8> {
        let mut changed = body(model.frame).to_vec();
        changed[openscl4_models::A3936_GAMING_MODE] = u8::from(enabled);
        changed
    }

    fn body_with_auto_power_off(model: Model, enabled: u8, duration: u8) -> Vec<u8> {
        let mut changed = body(model.frame).to_vec();
        changed[model.auto_power_off] = enabled;
        changed[model.auto_power_off + 1] = duration;
        changed
    }

    /// The recorded state with several documented offsets changed.
    fn body_with_bytes(model: Model, changes: &[(usize, u8)]) -> Vec<u8> {
        let mut changed = body(model.frame).to_vec();
        for (offset, value) in changes {
            changed[*offset] = *value;
        }
        changed
    }

    /// The recorded state after the legacy equalizer write: both channel blocks
    /// carry the requested curve, the preset id is the requested one and hear id
    /// is disabled. Only documented offsets change.
    fn body_with_small_speakers(model: Model) -> Vec<u8> {
        let mut changed = body(model.frame).to_vec();
        changed[model.equalizer - 2..model.equalizer]
            .copy_from_slice(&SMALL_SPEAKERS.preset_id.to_le_bytes());
        changed[model.equalizer..model.equalizer + SMALL_SPEAKERS_BANDS.len()]
            .copy_from_slice(&SMALL_SPEAKERS_BANDS);
        changed[model.equalizer + SMALL_SPEAKERS_BANDS.len()
            ..model.equalizer + 2 * SMALL_SPEAKERS_BANDS.len()]
            .copy_from_slice(&SMALL_SPEAKERS_BANDS);
        changed[model.hear_id] = 0;
        changed
    }

    /// The recorded state with its second equalizer block set to the absent
    /// marker (`FF`). This reconstructs the documented layout; no measured
    /// A3936 state with an absent second block exists and no post-write capture
    /// exists for this family.
    fn body_with_absent_second_channel(model: Model) -> Vec<u8> {
        let mut changed = body(model.frame).to_vec();
        changed[model.equalizer + SMALL_SPEAKERS_BANDS.len()
            ..model.equalizer + 2 * SMALL_SPEAKERS_BANDS.len()]
            .fill(0xff);
        changed
    }

    /// The reconstructed read-back with the requested curve on the first
    /// channel and the second block absent (`FF`). Derived from the recorded
    /// body at documented offsets; not a post-write capture.
    fn body_with_measured_first_channel(model: Model) -> Vec<u8> {
        let mut changed = body(model.frame).to_vec();
        changed[model.equalizer - 2..model.equalizer]
            .copy_from_slice(&SMALL_SPEAKERS.preset_id.to_le_bytes());
        changed[model.equalizer..model.equalizer + SMALL_SPEAKERS_BANDS.len()]
            .copy_from_slice(&SMALL_SPEAKERS_BANDS);
        changed[model.equalizer + SMALL_SPEAKERS_BANDS.len()
            ..model.equalizer + 2 * SMALL_SPEAKERS_BANDS.len()]
            .fill(0xff);
        changed[model.hear_id] = 0;
        changed
    }

    /// The reconstructed read-back with the requested curve on the first
    /// channel and a present second block carrying a different curve.
    fn body_with_contradictory_second_channel(model: Model) -> Vec<u8> {
        let mut changed = body(model.frame).to_vec();
        changed[model.equalizer - 2..model.equalizer]
            .copy_from_slice(&SMALL_SPEAKERS.preset_id.to_le_bytes());
        changed[model.equalizer..model.equalizer + SMALL_SPEAKERS_BANDS.len()]
            .copy_from_slice(&SMALL_SPEAKERS_BANDS);
        changed[model.equalizer + SMALL_SPEAKERS_BANDS.len()
            ..model.equalizer + 2 * SMALL_SPEAKERS_BANDS.len()]
            .copy_from_slice(&[0x78; 10]);
        changed[model.hear_id] = 0;
        changed
    }

    /// The reconstructed read-back with a stale first channel and the second
    /// block absent (`FF`).
    fn body_with_stale_first_channel(model: Model) -> Vec<u8> {
        let mut changed = body(model.frame).to_vec();
        changed[model.equalizer - 2..model.equalizer]
            .copy_from_slice(&SMALL_SPEAKERS.preset_id.to_le_bytes());
        changed[model.equalizer..model.equalizer + SMALL_SPEAKERS_BANDS.len()]
            .copy_from_slice(&[0x3c; 10]);
        changed[model.equalizer + SMALL_SPEAKERS_BANDS.len()
            ..model.equalizer + 2 * SMALL_SPEAKERS_BANDS.len()]
            .fill(0xff);
        changed[model.hear_id] = 0;
        changed
    }

    /// A replay whose single `03 87` exchange is followed by read-backs that
    /// never satisfy the channel contract until the confirmation deadline.
    fn equalizer_mismatch_exchanges(
        golden: &[u8],
        initial: &[u8],
        read_back: &[u8],
    ) -> VecDeque<(Bytes, Option<Bytes>)> {
        let initial_reply = inbound(initial);
        let mut exchanges = VecDeque::from([
            (request(IDENTITY_COMMAND, &[]), None),
            (request(STATE_COMMAND, &[]), Some(initial_reply.clone())),
            (request(STATE_COMMAND, &[]), Some(initial_reply)),
            (
                request(EQUALIZER_COMMAND, golden),
                Some(inbound_command(EQUALIZER_COMMAND, &[])),
            ),
        ]);
        exchanges.extend(
            std::iter::repeat_with(|| (request(STATE_COMMAND, &[]), Some(inbound(read_back))))
                .take(RETRIES_UNTIL_DEADLINE),
        );
        exchanges
    }

    async fn ready(handle: &SessionHandle) -> DeviceState {
        let view = tokio::time::timeout(Duration::from_secs(3), handle.confirmed_view())
            .await
            .expect("sync deadline")
            .expect("confirmed state");
        let ConnectionState::Ready(state) = view.connection else {
            panic!("expected a confirmed state");
        };
        state
    }

    async fn wait(pending: PendingCommand) -> CommandResult {
        tokio::time::timeout(Duration::from_secs(10), pending.wait())
            .await
            .expect("command deadline")
    }

    fn target() -> ConnectTarget {
        ConnectTarget {
            service: None,
            mac: RedactedMac::from_octets([0; 6]),
        }
    }

    fn request(command: [u8; 2], body: &[u8]) -> Bytes {
        encode_frame(Direction::Outbound, command, body).expect("outbound frame")
    }

    fn inbound(body: &[u8]) -> Bytes {
        inbound_command(STATE_COMMAND, body)
    }

    fn inbound_command(command: [u8; 2], body: &[u8]) -> Bytes {
        encode_frame(Direction::Inbound, command, body).expect("inbound frame")
    }
}

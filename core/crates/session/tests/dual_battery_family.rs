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
        A3968_AUTO_POWER_OFF, A3968_BUTTONS, A3968_SOUND_MODE_FIELDS, AmbientSoundModeCycle,
        AutoPowerOffSetting, BUTTON_CONFIGURATION_COMMAND, Button, ModelError,
        SOUND_MODE_CYCLE_COMMAND,
    };
    use openscl4_protocol::{Direction, encode_frame};
    use openscl4_session::{
        CommandError, CommandOutcome, CommandResult, ConnectionState, DeviceState, DispatchError,
        ModelDriver, PendingCommand, SessionCommand, SessionHandle, SessionRunner, SoundMode,
        SoundModeCycle, SoundModeSetting, UnidentifiedReason, UnidentifiedState,
    };
    use openscl4_transport::{ConnectTarget, RedactedMac};

    use super::capture_replay::Replay;

    // Reference wire opcodes from the legacy fixtures and packet builders.
    const IDENTITY_COMMAND: [u8; 2] = [0x01, 0x05];
    const STATE_COMMAND: [u8; 2] = [0x01, 0x01];
    const SOUND_MODE_COMMAND: [u8; 2] = [0x06, 0x81];
    const AUTO_POWER_OFF_COMMAND: [u8; 2] = [0x01, 0x86];
    const GAMING_MODE_COMMAND: [u8; 2] = [0x01, 0x87];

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
            .expect("confirm the ambient change");
            assert_eq!(changed.sound_mode, Some(target_mode));
            assert_eq!(changed.battery, initial_state.battery);

            let CommandOutcome::Applied(restored) = wait(
                handle
                    .dispatch(SessionCommand::SetAmbientSoundMode(original))
                    .expect("queue the restore"),
            )
            .await
            .expect("confirm the restore");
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
        .expect("confirm transparency");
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
        .expect("confirm gaming mode");
        assert_eq!(enabled.gaming_mode, Some(true));

        let CommandOutcome::Applied(disabled) = wait(
            handle
                .dispatch(SessionCommand::SetGamingMode(false))
                .expect("queue the restore"),
        )
        .await
        .expect("confirm the restore");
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
            .expect("confirm disable");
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
            .expect("confirm enable");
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
            let cycle = SoundModeCycle {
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
            .expect("confirm the cycle write");
            assert_eq!(
                state.ambient_sound_mode_cycle,
                Some(AmbientSoundModeCycle::Shared(cycle))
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
        let enabled = SoundModeCycle {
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
        .expect("confirm the TWS cycle write");
        assert_eq!(
            state.ambient_sound_mode_cycle,
            Some(AmbientSoundModeCycle::Tws {
                enabled,
                disconnected: SoundModeCycle {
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
                    .dispatch(SessionCommand::SetButtonAction {
                        button: Button::LeftDoublePress,
                        action: Some(5),
                    })
                    .expect("queue the button write"),
            )
            .await
            .expect("confirm the button write");
            assert_eq!(state.button_action(Button::LeftDoublePress), Some(5));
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
                .dispatch(SessionCommand::SetButtonAction {
                    button: Button::LeftSinglePress,
                    action: None,
                })
                .expect("queue the disable"),
        )
        .await
        .expect("confirm the disable");
        assert_eq!(state.button_action(Button::LeftSinglePress), None);
        assert_eq!(state.button_action(Button::RightSinglePress), Some(6));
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
                    .dispatch(SessionCommand::SetButtonAction {
                        button: Button::LeftSinglePress,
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
                    .dispatch(SessionCommand::SetAmbientSoundModeCycle(SoundModeCycle {
                        noise_canceling: true,
                        transparency: false,
                        normal: true,
                    }))
                    .expect("queue the cycle write"),
            )
            .await,
            Err(CommandError::Unavailable)
        );
        assert_eq!(ready(&handle).await, state);
        handle.close().await.expect("close virtual link");
    }

    #[tokio::test(start_paused = true)]
    async fn rejects_a_button_action_for_a_disabled_button_before_sending_a_frame() {
        // The recorded A3936 single press is disabled; enabling it needs the
        // separate `04 83` write, so the incomplete change is not sent.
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
        assert_eq!(state.button_action(Button::LeftSinglePress), None);
        assert_eq!(
            wait(
                handle
                    .dispatch(SessionCommand::SetButtonAction {
                        button: Button::LeftSinglePress,
                        action: Some(6),
                    })
                    .expect("queue the button write"),
            )
            .await,
            Err(CommandError::Unavailable)
        );
        assert_eq!(ready(&handle).await, state);
        handle.close().await.expect("close virtual link");
    }

    #[tokio::test(start_paused = true)]
    async fn rechecks_the_tws_state_before_sending_the_button_write() {
        // The command is accepted while the left double press reacts to both
        // TWS states, but the fresh read before the write reports a split pair
        // where the button is disabled, so no incomplete write is sent.
        let model = MODELS[0];
        let initial_reply = inbound(body(model.frame));
        let mut fresh_body = body(model.frame).to_vec();
        fresh_body[1] = 0;
        fresh_body[model.buttons + 4] = 0x01;
        let fresh = ModelDriver::A3936
            .decode_confirmed_state(&fresh_body)
            .expect("confirmed fresh state");
        assert_eq!(fresh.tws_status.map(|tws| tws.connected), Some(false));
        assert_eq!(fresh.button_action(Button::LeftDoublePress), None);
        let replay = Replay(VecDeque::from([
            (request(IDENTITY_COMMAND, &[]), None),
            (request(STATE_COMMAND, &[]), Some(initial_reply)),
            (request(STATE_COMMAND, &[]), Some(inbound(&fresh_body))),
        ]));
        let handle = SessionRunner::start(replay, target());
        ready(&handle).await;
        let result = wait(
            handle
                .dispatch(SessionCommand::SetButtonAction {
                    button: Button::LeftDoublePress,
                    action: Some(5),
                })
                .expect("queue the button write"),
        )
        .await;
        assert_eq!(
            result,
            Err(CommandError::Model(ModelError::InvalidButtonWrite))
        );
        assert_eq!(ready(&handle).await, fresh);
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
                .dispatch(SessionCommand::SetButtonAction {
                    button: Button::LeftDoublePress,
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
    async fn rejects_an_equalizer_preset_before_transmission() {
        for model in MODELS {
            let initial = inbound(body(model.frame));
            let replay = Replay(VecDeque::from([
                (request(IDENTITY_COMMAND, &[]), None),
                (request(STATE_COMMAND, &[]), Some(initial)),
            ]));
            let handle = SessionRunner::start(replay, target());
            let state = ready(&handle).await;
            let preset = openscl4_session::QuickPresetValues {
                equalizer: state.equalizer,
                ..Default::default()
            };
            let result = wait(
                handle
                    .dispatch(SessionCommand::ApplyQuickPreset(preset))
                    .expect("queue the typed rejection"),
            )
            .await;
            assert_eq!(
                result,
                Err(CommandError::Model(ModelError::InvalidEqualizerWrite))
            );
            assert_eq!(
                handle.set_eq_live(openscl4_session::EqualizerSetting {
                    preset_id: 0,
                    volume_adjustments: [0; 10],
                }),
                Err(DispatchError::UnsupportedEqualizer)
            );
            handle.close().await.expect("close virtual link");
        }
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
    async fn a_truncated_liberty_4_state_is_not_confirmed() {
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
    async fn reads_the_short_liberty_4_layout_the_legacy_writer_produces() {
        let short = &body(A3952_FRAME)[..140];
        let state = ModelDriver::A3952
            .decode_confirmed_state(short)
            .expect("confirmed short layout");
        assert_eq!(
            state.ambient_sound_mode_cycle,
            Some(AmbientSoundModeCycle::Shared(
                openscl4_session::SoundModeCycle {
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

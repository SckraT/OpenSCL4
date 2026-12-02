#![forbid(unsafe_code)]

#[cfg(test)]
#[path = "support/capture_replay.rs"]
mod capture_replay;

#[cfg(test)]
mod tests {
    use std::{collections::VecDeque, time::Duration};

    use bytes::Bytes;
    use openscl4_models::{FamilyButton, FamilyButtonConfiguration, HostDevice, ModelError, d1301};
    use openscl4_protocol::{Direction, encode_frame};
    use openscl4_session::{
        AutoPowerOffSetting, Button, CommandError, CommandOutcome, CommandResult, ConnectionState,
        D1301Setting, DeviceState, Gesture, IoStage, ModelDriver, PendingCommand, SessionCommand,
        SessionError, SessionHandle, SessionRunner, SoundMode,
    };
    use openscl4_transport::{ConnectTarget, RedactedMac};
    use openscl4_transport_mock::VirtualA3062;

    use super::capture_replay::{Exchange, Replay};

    const IDENTITY_COMMAND: [u8; 2] = [0x01, 0x05];
    const STATE_COMMAND: [u8; 2] = [0x01, 0x01];

    /// The captured D1301 sleep states with the measured serial masked and the
    /// checksum recomputed. See `core/data/d1301-sleep-reference.json`.
    const POST_SLEEP_PAUSE: &[u8] = include_bytes!("../../../data/d1301-post-sleep-pause.bin");

    /// Captured body of the legacy driver's `settings_match_soundcore_app` state.
    ///
    /// Source: `lib/src/devices/soundcore/d1301.rs::tests::settings_match_soundcore_app`.
    /// The serial is already the synthetic `1301000000000000` value that masks
    /// the measured identifier; the checksum is recomputed by the frame encoder.
    /// The legacy test asserts the decoded setting values against the official
    /// app, so this fixture ties the new decoder to that expectation:
    /// firmware 81.00, tap controls enabled, listening-mode and noise-canceling
    /// prompts on, the other prompt flags off, and the button table
    /// left double = ChangeMode, right double = PlayPause,
    /// left triple = VolumeUp, right triple = VolumeUp.
    const LEGACY_CAPTURED_STATE: [u8; d1301::STATE_LENGTH] = [
        1, 1, 9, 9, 56, 49, 46, 48, 48, 56, 49, 46, 48, 48, 49, 51, 48, 49, 48, 48, 48, 48, 48, 48,
        48, 48, 48, 48, 48, 48, 223, 186, 112, 217, 191, 144, 48, 49, 46, 48, 48, 0, 0, 0, 0, 6,
        221, 102, 0, 0, 255, 255, 255, 255, 255, 255, 255, 255, 0, 30, 0, 1, 255, 255, 255, 0, 0,
        0, 0, 0, 50, 17, 1, 0, 6, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1, 203, 49, 61, 0, 0, 0, 0, 0, 2,
        2, 1, 128, 0, 0, 0, 0, 0, 0, 4, 3, 2, 128, 0, 0, 0, 0, 0, 0, 4, 4, 3, 128, 0, 0, 0, 0, 0,
        0, 4, 5, 4, 128, 0, 0, 0, 0, 0, 0, 4, 1, 0, 0, 1, 8, 0, 0, 0, 1, 1, 0, 0, 1, 1, 0,
    ];

    /// One D1301 flag whose write is a single byte confirmed by a fresh state.
    #[derive(Clone, Copy)]
    struct FlagCase {
        label: &'static str,
        command: [u8; 2],
        /// Body offset the flag occupies in the measured `01 01` layout.
        offset: usize,
        /// The wire value the captured baseline reports.
        current: bool,
        /// The value this case writes.
        requested: bool,
        /// The wire byte the requested value encodes, if the flag is inverted.
        wire: fn(bool) -> u8,
        command_variant: fn(bool) -> SessionCommand,
        observed: fn(DeviceState) -> Option<bool>,
    }

    fn wire_flag(enabled: bool) -> u8 {
        u8::from(enabled)
    }

    fn wire_inverted(enabled: bool) -> u8 {
        u8::from(!enabled)
    }

    fn obs_tap_enabled(state: DeviceState) -> Option<bool> {
        state.settings.buttons_enabled
    }

    fn obs_low_battery_prompt(state: DeviceState) -> Option<bool> {
        state.settings.low_battery_prompt
    }

    fn obs_auto_power_off_prompt(state: DeviceState) -> Option<bool> {
        state.settings.auto_power_off_prompt
    }

    fn obs_listening_mode_prompt(state: DeviceState) -> Option<bool> {
        state.settings.listening_mode_prompt
    }

    fn obs_incoming_calls(state: DeviceState) -> Option<bool> {
        state.settings.incoming_calls_during_bluetooth_mode
    }

    fn obs_noise_canceling_prompt(state: DeviceState) -> Option<bool> {
        state.settings.noise_canceling_prompt
    }

    /// The D1301 settings of the `d1301_tap_controls_disabled` and prompt
    /// registrations, in the order of their bulk-state offsets.
    ///
    /// Commands come from `lib/src/devices/soundcore/d1301/modules/flags.rs`;
    /// offsets come from the parse order of
    /// `lib/src/devices/soundcore/d1301/packets/inbound/state_update.rs`.
    /// The tap-controls flag is inverted: the legacy `ButtonsEnabled` setting is
    /// backed by `TapControlsDisabled`, so enabled writes a zero wire byte.
    const FLAG_CASES: [FlagCase; 6] = [
        FlagCase {
            label: "tap controls",
            command: d1301::TAP_CONTROLS_DISABLED_COMMAND,
            offset: d1301::TAP_CONTROLS_DISABLED,
            current: true,
            requested: false,
            wire: wire_inverted,
            command_variant: SessionCommand::SetButtonsEnabled,
            observed: obs_tap_enabled,
        },
        FlagCase {
            label: "low battery prompt",
            command: d1301::LOW_BATTERY_PROMPT_COMMAND,
            offset: d1301::LOW_BATTERY_PROMPT,
            current: false,
            requested: true,
            wire: wire_flag,
            command_variant: SessionCommand::SetLowBatteryPrompt,
            observed: obs_low_battery_prompt,
        },
        FlagCase {
            label: "auto power off prompt",
            command: d1301::AUTO_POWER_OFF_PROMPT_COMMAND,
            offset: d1301::AUTO_POWER_OFF_PROMPT,
            current: false,
            requested: true,
            wire: wire_flag,
            command_variant: SessionCommand::SetAutoPowerOffPrompt,
            observed: obs_auto_power_off_prompt,
        },
        FlagCase {
            label: "listening mode prompt",
            command: d1301::LISTENING_MODE_PROMPT_COMMAND,
            offset: d1301::LISTENING_MODE_PROMPT,
            current: true,
            requested: false,
            wire: wire_flag,
            command_variant: SessionCommand::SetListeningModePrompt,
            observed: obs_listening_mode_prompt,
        },
        FlagCase {
            label: "incoming calls",
            command: d1301::INCOMING_CALLS_DURING_BLUETOOTH_MODE_COMMAND,
            offset: d1301::INCOMING_CALLS_DURING_BLUETOOTH_MODE,
            current: false,
            requested: true,
            wire: wire_flag,
            command_variant: SessionCommand::SetIncomingCallsDuringBluetoothMode,
            observed: obs_incoming_calls,
        },
        FlagCase {
            label: "noise canceling prompt",
            command: d1301::NOISE_CANCELING_PROMPT_COMMAND,
            offset: d1301::NOISE_CANCELING_PROMPT,
            current: true,
            requested: false,
            wire: wire_flag,
            command_variant: SessionCommand::SetNoiseCancelingPrompt,
            observed: obs_noise_canceling_prompt,
        },
    ];

    #[test]
    fn decodes_the_legacy_captured_flags_and_button_table() {
        let state = decode(&LEGACY_CAPTURED_STATE);
        assert_eq!(
            state.firmware_left.map(|firmware| firmware.to_string()),
            Some("81.00".to_owned())
        );
        assert_eq!(state.tws_connected, Some(true));
        assert_eq!(state.host_device, Some(HostDevice::Right));
        assert_eq!(state.listening_mode, Some(d1301::ListeningMode::Bluetooth));
        assert_eq!(state.settings.buttons_enabled, Some(true));
        assert_eq!(state.settings.low_battery_prompt, Some(false));
        assert_eq!(state.settings.auto_power_off_prompt, Some(false));
        assert_eq!(state.settings.listening_mode_prompt, Some(true));
        assert_eq!(
            state.settings.incoming_calls_during_bluetooth_mode,
            Some(false)
        );
        assert_eq!(state.settings.noise_canceling_prompt, Some(true));

        // The values the legacy driver test asserts against the official app.
        let buttons = state.family_buttons.expect("captured button table");
        assert_button(buttons, FamilyButton::LeftDoublePress, 13, 13); // ChangeMode
        assert_button(buttons, FamilyButton::RightDoublePress, 6, 6); // PlayPause
        assert_button(buttons, FamilyButton::LeftTriplePress, 0, 0); // VolumeUp
        assert_button(buttons, FamilyButton::RightTriplePress, 0, 0); // VolumeUp

        // The observed view of each new setting comes from the confirmed state.
        assert_eq!(
            D1301Setting::ListeningModePrompt(false).observed(state),
            Some(D1301Setting::ListeningModePrompt(true))
        );
        assert_eq!(
            D1301Setting::IncomingCallsDuringBluetoothMode(true).observed(state),
            Some(D1301Setting::IncomingCallsDuringBluetoothMode(false))
        );
    }

    #[test]
    fn decodes_the_published_capture_with_the_same_flags_and_buttons() {
        let body = state_body(POST_SLEEP_PAUSE);
        assert_eq!(body.len(), d1301::STATE_LENGTH);
        let state = decode(&body);
        assert_eq!(state.tws_connected, Some(true));
        assert_eq!(state.host_device, Some(HostDevice::Right));
        assert_eq!(state.settings.buttons_enabled, Some(true));
        assert_eq!(state.settings.low_battery_prompt, Some(false));
        assert_eq!(state.settings.auto_power_off_prompt, Some(false));
        assert_eq!(state.settings.listening_mode_prompt, Some(true));
        assert_eq!(
            state.settings.incoming_calls_during_bluetooth_mode,
            Some(false)
        );
        assert_eq!(state.settings.noise_canceling_prompt, Some(true));

        // The measured capture reports [0xDD, 0x88, 0x11, 0x00]: both halves
        // carry the same action of the legacy table.
        let buttons = state.family_buttons.expect("captured button table");
        assert_button(buttons, FamilyButton::LeftDoublePress, 13, 13);
        assert_button(buttons, FamilyButton::RightDoublePress, 8, 8);
        assert_button(buttons, FamilyButton::LeftTriplePress, 1, 1);
        assert_button(buttons, FamilyButton::RightTriplePress, 0, 0);
    }

    #[test]
    fn the_legacy_registration_uses_the_measured_command_bytes() {
        // Every value below is the decimal byte of the legacy
        // `FlagConfiguration::set_command` registrations:
        // auto power off prompt 16/158, listening mode prompt 16/159,
        // incoming calls 16/117, tap controls disabled 16/148,
        // noise canceling prompt 16/119, low battery prompt 16/130.
        assert_eq!(d1301::AUTO_POWER_OFF_PROMPT_COMMAND, [0x10, 0x9E]);
        assert_eq!(d1301::LISTENING_MODE_PROMPT_COMMAND, [0x10, 0x9F]);
        assert_eq!(
            d1301::INCOMING_CALLS_DURING_BLUETOOTH_MODE_COMMAND,
            [0x10, 0x75]
        );
        assert_eq!(d1301::TAP_CONTROLS_DISABLED_COMMAND, [0x10, 0x94]);
        assert_eq!(d1301::NOISE_CANCELING_PROMPT_COMMAND, [0x10, 0x77]);
        assert_eq!(d1301::LOW_BATTERY_PROMPT_COMMAND, [0x10, 0x82]);
        // The shared button commands the legacy registration builds with.
        assert_eq!(d1301::BUTTON_ACTION_COMMAND, [0x04, 0x81]);
        assert_eq!(d1301::BUTTON_RESET_COMMAND, [0x04, 0x82]);
        // The legacy `BUTTON_ACTIONS` table: volume up/down, previous/next
        // song, play-pause, noise canceling and change mode.
        assert_eq!(d1301::BUTTON_ACTION_IDS, [0, 1, 2, 3, 6, 8, 13]);
        // Each write is a single byte and the prompts are not inverted.
        assert_eq!(
            D1301Setting::ListeningModePrompt(true).command().to_vec(),
            [0x10, 0x9F]
        );
        assert_eq!(
            D1301Setting::ListeningModePrompt(false).write_body(),
            vec![0]
        );
        assert_eq!(
            D1301Setting::NoiseCancelingPrompt(true).write_body(),
            vec![1]
        );
        assert_eq!(
            D1301Setting::IncomingCallsDuringBluetoothMode(true).write_body(),
            vec![1]
        );
        assert_eq!(D1301Setting::AutoPowerOffPrompt(true).write_body(), vec![1]);
    }

    #[test]
    fn rejects_a_state_whose_tws_host_byte_is_not_measured() {
        let mut body = LEGACY_CAPTURED_STATE;
        body[0] = 2;
        assert_eq!(
            ModelDriver::D1301.decode_confirmed_state(&body),
            None,
            "the legacy parser rejects a host byte outside the two measured sides"
        );
    }

    #[tokio::test(start_paused = true)]
    async fn confirms_the_tap_controls_flag_from_a_fresh_state_read() {
        let initial = state_body(POST_SLEEP_PAUSE);
        let disabled = with_byte(&initial, d1301::TAP_CONTROLS_DISABLED, 1);
        let mut exchanges = initial_exchanges(&initial);
        // Disable every tap control: the legacy inverted flag writes one.
        exchanges.push_back((request(STATE_COMMAND, &[]), Some(state_frame(&initial))));
        exchanges.push_back((
            request(d1301::TAP_CONTROLS_DISABLED_COMMAND, &[1]),
            Some(inbound(d1301::TAP_CONTROLS_DISABLED_COMMAND, &[])),
        ));
        exchanges.push_back((request(STATE_COMMAND, &[]), Some(state_frame(&disabled))));
        // Restore them: the enabled setting writes a zero.
        exchanges.push_back((request(STATE_COMMAND, &[]), Some(state_frame(&disabled))));
        exchanges.push_back((
            request(d1301::TAP_CONTROLS_DISABLED_COMMAND, &[0]),
            Some(inbound(d1301::TAP_CONTROLS_DISABLED_COMMAND, &[])),
        ));
        exchanges.push_back((request(STATE_COMMAND, &[]), Some(state_frame(&initial))));

        let handle = SessionRunner::start(Replay(exchanges), target());
        let state = ready(&handle).await;
        assert_eq!(state.settings.buttons_enabled, Some(true));

        let turned_off = applied(
            wait(
                handle
                    .dispatch(SessionCommand::SetButtonsEnabled(false))
                    .expect("queue the disabled tap controls"),
            )
            .await
            .expect("confirm the disabled tap controls"),
        );
        assert_eq!(turned_off.settings.buttons_enabled, Some(false));

        let turned_on = applied(
            wait(
                handle
                    .dispatch(SessionCommand::SetButtonsEnabled(true))
                    .expect("queue the enabled tap controls"),
            )
            .await
            .expect("confirm the enabled tap controls"),
        );
        assert_eq!(turned_on.settings.buttons_enabled, Some(true));
        handle.close().await.expect("close the virtual link");
    }

    #[tokio::test(start_paused = true)]
    async fn confirms_each_prompt_from_a_fresh_state_read() {
        let initial = state_body(POST_SLEEP_PAUSE);
        for case in FLAG_CASES {
            confirm_flag(case, &initial, true).await;
        }
    }

    #[tokio::test(start_paused = true)]
    async fn a_prompt_write_is_confirmed_from_state_alone_when_no_acknowledgement_arrives() {
        // The legacy flag registration sends these writes with
        // `send_without_response` and confirms them by polling the state.
        let prompt = FLAG_CASES[3];
        assert_eq!(prompt.label, "listening mode prompt");
        confirm_flag(prompt, &state_body(POST_SLEEP_PAUSE), false).await;
    }

    #[tokio::test(start_paused = true)]
    async fn an_unrecognized_prompt_flag_is_a_typed_refusal_before_the_frame() {
        let initial = state_body(POST_SLEEP_PAUSE);
        for case in FLAG_CASES {
            let mut unrecognized = initial.clone();
            unrecognized[case.offset] = 0x7f;
            let exchanges = VecDeque::from([
                (request(IDENTITY_COMMAND, &[]), None),
                (
                    request(STATE_COMMAND, &[]),
                    Some(state_frame(&unrecognized)),
                ),
                // The write's fresh read sees the same unrecognized byte and
                // the session refuses; no frame is sent.
                (
                    request(STATE_COMMAND, &[]),
                    Some(state_frame(&unrecognized)),
                ),
            ]);
            let handle = SessionRunner::start(Replay(exchanges), target());
            ready(&handle).await;
            let result = wait(
                handle
                    .dispatch((case.command_variant)(case.requested))
                    .expect("queue the refused flag"),
            )
            .await;
            // The shared inverted buttons-enabled and low battery prompt
            // settings keep their own typed refusal; the D1301 prompt settings
            // share the sleep-setting refusal.
            let expected = match case.offset {
                d1301::TAP_CONTROLS_DISABLED => ModelError::InvalidButtonsEnabledWrite,
                d1301::LOW_BATTERY_PROMPT => ModelError::InvalidLowBatteryPromptWrite,
                _ => ModelError::InvalidSleepSettingWrite,
            };
            assert_eq!(result, Err(CommandError::Model(expected)), "{}", case.label);
            handle.close().await.expect("close the virtual link");
        }
    }

    #[tokio::test(start_paused = true)]
    async fn confirms_a_button_action_in_the_connected_tws_half() {
        let initial = state_body(POST_SLEEP_PAUSE);
        // The captured bytes are [0xDD, 0x88, 0x11, 0x00]; both halves carry
        // the same action, so the connected write keeps `0xD` in the high half.
        let changed = with_byte(&initial, d1301::BUTTONS.start, 0xd6);
        let exchanges = button_exchanges(&initial, &changed, [0x00, 0x00, 0xd6]);
        let handle = SessionRunner::start(Replay(exchanges), target());
        ready(&handle).await;
        let outcome = applied(
            wait(
                handle
                    .dispatch(SessionCommand::SetFamilyButtonAction {
                        button: FamilyButton::LeftDoublePress,
                        action: Some(6),
                    })
                    .expect("queue the button action"),
            )
            .await
            .expect("confirm the button action"),
        );
        let buttons = outcome.family_buttons.expect("confirmed button table");
        // PlayPause in the connected half, the separated half is preserved.
        assert_button(buttons, FamilyButton::LeftDoublePress, 6, 13);
        handle.close().await.expect("close the virtual link");
    }

    #[tokio::test(start_paused = true)]
    async fn confirms_a_button_action_in_the_disconnected_tws_half() {
        let initial = with_byte(&state_body(POST_SLEEP_PAUSE), d1301::TWS_CONNECTED, 0);
        // While the earbuds are separated the legacy builder replaces the high
        // nibble: PreviousSong (2) with the connected VolumeUp (0) kept in the
        // low nibble would be 0x20; the captured low half is ChangeMode (13).
        let changed = with_byte(&initial, d1301::BUTTONS.start, 0x2d);
        let exchanges = button_exchanges(&initial, &changed, [0x00, 0x00, 0x2d]);
        let handle = SessionRunner::start(Replay(exchanges), target());
        let state = ready(&handle).await;
        assert_eq!(state.tws_connected, Some(false));
        let outcome = applied(
            wait(
                handle
                    .dispatch(SessionCommand::SetFamilyButtonAction {
                        button: FamilyButton::LeftDoublePress,
                        action: Some(2),
                    })
                    .expect("queue the button action"),
            )
            .await
            .expect("confirm the separated-half action"),
        );
        let buttons = outcome.family_buttons.expect("confirmed button table");
        assert_button(buttons, FamilyButton::LeftDoublePress, 13, 2);
        handle.close().await.expect("close the virtual link");
    }

    #[tokio::test(start_paused = true)]
    async fn the_triple_press_gesture_uses_the_legacy_wire_id() {
        let initial = state_body(POST_SLEEP_PAUSE);
        // Left triple press is `0x11`; its wire id is 5 and NextSong is 3, so
        // the connected write byte is 0x13.
        let changed = with_byte(&initial, d1301::BUTTONS.start + 2, 0x13);
        let exchanges = button_exchanges(&initial, &changed, [0x00, 0x05, 0x13]);
        let handle = SessionRunner::start(Replay(exchanges), target());
        ready(&handle).await;
        let outcome = applied(
            wait(
                handle
                    .dispatch(SessionCommand::SetFamilyButtonAction {
                        button: FamilyButton::LeftTriplePress,
                        action: Some(3),
                    })
                    .expect("queue the triple press action"),
            )
            .await
            .expect("confirm the triple press action"),
        );
        let buttons = outcome.family_buttons.expect("confirmed button table");
        assert_button(buttons, FamilyButton::LeftTriplePress, 3, 1);
        handle.close().await.expect("close the virtual link");
    }

    #[tokio::test(start_paused = true)]
    async fn disables_a_button_with_the_legacy_sentinel_action() {
        let initial = state_body(POST_SLEEP_PAUSE);
        // The legacy registration has no enabled byte; a disabled button is the
        // 0xF action of the selected half. 0xDF keeps ChangeMode in the high
        // half and writes the sentinel into the low half.
        let changed = with_byte(&initial, d1301::BUTTONS.start, 0xdf);
        let exchanges = button_exchanges(&initial, &changed, [0x00, 0x00, 0xdf]);
        let handle = SessionRunner::start(Replay(exchanges), target());
        ready(&handle).await;
        let outcome = applied(
            wait(
                handle
                    .dispatch(SessionCommand::SetFamilyButtonAction {
                        button: FamilyButton::LeftDoublePress,
                        action: None,
                    })
                    .expect("queue the disabled button"),
            )
            .await
            .expect("confirm the disabled button"),
        );
        let buttons = outcome.family_buttons.expect("confirmed button table");
        assert_button(buttons, FamilyButton::LeftDoublePress, 0x0f, 13);
        handle.close().await.expect("close the virtual link");
    }

    #[tokio::test(start_paused = true)]
    async fn refuses_a_button_write_when_the_tws_status_is_unrecognized() {
        let initial = with_byte(&state_body(POST_SLEEP_PAUSE), d1301::TWS_CONNECTED, 2);
        // The confirmed state cannot select a button action half, so the command
        // is refused from that state before any further frame.
        let exchanges = initial_exchanges(&initial);
        let handle = SessionRunner::start(Replay(exchanges), target());
        let state = ready(&handle).await;
        assert_eq!(state.tws_connected, None);
        let result = wait(
            handle
                .dispatch(SessionCommand::SetFamilyButtonAction {
                    button: FamilyButton::LeftDoublePress,
                    action: Some(6),
                })
                .expect("queue the button action"),
        )
        .await;
        assert_eq!(
            result,
            Err(CommandError::Model(ModelError::InvalidButtonWrite))
        );
        handle.close().await.expect("close the virtual link");
    }

    #[tokio::test(start_paused = true)]
    async fn refuses_a_button_outside_the_legacy_registration_before_reading_the_state() {
        // The action 4 (ambient sound mode) and the single-press gesture are not
        // in the D1301 legacy registration, so the command is rejected when it
        // is dequeued; the initial exchanges are the only frames.
        let exchanges = initial_exchanges(&state_body(POST_SLEEP_PAUSE));
        let handle = SessionRunner::start(Replay(exchanges), target());
        ready(&handle).await;
        for (button, action) in [
            (FamilyButton::LeftDoublePress, Some(4)),
            (FamilyButton::LeftSinglePress, Some(6)),
        ] {
            let result = wait(
                handle
                    .dispatch(SessionCommand::SetFamilyButtonAction { button, action })
                    .expect("queue the rejected button"),
            )
            .await;
            assert_eq!(
                result,
                Err(CommandError::Model(ModelError::InvalidButtonWrite)),
                "{button:?}"
            );
        }
        handle.close().await.expect("close the virtual link");
    }

    #[tokio::test(start_paused = true)]
    async fn refuses_a_button_whose_reported_action_is_unknown() {
        // An action outside the legacy table cannot confirm a write: the
        // decoder leaves that one button entry unknown while the other buttons
        // stay readable.
        let mut initial = state_body(POST_SLEEP_PAUSE);
        initial[d1301::BUTTONS.start] = 0x44;
        let exchanges = initial_exchanges(&initial);
        let handle = SessionRunner::start(Replay(exchanges), target());
        ready(&handle).await;
        let result = wait(
            handle
                .dispatch(SessionCommand::SetFamilyButtonAction {
                    button: FamilyButton::LeftDoublePress,
                    action: Some(6),
                })
                .expect("queue the button action"),
        )
        .await;
        assert_eq!(
            result,
            Err(CommandError::Model(ModelError::InvalidButtonWrite))
        );
        handle.close().await.expect("close the virtual link");
    }

    #[tokio::test(start_paused = true)]
    async fn resets_buttons_on_the_device_acknowledgement() {
        let initial = state_body(POST_SLEEP_PAUSE);
        let mut exchanges = initial_exchanges(&initial);
        exchanges.push_back((request(STATE_COMMAND, &[]), Some(state_frame(&initial))));
        exchanges.push_back((
            request(d1301::BUTTON_RESET_COMMAND, &[]),
            Some(inbound(d1301::BUTTON_RESET_COMMAND, &[])),
        ));
        // The reset has no readable value; the acknowledgement is the
        // confirmation, so the command then re-reads the state and reports the
        // fresh snapshot as accepted.
        exchanges.push_back((request(STATE_COMMAND, &[]), Some(state_frame(&initial))));
        let handle = SessionRunner::start(Replay(exchanges), target());
        ready(&handle).await;
        let outcome = wait(
            handle
                .dispatch(SessionCommand::ResetButtons)
                .expect("queue the reset"),
        )
        .await
        .expect("accept the acknowledged reset");
        let accepted = match outcome {
            CommandOutcome::Accepted(state) => state,
            other => panic!("expected an accepted reset, got {other:?}"),
        };
        assert_eq!(accepted.family_buttons, decode(&initial).family_buttons);
        handle.close().await.expect("close the virtual link");
    }

    #[tokio::test(start_paused = true)]
    async fn a_missed_reset_acknowledgement_is_not_accepted() {
        let initial = state_body(POST_SLEEP_PAUSE);
        let mut exchanges = initial_exchanges(&initial);
        exchanges.push_back((request(STATE_COMMAND, &[]), Some(state_frame(&initial))));
        // The reset frame receives no acknowledgement and the command reaches
        // its receive deadline; a state read never turns that into a success.
        exchanges.push_back((request(d1301::BUTTON_RESET_COMMAND, &[]), None));
        let handle = SessionRunner::start(Replay(exchanges), target());
        ready(&handle).await;
        let result = wait(
            handle
                .dispatch(SessionCommand::ResetButtons)
                .expect("queue the reset"),
        )
        .await;
        assert_eq!(
            result,
            Err(CommandError::Unconfirmed(SessionError::Timeout(
                IoStage::Receive
            )))
        );
        handle.close().await.expect("close the virtual link");
    }

    #[tokio::test(start_paused = true)]
    async fn rejects_the_remaining_operations_on_a_model_that_does_not_register_them() {
        let handle = SessionRunner::start(VirtualA3062, target());
        ready(&handle).await;
        for (command, error) in [
            (
                SessionCommand::SetListeningModePrompt(true),
                ModelError::InvalidSleepSettingWrite,
            ),
            (
                SessionCommand::SetNoiseCancelingPrompt(true),
                ModelError::InvalidSleepSettingWrite,
            ),
            (
                SessionCommand::SetIncomingCallsDuringBluetoothMode(true),
                ModelError::InvalidSleepSettingWrite,
            ),
            (
                SessionCommand::SetAutoPowerOffPrompt(true),
                ModelError::InvalidSleepSettingWrite,
            ),
            (
                SessionCommand::SetButtonsEnabled(true),
                ModelError::InvalidButtonsEnabledWrite,
            ),
            (
                SessionCommand::SetFamilyButtonAction {
                    button: FamilyButton::LeftDoublePress,
                    action: Some(6),
                },
                ModelError::InvalidButtonWrite,
            ),
            (SessionCommand::ResetButtons, ModelError::InvalidButtonReset),
        ] {
            assert_eq!(
                wait(
                    handle
                        .dispatch(command)
                        .expect("queue the rejected operation")
                )
                .await,
                Err(CommandError::Model(error)),
                "{command:?}"
            );
        }
        handle.close().await.expect("close the virtual link");
    }

    #[tokio::test(start_paused = true)]
    async fn writes_are_available_in_both_listening_modes_and_connection_states() {
        // The legacy driver registers every one of these flags unconditionally,
        // so the confirmed state admits the write in both listening modes and in
        // both connection states. The D1301 availability that does exist is the
        // per-byte confirmation checked above; a mode-dependent gate would need
        // its own measured evidence.
        for listening_mode in [0, 1] {
            for tws_connected in [1, 0] {
                let mut initial = state_body(POST_SLEEP_PAUSE);
                initial[d1301::LISTENING_MODE] = listening_mode;
                initial[d1301::TWS_CONNECTED] = tws_connected;
                let decoded = decode(&initial);
                assert_eq!(
                    decoded.listening_mode.map(d1301::ListeningMode::wire),
                    Some(listening_mode)
                );
                assert_eq!(decoded.tws_connected, Some(tws_connected == 1));
                for case in FLAG_CASES {
                    confirm_flag(case, &initial, true).await;
                }
            }
        }
    }

    #[tokio::test(start_paused = true)]
    async fn rejects_the_generic_settings_the_d1301_driver_does_not_register() {
        // The legacy D1301 registration has no equalizer, sound modes, gaming
        // mode, touch tone, wearing detection, LDAC, dual connections, spatial
        // audio, case features, limiter, prompt-extension or volume surface.
        // Each command is rejected before any frame by the model capability
        // gate, so the confirmed state is preserved.
        let exchanges = initial_exchanges(&state_body(POST_SLEEP_PAUSE));
        let handle = SessionRunner::start(Replay(exchanges), target());
        ready(&handle).await;
        for (command, error) in [
            (
                SessionCommand::SetAmbientSoundMode(SoundMode::Normal),
                ModelError::InvalidSoundModeWrite,
            ),
            (
                SessionCommand::SetGamingMode(true),
                ModelError::InvalidGamingModeWrite,
            ),
            (
                SessionCommand::SetTouchTone(true),
                ModelError::InvalidTouchToneWrite,
            ),
            (
                SessionCommand::SetWearingDetection(true),
                ModelError::InvalidWearingDetectionWrite,
            ),
            (SessionCommand::SetLdac(true), ModelError::InvalidLdacWrite),
            (
                SessionCommand::SetDualConnections(true),
                ModelError::InvalidDualConnectionsWrite,
            ),
            (
                SessionCommand::SetVoicePrompt(true),
                ModelError::InvalidVoicePromptWrite,
            ),
            (
                SessionCommand::SetAutoPowerOff(AutoPowerOffSetting::Disabled),
                ModelError::InvalidAutoPowerOffWrite,
            ),
            (
                SessionCommand::SetAutoPlayPause(true),
                ModelError::InvalidAutoPlayPauseWrite,
            ),
            (
                SessionCommand::SetBatteryAlert(true),
                ModelError::InvalidBatteryAlertWrite,
            ),
            (
                SessionCommand::SetWearingTone(true),
                ModelError::InvalidWearingToneWrite,
            ),
            (
                SessionCommand::SetAmbientSoundPrompt(true),
                ModelError::InvalidAmbientSoundPromptWrite,
            ),
            (
                SessionCommand::SetDolbyAudio(true),
                ModelError::InvalidDolbyAudioWrite,
            ),
            (
                SessionCommand::SetSideTone(true),
                ModelError::InvalidSideToneWrite,
            ),
            (
                SessionCommand::SetPressSensitivity(0),
                ModelError::InvalidPressSensitivityWrite,
            ),
            (
                SessionCommand::SetLimitHighVolume {
                    enabled: false,
                    db_limit: 75,
                },
                ModelError::InvalidLimitHighVolumeWrite,
            ),
            (
                SessionCommand::SetSoundLeakCompensation(true),
                ModelError::InvalidSoundLeakCompensationWrite,
            ),
            (SessionCommand::PowerOff, ModelError::InvalidPowerOffAction),
            // The D1301 registers its four gestures through the family layout;
            // the older paired-action command is not its write path.
            (
                SessionCommand::SetButtonAction {
                    button: Button::Left,
                    gesture: Gesture::Double,
                    action: Some(6),
                },
                ModelError::InvalidButtonWrite,
            ),
        ] {
            assert_eq!(
                wait(
                    handle
                        .dispatch(command)
                        .expect("queue the unsupported setting")
                )
                .await,
                Err(CommandError::Model(error)),
                "{command:?}"
            );
        }
        handle.close().await.expect("close the virtual link");
    }

    // ----- helpers -----

    /// Builds the outbound body of a button write and its confirming read-back.
    fn button_exchanges(initial: &[u8], changed: &[u8], wire_body: [u8; 3]) -> VecDeque<Exchange> {
        let mut exchanges = initial_exchanges(initial);
        exchanges.push_back((request(STATE_COMMAND, &[]), Some(state_frame(initial))));
        exchanges.push_back((
            request(d1301::BUTTON_ACTION_COMMAND, &wire_body),
            Some(inbound(d1301::BUTTON_ACTION_COMMAND, &[])),
        ));
        exchanges.push_back((request(STATE_COMMAND, &[]), Some(state_frame(changed))));
        exchanges
    }

    /// Confirms one flag write against a fresh state read.
    async fn confirm_flag(case: FlagCase, initial: &[u8], acknowledge: bool) {
        let decoded = decode(initial);
        assert_eq!(
            (case.observed)(decoded),
            Some(case.current),
            "{} baseline",
            case.label
        );
        let wire = (case.wire)(case.requested);
        let changed = with_byte(initial, case.offset, wire);
        let mut exchanges = initial_exchanges(initial);
        exchanges.push_back((request(STATE_COMMAND, &[]), Some(state_frame(initial))));
        exchanges.push_back((
            request(case.command, &[wire]),
            acknowledge.then(|| inbound(case.command, &[])),
        ));
        exchanges.push_back((request(STATE_COMMAND, &[]), Some(state_frame(&changed))));
        let handle = SessionRunner::start(Replay(exchanges), target());
        let state = ready(&handle).await;
        assert_eq!(
            (case.observed)(state),
            Some(case.current),
            "{} confirmed baseline",
            case.label
        );
        let outcome = wait(
            handle
                .dispatch((case.command_variant)(case.requested))
                .expect("queue the flag write"),
        )
        .await
        .expect("confirm the flag write");
        let applied = applied(outcome);
        assert_eq!(
            (case.observed)(applied),
            Some(case.requested),
            "{} confirmed value",
            case.label
        );
        handle.close().await.expect("close the virtual link");
    }

    fn initial_exchanges(body: &[u8]) -> VecDeque<Exchange> {
        VecDeque::from([
            (request(IDENTITY_COMMAND, &[]), None),
            (request(STATE_COMMAND, &[]), Some(state_frame(body))),
        ])
    }

    fn assert_button(
        buttons: FamilyButtonConfiguration,
        button: FamilyButton,
        connected: u8,
        disconnected: u8,
    ) {
        let status = buttons.status(button).expect("reported button");
        assert_eq!(status.action(true), connected, "{button:?} connected half");
        assert_eq!(
            status.action(false),
            disconnected,
            "{button:?} disconnected half"
        );
    }

    fn decode(body: &[u8]) -> DeviceState {
        assert_eq!(body.len(), d1301::STATE_LENGTH);
        ModelDriver::D1301
            .decode_confirmed_state(body)
            .expect("confirmed D1301 state")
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

    fn inbound(command: [u8; 2], body: &[u8]) -> Bytes {
        encode_frame(Direction::Inbound, command, body).expect("inbound frame")
    }

    fn state_frame(body: &[u8]) -> Bytes {
        inbound(STATE_COMMAND, body)
    }

    fn state_body(fixture: &[u8]) -> Vec<u8> {
        assert_eq!(fixture[5..7], STATE_COMMAND);
        fixture[9..fixture.len() - 1].to_vec()
    }

    fn with_byte(body: &[u8], offset: usize, value: u8) -> Vec<u8> {
        let mut updated = body.to_vec();
        updated[offset] = value;
        updated
    }

    fn applied(outcome: CommandOutcome) -> DeviceState {
        match outcome {
            CommandOutcome::Applied(state) => state,
            other => panic!("expected an applied state write, got {other:?}"),
        }
    }
}

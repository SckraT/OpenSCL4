#![forbid(unsafe_code)]

#[cfg(test)]
#[path = "support/capture_replay.rs"]
mod capture_replay;

#[cfg(test)]
mod tests {
    use std::{collections::VecDeque, time::Duration};

    use bytes::Bytes;
    use openscl4_models::{ModelError, d1301};
    use openscl4_protocol::{Direction, encode_frame};
    use openscl4_session::{
        Alarm, AlarmRepeat, AlarmWakeUpTune, AutoStopTimer, AutoStopTimerSetting, CommandError,
        CommandOutcome, CommandResult, ConnectionState, D1301Setting, DeviceState, ListeningMode,
        ModelDriver, PendingCommand, PostSleepAudio, SessionCommand, SessionHandle, SessionRunner,
    };
    use openscl4_transport::{ConnectTarget, RedactedMac};
    use openscl4_transport_mock::{VirtualA3062, VirtualD1301};

    use super::capture_replay::Replay;

    const IDENTITY_COMMAND: [u8; 2] = [0x01, 0x05];
    const STATE_COMMAND: [u8; 2] = [0x01, 0x01];
    const SLEEP_CONTROL_COMMAND: [u8; 2] = [0x15, 0x85];
    const AUTO_SWITCH_COMMAND: [u8; 2] = [0x15, 0x8F];
    const LISTENING_MODE_COMMAND: [u8; 2] = [0x01, 0xA9];
    const DEFAULT_LISTENING_MODE_COMMAND: [u8; 2] = [0x10, 0x95];
    const NOISE_CANCELING_COMMAND: [u8; 2] = [0x06, 0x87];

    /// Captured D1301 sleep states with the serial masked and the checksum
    /// recomputed. See `core/data/d1301-sleep-reference.json`.
    const POST_SLEEP_PAUSE: &[u8] = include_bytes!("../../../data/d1301-post-sleep-pause.bin");
    const POST_SLEEP_PLAY_LOCAL: &[u8] =
        include_bytes!("../../../data/d1301-post-sleep-play-local.bin");

    /// Reference outbound frames from `core/data/d1301-sleep-reference.json`.
    /// The sleep bodies come from the legacy builders; the session compares the
    /// whole frame byte for byte, including the frame checksum.
    const SET_POST_SLEEP_PAUSE: &[u8] = b"\x08\xee\0\0\0\x15\x85\x0e\0\xff\xff\xff\x00\x9b";
    const SET_POST_SLEEP_PLAY_LOCAL: &[u8] = b"\x08\xee\0\0\0\x15\x85\x0e\0\xff\xff\xff\x01\x9c";
    const SET_AUTO_SWITCH_OFF: &[u8] = b"\x08\xee\0\0\0\x15\x8f\x0b\0\x00\xa5";
    const SET_AUTO_SWITCH_ON: &[u8] = b"\x08\xee\0\0\0\x15\x8f\x0b\0\x01\xa6";
    const SET_LISTENING_MODE_LOCAL: &[u8] = b"\x08\xee\0\0\0\x01\xa9\x0b\0\x01\xac";
    const SET_DEFAULT_LISTENING_MODE_LOCAL: &[u8] = b"\x08\xee\0\0\0\x10\x95\x0b\0\x01\xa7";
    const SET_NOISE_CANCELING_ON: &[u8] = b"\x08\xee\0\0\0\x06\x87\x0b\0\x01\x8f";
    const SET_NOISE_CANCELING_OFF: &[u8] = b"\x08\xee\0\0\0\x06\x87\x0b\0\x00\x8e";

    /// Targeted D1301 reads and writes from `core/data/d1301-sleep-reference.json`.
    const REQUEST_AUTO_STOP_TIMER: &[u8] = b"\x08\xee\0\0\0\x15\x03\x0a\0\x18";
    const REQUEST_ALARMS: &[u8] = b"\x08\xee\0\0\0\x14\x01\x0a\0\x15";
    /// The timer body from the legacy builder: enable flag, little-endian
    /// minutes and the `01` unidentified byte of the published report.
    const SET_AUTO_STOP_TIMER: &[u8] = b"\x08\xee\0\0\0\x15\x85\x0e\0\x01\x2d\x00\x01\xcd";
    /// The captured `14 81` update of slot 0 and the `14 82` delete of slot 1.
    const SET_ALARM_UPDATE: &[u8] =
        b"\x08\xee\0\0\0\x14\x81\x12\0\x00\x01\xd1\x01\x00\x01\x32\x05\xa8";
    const DELETE_ALARM_ONE: &[u8] = b"\x08\xee\0\0\0\x14\x82\x0b\0\x01\x98";

    const AUTO_STOP_TIMER: &[u8] = include_bytes!("../../../data/d1301-auto-stop-timer.bin");
    /// The published timer report with the timer enabled for 45 minutes; the
    /// duration bytes are patched and the checksum recomputed.
    const AUTO_STOP_TIMER_ENABLED: &[u8] =
        include_bytes!("../../../data/d1301-auto-stop-timer-enabled.bin");
    const ALARMS_EMPTY: &[u8] = include_bytes!("../../../data/d1301-alarms-empty.bin");
    const ALARMS_FILLED: &[u8] = include_bytes!("../../../data/d1301-alarms-filled.bin");
    const ALARMS_CHANGED: &[u8] = include_bytes!("../../../data/d1301-alarms-changed.bin");
    /// The published filled list without its last record.
    const ALARMS_AFTER_DELETE: &[u8] =
        include_bytes!("../../../data/d1301-alarms-after-delete.bin");

    #[tokio::test(start_paused = true)]
    async fn reads_the_captured_sleep_state_after_an_unavailable_identity_probe() {
        let replay = Replay(VecDeque::from([
            (request(IDENTITY_COMMAND, &[]), None),
            (
                request(STATE_COMMAND, &[]),
                Some(state_frame(&state_body(POST_SLEEP_PAUSE))),
            ),
        ]));
        let handle = SessionRunner::start(replay, target());
        let state = ready(&handle).await;
        assert_eq!(state.model, ModelDriver::D1301);
        assert_eq!(state.battery.left, Some(100));
        assert_eq!(state.battery.right, Some(100));
        assert_eq!(
            state.firmware_left.map(|firmware| firmware.to_string()),
            Some("01.91".to_owned())
        );
        assert_eq!(state.listening_mode, Some(ListeningMode::Bluetooth));
        assert_eq!(state.default_listening_mode, Some(ListeningMode::Bluetooth));
        assert_eq!(state.noise_canceling, Some(false));
        assert_eq!(
            state.sleep_audio.map(|sleep| (sleep.enabled, sleep.action)),
            Some((Some(true), PostSleepAudio::Pause))
        );
        assert_eq!(state.sound_mode, None);
        handle.close().await.expect("close the virtual link");
    }

    #[tokio::test(start_paused = true)]
    async fn confirms_each_sleep_setting_from_a_fresh_state_response() {
        let initial = state_body(POST_SLEEP_PAUSE);
        let play_local = state_body(POST_SLEEP_PLAY_LOCAL);
        let mut exchanges = VecDeque::new();
        // The identity probe has no measured reply, so the session falls back
        // to the verified state read.
        exchanges.push_back((request(IDENTITY_COMMAND, &[]), None));
        exchanges.push_back((request(STATE_COMMAND, &[]), Some(state_frame(&initial))));

        let mut current = initial.clone();
        let mut step = |expected: &'static [u8], command: [u8; 2], next: Vec<u8>| {
            exchanges.push_back((request(STATE_COMMAND, &[]), Some(state_frame(&current))));
            exchanges.push_back((Bytes::from_static(expected), Some(inbound(command, &[]))));
            exchanges.push_back((request(STATE_COMMAND, &[]), Some(state_frame(&next))));
            current = next;
        };

        // The two bodies of command 15 85 keep the timer fields untouched.
        step(
            SET_POST_SLEEP_PLAY_LOCAL,
            SLEEP_CONTROL_COMMAND,
            play_local.clone(),
        );
        step(SET_POST_SLEEP_PAUSE, SLEEP_CONTROL_COMMAND, initial.clone());
        // The enable flag is separate from the retained action.
        step(
            SET_AUTO_SWITCH_OFF,
            AUTO_SWITCH_COMMAND,
            with_byte(&initial, d1301::AUTO_SWITCH_ONCE_ASLEEP, 0),
        );
        step(SET_AUTO_SWITCH_ON, AUTO_SWITCH_COMMAND, initial.clone());
        // The remaining confirmed sleep settings are single-byte writes.
        let local_listening = with_byte(&initial, d1301::LISTENING_MODE, 1);
        step(
            SET_LISTENING_MODE_LOCAL,
            LISTENING_MODE_COMMAND,
            local_listening.clone(),
        );
        let local_default = with_byte(&local_listening, d1301::DEFAULT_LISTENING_MODE, 1);
        step(
            SET_DEFAULT_LISTENING_MODE_LOCAL,
            DEFAULT_LISTENING_MODE_COMMAND,
            local_default.clone(),
        );
        let noise_canceling = with_byte(&local_default, d1301::NOISE_CANCELING, 1);
        step(
            SET_NOISE_CANCELING_ON,
            NOISE_CANCELING_COMMAND,
            noise_canceling,
        );
        drop(step);

        let handle = SessionRunner::start(Replay(exchanges), target());
        let state = ready(&handle).await;
        assert_eq!(
            state.sleep_audio.map(|sleep| sleep.action),
            Some(PostSleepAudio::Pause)
        );

        let play_local_state = applied(
            wait(
                handle
                    .dispatch(SessionCommand::SetPostSleepAudio(PostSleepAudio::PlayLocal))
                    .expect("queue the play-local action"),
            )
            .await
            .expect("confirm the play-local action"),
        );
        assert_eq!(
            play_local_state.sleep_audio.map(|sleep| sleep.action),
            Some(PostSleepAudio::PlayLocal)
        );

        let restored = applied(
            wait(
                handle
                    .dispatch(SessionCommand::SetPostSleepAudio(PostSleepAudio::Pause))
                    .expect("queue the pause action"),
            )
            .await
            .expect("confirm the pause action"),
        );
        assert_eq!(
            restored.sleep_audio, state.sleep_audio,
            "the captured baseline is restored"
        );

        let disabled = applied(
            wait(
                handle
                    .dispatch(SessionCommand::SetAutoSwitchOnceAsleep(false))
                    .expect("queue disabling the sleep switch"),
            )
            .await
            .expect("confirm the disabled switch"),
        );
        assert_eq!(
            disabled.sleep_audio.map(|sleep| sleep.enabled),
            Some(Some(false))
        );
        assert_eq!(
            disabled.sleep_audio.map(|sleep| sleep.action),
            Some(PostSleepAudio::Pause),
            "the action is retained while the switch is off"
        );

        let enabled = applied(
            wait(
                handle
                    .dispatch(SessionCommand::SetAutoSwitchOnceAsleep(true))
                    .expect("queue enabling the sleep switch"),
            )
            .await
            .expect("confirm the enabled switch"),
        );
        assert_eq!(
            enabled.sleep_audio.map(|sleep| sleep.enabled),
            Some(Some(true))
        );

        let local = applied(
            wait(
                handle
                    .dispatch(SessionCommand::SetListeningMode(ListeningMode::Local))
                    .expect("queue the local listening mode"),
            )
            .await
            .expect("confirm the local listening mode"),
        );
        assert_eq!(local.listening_mode, Some(ListeningMode::Local));

        let default_local = applied(
            wait(
                handle
                    .dispatch(SessionCommand::SetDefaultListeningMode(
                        ListeningMode::Local,
                    ))
                    .expect("queue the local default mode"),
            )
            .await
            .expect("confirm the local default mode"),
        );
        assert_eq!(
            default_local.default_listening_mode,
            Some(ListeningMode::Local)
        );

        let noise_canceling_state = applied(
            wait(
                handle
                    .dispatch(SessionCommand::SetNoiseCanceling(true))
                    .expect("queue noise canceling"),
            )
            .await
            .expect("confirm noise canceling"),
        );
        assert_eq!(noise_canceling_state.noise_canceling, Some(true));

        let confirmed = ready(&handle).await;
        assert_eq!(confirmed, noise_canceling_state);
        handle.close().await.expect("close the virtual link");
    }

    #[tokio::test(start_paused = true)]
    async fn an_unknown_noise_canceling_read_back_does_not_confirm_disabling_it() {
        let initial = state_body(POST_SLEEP_PAUSE);
        // The byte at the measured noise canceling offset is not one of the two
        // confirmed values, so the reply carries no confirmed flag.
        let unknown_flag = with_byte(&initial, d1301::NOISE_CANCELING, 0x7F);
        let replay = Replay(VecDeque::from([
            (request(IDENTITY_COMMAND, &[]), None),
            (request(STATE_COMMAND, &[]), Some(state_frame(&initial))),
            (request(STATE_COMMAND, &[]), Some(state_frame(&initial))),
            (
                Bytes::from_static(SET_NOISE_CANCELING_OFF),
                Some(inbound(NOISE_CANCELING_COMMAND, &[])),
            ),
            (
                request(STATE_COMMAND, &[]),
                Some(state_frame(&unknown_flag)),
            ),
            // No further reply: the command reaches its read-back deadline.
            (request(STATE_COMMAND, &[]), None),
        ]));
        let handle = SessionRunner::start(replay, target());
        ready(&handle).await;

        let result = wait(
            handle
                .dispatch(SessionCommand::SetNoiseCanceling(false))
                .expect("queue the noise canceling write"),
        )
        .await;
        assert_eq!(
            result,
            Err(CommandError::SleepSettingMismatch {
                requested: D1301Setting::NoiseCanceling(false),
                observed: None,
            }),
            "an unrecognized flag byte is unknown, not a confirmed off value"
        );
        handle.close().await.expect("close the virtual link");
    }

    #[tokio::test(start_paused = true)]
    async fn an_unknown_sleep_switch_read_back_does_not_confirm_disabling_it() {
        let initial = state_body(POST_SLEEP_PAUSE);
        let unknown_flag = with_byte(&initial, d1301::AUTO_SWITCH_ONCE_ASLEEP, 0x7F);
        let replay = Replay(VecDeque::from([
            (request(IDENTITY_COMMAND, &[]), None),
            (request(STATE_COMMAND, &[]), Some(state_frame(&initial))),
            (request(STATE_COMMAND, &[]), Some(state_frame(&initial))),
            (
                Bytes::from_static(SET_AUTO_SWITCH_OFF),
                Some(inbound(AUTO_SWITCH_COMMAND, &[])),
            ),
            (
                request(STATE_COMMAND, &[]),
                Some(state_frame(&unknown_flag)),
            ),
            (request(STATE_COMMAND, &[]), None),
        ]));
        let handle = SessionRunner::start(replay, target());
        ready(&handle).await;

        let result = wait(
            handle
                .dispatch(SessionCommand::SetAutoSwitchOnceAsleep(false))
                .expect("queue the sleep switch write"),
        )
        .await;
        assert_eq!(
            result,
            Err(CommandError::SleepSettingMismatch {
                requested: D1301Setting::AutoSwitchOnceAsleep(false),
                observed: None,
            }),
            "an unrecognized switch byte is unknown, not a confirmed off value"
        );
        handle.close().await.expect("close the virtual link");
    }

    #[tokio::test(start_paused = true)]
    async fn an_acknowledged_write_without_read_back_is_not_applied() {
        let initial = state_body(POST_SLEEP_PAUSE);
        let replay = Replay(VecDeque::from([
            (request(IDENTITY_COMMAND, &[]), None),
            (request(STATE_COMMAND, &[]), Some(state_frame(&initial))),
            (request(STATE_COMMAND, &[]), Some(state_frame(&initial))),
            (
                Bytes::from_static(SET_POST_SLEEP_PLAY_LOCAL),
                Some(inbound(SLEEP_CONTROL_COMMAND, &[])),
            ),
            (request(STATE_COMMAND, &[]), Some(state_frame(&initial))),
            // The read-back retry receives no reply, so the command reaches its
            // deadline with the unchanged captured state.
            (request(STATE_COMMAND, &[]), None),
        ]));
        let handle = SessionRunner::start(replay, target());
        ready(&handle).await;

        let result = wait(
            handle
                .dispatch(SessionCommand::SetPostSleepAudio(PostSleepAudio::PlayLocal))
                .expect("queue the action"),
        )
        .await;
        assert_eq!(
            result,
            Err(CommandError::SleepSettingMismatch {
                requested: D1301Setting::PostSleepAudio(PostSleepAudio::PlayLocal),
                observed: Some(D1301Setting::PostSleepAudio(PostSleepAudio::Pause)),
            })
        );
        handle.close().await.expect("close the virtual link");
    }

    #[tokio::test(start_paused = true)]
    async fn the_virtual_sleep_a30_confirms_a_sleep_action_cycle() {
        let handle = SessionRunner::start(VirtualD1301, target());
        let initial = ready(&handle).await;
        assert_eq!(
            initial
                .sleep_audio
                .map(|sleep| (sleep.enabled, sleep.action)),
            Some((Some(true), PostSleepAudio::Pause))
        );

        let changed = applied(
            wait(
                handle
                    .dispatch(SessionCommand::SetPostSleepAudio(PostSleepAudio::PlayLocal))
                    .expect("queue the play-local action"),
            )
            .await
            .expect("confirm the play-local action"),
        );
        assert_eq!(
            changed.sleep_audio.map(|sleep| sleep.action),
            Some(PostSleepAudio::PlayLocal)
        );

        let restored = applied(
            wait(
                handle
                    .dispatch(SessionCommand::SetPostSleepAudio(PostSleepAudio::Pause))
                    .expect("queue the pause action"),
            )
            .await
            .expect("confirm the pause action"),
        );
        assert_eq!(restored.sleep_audio, initial.sleep_audio);
        handle.close().await.expect("close the virtual link");
    }

    #[tokio::test(start_paused = true)]
    async fn rejects_sleep_settings_on_a_model_that_does_not_report_them() {
        let handle = SessionRunner::start(VirtualA3062, target());
        ready(&handle).await;
        let result = wait(
            handle
                .dispatch(SessionCommand::SetPostSleepAudio(PostSleepAudio::Pause))
                .expect("queue the rejected setting"),
        )
        .await;
        assert_eq!(
            result,
            Err(CommandError::Model(ModelError::InvalidSleepSettingWrite))
        );
        handle.close().await.expect("close the virtual link");
    }

    #[tokio::test(start_paused = true)]
    async fn reads_the_auto_stop_timer_from_its_own_report() {
        let replay = Replay(VecDeque::from([
            (request(IDENTITY_COMMAND, &[]), None),
            (
                request(STATE_COMMAND, &[]),
                Some(state_frame(&state_body(POST_SLEEP_PAUSE))),
            ),
            (
                Bytes::from_static(REQUEST_AUTO_STOP_TIMER),
                Some(Bytes::from_static(AUTO_STOP_TIMER)),
            ),
        ]));
        let handle = SessionRunner::start(replay, target());
        ready(&handle).await;

        let result = wait(
            handle
                .dispatch(SessionCommand::ReadAutoStopTimer)
                .expect("queue the timer read"),
        )
        .await
        .expect("read the timer report");
        assert_eq!(
            result,
            CommandOutcome::AutoStopTimer(AutoStopTimer {
                enabled: Some(false),
                duration_minutes: 30,
                unknown: 1,
                time_left_seconds: 60,
            })
        );
        handle.close().await.expect("close the virtual link");
    }

    #[tokio::test(start_paused = true)]
    async fn reads_the_empty_and_filled_alarm_lists() {
        let replay = Replay(VecDeque::from([
            (request(IDENTITY_COMMAND, &[]), None),
            (
                request(STATE_COMMAND, &[]),
                Some(state_frame(&state_body(POST_SLEEP_PAUSE))),
            ),
            (
                Bytes::from_static(REQUEST_ALARMS),
                Some(Bytes::from_static(ALARMS_EMPTY)),
            ),
            (
                Bytes::from_static(REQUEST_ALARMS),
                Some(Bytes::from_static(ALARMS_FILLED)),
            ),
        ]));
        let handle = SessionRunner::start(replay, target());
        ready(&handle).await;

        let empty = wait(
            handle
                .dispatch(SessionCommand::ReadAlarms)
                .expect("queue the empty alarm read"),
        )
        .await
        .expect("read the empty alarm list");
        assert_eq!(empty, CommandOutcome::Alarms(Vec::new()));

        let filled = wait(
            handle
                .dispatch(SessionCommand::ReadAlarms)
                .expect("queue the filled alarm read"),
        )
        .await
        .expect("read the filled alarm list");
        assert_eq!(filled, CommandOutcome::Alarms(filled_alarms()));
        handle.close().await.expect("close the virtual link");
    }

    #[tokio::test(start_paused = true)]
    async fn an_oversized_or_duplicate_alarm_list_is_not_published() {
        let initial = state_body(POST_SLEEP_PAUSE);
        let oversized: Vec<u8> = (0..=d1301::MAX_ALARMS as u8)
            .flat_map(|id| Alarm::default_with_id(id).bytes())
            .collect();
        let duplicate: Vec<u8> = [0u8, 0]
            .into_iter()
            .flat_map(|id| Alarm::default_with_id(id).bytes())
            .collect();
        let replay = Replay(VecDeque::from([
            (request(IDENTITY_COMMAND, &[]), None),
            (request(STATE_COMMAND, &[]), Some(state_frame(&initial))),
            (
                Bytes::from_static(REQUEST_ALARMS),
                Some(inbound(d1301::ALARMS_COMMAND, &oversized)),
            ),
            (
                Bytes::from_static(REQUEST_ALARMS),
                Some(inbound(d1301::ALARMS_COMMAND, &duplicate)),
            ),
            // A rejected list leaves the session able to serve the next read.
            (
                Bytes::from_static(REQUEST_ALARMS),
                Some(Bytes::from_static(ALARMS_FILLED)),
            ),
        ]));
        let handle = SessionRunner::start(replay, target());
        ready(&handle).await;

        for list in ["oversized", "duplicate"] {
            assert_eq!(
                wait(
                    handle
                        .dispatch(SessionCommand::ReadAlarms)
                        .expect("queue the alarm read"),
                )
                .await,
                Err(CommandError::Model(ModelError::InvalidAlarmList)),
                "the {list} list must not be published"
            );
        }
        let control = wait(
            handle
                .dispatch(SessionCommand::ReadAlarms)
                .expect("queue the control read"),
        )
        .await
        .expect("read the valid list after the rejected ones");
        assert_eq!(control, CommandOutcome::Alarms(filled_alarms()));
        handle.close().await.expect("close the virtual link");
    }

    #[tokio::test(start_paused = true)]
    async fn deleting_an_alarm_number_the_list_does_not_have_is_rejected_before_writing() {
        let initial = state_body(POST_SLEEP_PAUSE);
        let replay = Replay(VecDeque::from([
            (request(IDENTITY_COMMAND, &[]), None),
            (request(STATE_COMMAND, &[]), Some(state_frame(&initial))),
            (
                Bytes::from_static(REQUEST_ALARMS),
                Some(Bytes::from_static(ALARMS_FILLED)),
            ),
        ]));
        let handle = SessionRunner::start(replay, target());
        ready(&handle).await;

        let result = wait(
            handle
                .dispatch(SessionCommand::DeleteAlarm(2))
                .expect("queue the missing alarm delete"),
        )
        .await;
        assert_eq!(
            result,
            Err(CommandError::AlarmUnavailable {
                requested: openscl4_session::AlarmChange::Delete(2),
                observed_len: 2,
            }),
            "the list numbers records by position, so id 2 is absent"
        );
        // Replay::close asserts that no delete frame was sent.
        handle.close().await.expect("close the virtual link");
    }

    #[tokio::test(start_paused = true)]
    async fn an_unrelated_state_frame_does_not_stop_a_targeted_read() {
        // A state response can arrive before the targeted reply. It must not
        // consume the wait for that reply: the timer report still completes the
        // read, and a missing report would still time out.
        let initial = state_body(POST_SLEEP_PAUSE);
        let mut response = state_frame(&initial).to_vec();
        response.extend_from_slice(AUTO_STOP_TIMER);
        let replay = Replay(VecDeque::from([
            (request(IDENTITY_COMMAND, &[]), None),
            (request(STATE_COMMAND, &[]), Some(state_frame(&initial))),
            (
                Bytes::from_static(REQUEST_AUTO_STOP_TIMER),
                Some(Bytes::from(response)),
            ),
        ]));
        let handle = SessionRunner::start(replay, target());
        ready(&handle).await;

        let result = wait(
            handle
                .dispatch(SessionCommand::ReadAutoStopTimer)
                .expect("queue the timer read"),
        )
        .await
        .expect("read the timer report after an unrelated state frame");
        assert_eq!(
            result,
            CommandOutcome::AutoStopTimer(AutoStopTimer {
                enabled: Some(false),
                duration_minutes: 30,
                unknown: 1,
                time_left_seconds: 60,
            })
        );
        handle.close().await.expect("close the virtual link");
    }

    #[tokio::test(start_paused = true)]
    async fn unrelated_state_frames_keep_the_timer_read_ack_read_back_sequence_alive() {
        // The timer write runs a targeted read, an acknowledged write and a
        // confirming read. A state response arriving during any of the waits
        // must leave the reply deadline of that wait in place.
        let setting = AutoStopTimerSetting {
            enabled: true,
            duration_minutes: 45,
        };
        let initial = state_body(POST_SLEEP_PAUSE);
        let mut read_current = state_frame(&initial).to_vec();
        read_current.extend_from_slice(AUTO_STOP_TIMER);
        let mut acknowledgement = state_frame(&initial).to_vec();
        acknowledgement.extend_from_slice(&inbound(SLEEP_CONTROL_COMMAND, &[]));
        let mut read_back = state_frame(&initial).to_vec();
        read_back.extend_from_slice(AUTO_STOP_TIMER_ENABLED);
        let replay = Replay(VecDeque::from([
            (request(IDENTITY_COMMAND, &[]), None),
            (request(STATE_COMMAND, &[]), Some(state_frame(&initial))),
            (
                Bytes::from_static(REQUEST_AUTO_STOP_TIMER),
                Some(Bytes::from(read_current)),
            ),
            (
                Bytes::from_static(SET_AUTO_STOP_TIMER),
                Some(Bytes::from(acknowledgement)),
            ),
            (
                Bytes::from_static(REQUEST_AUTO_STOP_TIMER),
                Some(Bytes::from(read_back)),
            ),
        ]));
        let handle = SessionRunner::start(replay, target());
        ready(&handle).await;

        let result = wait(
            handle
                .dispatch(SessionCommand::SetAutoStopTimer(setting))
                .expect("queue the timer write"),
        )
        .await
        .expect("write the timer despite the unrelated state frames");
        assert_eq!(
            result,
            CommandOutcome::AutoStopTimer(AutoStopTimer {
                enabled: Some(true),
                duration_minutes: 45,
                unknown: 1,
                time_left_seconds: 60,
            })
        );
        handle.close().await.expect("close the virtual link");
    }

    #[tokio::test(start_paused = true)]
    async fn writes_the_timer_with_its_own_15_85_body_and_confirms_by_15_03() {
        let setting = AutoStopTimerSetting {
            enabled: true,
            duration_minutes: 45,
        };
        let replay = Replay(VecDeque::from([
            (request(IDENTITY_COMMAND, &[]), None),
            (
                request(STATE_COMMAND, &[]),
                Some(state_frame(&state_body(POST_SLEEP_PAUSE))),
            ),
            // The fresh timer report supplies the preserved unidentified byte.
            (
                Bytes::from_static(REQUEST_AUTO_STOP_TIMER),
                Some(Bytes::from_static(AUTO_STOP_TIMER)),
            ),
            (
                Bytes::from_static(SET_AUTO_STOP_TIMER),
                Some(inbound(SLEEP_CONTROL_COMMAND, &[])),
            ),
            (
                Bytes::from_static(REQUEST_AUTO_STOP_TIMER),
                Some(Bytes::from_static(AUTO_STOP_TIMER_ENABLED)),
            ),
        ]));
        let handle = SessionRunner::start(replay, target());
        ready(&handle).await;

        let result = wait(
            handle
                .dispatch(SessionCommand::SetAutoStopTimer(setting))
                .expect("queue the timer write"),
        )
        .await
        .expect("write the timer");
        assert_eq!(
            result,
            CommandOutcome::AutoStopTimer(AutoStopTimer {
                enabled: Some(true),
                duration_minutes: 45,
                unknown: 1,
                time_left_seconds: 60,
            })
        );
        // The timer write is not the post-sleep action write that shares `15 85`.
        assert_ne!(SET_AUTO_STOP_TIMER, SET_POST_SLEEP_PLAY_LOCAL);
        assert_ne!(SET_AUTO_STOP_TIMER[9..12], [0xFF, 0xFF, 0xFF]);
        handle.close().await.expect("close the virtual link");
    }

    #[tokio::test(start_paused = true)]
    async fn a_timer_read_back_that_still_reports_the_old_value_is_not_applied() {
        let requested = AutoStopTimerSetting {
            enabled: true,
            duration_minutes: 45,
        };
        let replay = Replay(VecDeque::from([
            (request(IDENTITY_COMMAND, &[]), None),
            (
                request(STATE_COMMAND, &[]),
                Some(state_frame(&state_body(POST_SLEEP_PAUSE))),
            ),
            (
                Bytes::from_static(REQUEST_AUTO_STOP_TIMER),
                Some(Bytes::from_static(AUTO_STOP_TIMER)),
            ),
            (
                Bytes::from_static(SET_AUTO_STOP_TIMER),
                Some(inbound(SLEEP_CONTROL_COMMAND, &[])),
            ),
            // The first and the retried read-backs still report the old timer.
            (
                Bytes::from_static(REQUEST_AUTO_STOP_TIMER),
                Some(Bytes::from_static(AUTO_STOP_TIMER)),
            ),
            (Bytes::from_static(REQUEST_AUTO_STOP_TIMER), None),
        ]));
        let handle = SessionRunner::start(replay, target());
        ready(&handle).await;

        let result = wait(
            handle
                .dispatch(SessionCommand::SetAutoStopTimer(requested))
                .expect("queue the timer write"),
        )
        .await;
        assert_eq!(
            result,
            Err(CommandError::AutoStopTimerMismatch {
                requested,
                observed: Some(AutoStopTimer {
                    enabled: Some(false),
                    duration_minutes: 30,
                    unknown: 1,
                    time_left_seconds: 60,
                }),
            })
        );
        handle.close().await.expect("close the virtual link");
    }

    #[tokio::test(start_paused = true)]
    async fn an_unusable_targeted_reply_does_not_confirm_and_is_retried() {
        let setting = AutoStopTimerSetting {
            enabled: true,
            duration_minutes: 45,
        };
        let replay = Replay(VecDeque::from([
            (request(IDENTITY_COMMAND, &[]), None),
            (
                request(STATE_COMMAND, &[]),
                Some(state_frame(&state_body(POST_SLEEP_PAUSE))),
            ),
            (
                Bytes::from_static(REQUEST_AUTO_STOP_TIMER),
                Some(Bytes::from_static(AUTO_STOP_TIMER)),
            ),
            (
                Bytes::from_static(SET_AUTO_STOP_TIMER),
                Some(inbound(SLEEP_CONTROL_COMMAND, &[])),
            ),
            // A short timer report does not confirm anything; the session
            // retries the targeted read inside the same deadline.
            (
                Bytes::from_static(REQUEST_AUTO_STOP_TIMER),
                Some(inbound([0x15, 0x03], &[0, 30, 0])),
            ),
            (
                Bytes::from_static(REQUEST_AUTO_STOP_TIMER),
                Some(Bytes::from_static(AUTO_STOP_TIMER_ENABLED)),
            ),
        ]));
        let handle = SessionRunner::start(replay, target());
        ready(&handle).await;

        let result = wait(
            handle
                .dispatch(SessionCommand::SetAutoStopTimer(setting))
                .expect("queue the timer write"),
        )
        .await
        .expect("confirm the timer after a retry");
        assert_eq!(
            result,
            CommandOutcome::AutoStopTimer(AutoStopTimer {
                enabled: Some(true),
                duration_minutes: 45,
                unknown: 1,
                time_left_seconds: 60,
            })
        );
        handle.close().await.expect("close the virtual link");
    }

    #[tokio::test(start_paused = true)]
    async fn updates_an_alarm_and_confirms_by_a_fresh_list() {
        let update = updated_alarm();
        let replay = Replay(VecDeque::from([
            (request(IDENTITY_COMMAND, &[]), None),
            (
                request(STATE_COMMAND, &[]),
                Some(state_frame(&state_body(POST_SLEEP_PAUSE))),
            ),
            (
                Bytes::from_static(REQUEST_ALARMS),
                Some(Bytes::from_static(ALARMS_FILLED)),
            ),
            (
                Bytes::from_static(SET_ALARM_UPDATE),
                Some(inbound([0x14, 0x81], &[])),
            ),
            (
                Bytes::from_static(REQUEST_ALARMS),
                Some(Bytes::from_static(ALARMS_CHANGED)),
            ),
        ]));
        let handle = SessionRunner::start(replay, target());
        ready(&handle).await;

        let result = wait(
            handle
                .dispatch(SessionCommand::SetAlarm(update))
                .expect("queue the alarm update"),
        )
        .await
        .expect("update the alarm");
        assert_eq!(result, CommandOutcome::Alarms(changed_alarms()));
        handle.close().await.expect("close the virtual link");
    }

    #[tokio::test(start_paused = true)]
    async fn deletes_the_last_alarm_and_confirms_by_a_fresh_list() {
        let replay = Replay(VecDeque::from([
            (request(IDENTITY_COMMAND, &[]), None),
            (
                request(STATE_COMMAND, &[]),
                Some(state_frame(&state_body(POST_SLEEP_PAUSE))),
            ),
            (
                Bytes::from_static(REQUEST_ALARMS),
                Some(Bytes::from_static(ALARMS_FILLED)),
            ),
            (
                Bytes::from_static(DELETE_ALARM_ONE),
                Some(inbound([0x14, 0x82], &[])),
            ),
            (
                Bytes::from_static(REQUEST_ALARMS),
                Some(Bytes::from_static(ALARMS_AFTER_DELETE)),
            ),
        ]));
        let handle = SessionRunner::start(replay, target());
        ready(&handle).await;

        let result = wait(
            handle
                .dispatch(SessionCommand::DeleteAlarm(1))
                .expect("queue the alarm delete"),
        )
        .await
        .expect("delete the alarm");
        assert_eq!(
            result,
            CommandOutcome::Alarms(vec![filled_alarms()[0]]),
            "the remaining record keeps its id"
        );
        handle.close().await.expect("close the virtual link");
    }

    #[tokio::test(start_paused = true)]
    async fn an_invalid_alarm_list_stops_an_alarm_change_before_the_write() {
        let mut overflowing = Vec::new();
        for id in 0..=d1301::MAX_ALARMS as u8 {
            overflowing.extend_from_slice(&Alarm::default_with_id(id).bytes());
        }
        let replay = Replay(VecDeque::from([
            (request(IDENTITY_COMMAND, &[]), None),
            (
                request(STATE_COMMAND, &[]),
                Some(state_frame(&state_body(POST_SLEEP_PAUSE))),
            ),
            (
                Bytes::from_static(REQUEST_ALARMS),
                Some(inbound(d1301::ALARMS_COMMAND, &overflowing)),
            ),
        ]));
        let handle = SessionRunner::start(replay, target());
        ready(&handle).await;

        let result = wait(
            handle
                .dispatch(SessionCommand::SetAlarm(updated_alarm()))
                .expect("queue the alarm update"),
        )
        .await;
        assert_eq!(
            result,
            Err(CommandError::Model(ModelError::InvalidAlarmList))
        );
        // Replay::close asserts that no write frame was sent.
        handle.close().await.expect("close the virtual link");
    }

    #[tokio::test(start_paused = true)]
    async fn rejects_an_alarm_slot_that_the_confirmed_list_does_not_have() {
        let missing = Alarm {
            id: 4,
            ..Alarm::default_with_id(4)
        };
        let replay = Replay(VecDeque::from([
            (request(IDENTITY_COMMAND, &[]), None),
            (
                request(STATE_COMMAND, &[]),
                Some(state_frame(&state_body(POST_SLEEP_PAUSE))),
            ),
            (
                Bytes::from_static(REQUEST_ALARMS),
                Some(Bytes::from_static(ALARMS_FILLED)),
            ),
        ]));
        let handle = SessionRunner::start(replay, target());
        ready(&handle).await;

        let result = wait(
            handle
                .dispatch(SessionCommand::SetAlarm(missing))
                .expect("queue the unavailable alarm"),
        )
        .await;
        assert_eq!(
            result,
            Err(CommandError::AlarmUnavailable {
                requested: openscl4_session::AlarmChange::Set(missing),
                observed_len: 2,
            }),
            "the list cannot accept a slot after a gap"
        );
        // Replay::close asserts that no write frame was sent.
        handle.close().await.expect("close the virtual link");
    }

    #[tokio::test(start_paused = true)]
    async fn rejects_out_of_range_timer_and_alarm_requests_before_writing() {
        let replay = Replay(VecDeque::from([
            (request(IDENTITY_COMMAND, &[]), None),
            (
                request(STATE_COMMAND, &[]),
                Some(state_frame(&state_body(POST_SLEEP_PAUSE))),
            ),
        ]));
        let handle = SessionRunner::start(replay, target());
        ready(&handle).await;

        assert_eq!(
            wait(
                handle
                    .dispatch(SessionCommand::SetAutoStopTimer(AutoStopTimerSetting {
                        enabled: true,
                        duration_minutes: 0,
                    }))
                    .expect("queue the invalid timer"),
            )
            .await,
            Err(CommandError::Model(ModelError::InvalidAutoStopTimer))
        );
        assert_eq!(
            wait(
                handle
                    .dispatch(SessionCommand::SetAlarm(Alarm {
                        volume: 101,
                        ..Alarm::default_with_id(0)
                    }))
                    .expect("queue the invalid alarm"),
            )
            .await,
            Err(CommandError::Model(ModelError::InvalidAlarmWrite))
        );
        // Replay::close asserts that no write frame was sent.
        handle.close().await.expect("close the virtual link");
    }

    #[tokio::test(start_paused = true)]
    async fn rejects_targeted_sleep_operations_on_a_model_without_them() {
        let handle = SessionRunner::start(VirtualA3062, target());
        ready(&handle).await;
        for command in [
            SessionCommand::ReadAutoStopTimer,
            SessionCommand::ReadAlarms,
            SessionCommand::SetAutoStopTimer(AutoStopTimerSetting {
                enabled: true,
                duration_minutes: 30,
            }),
            SessionCommand::SetAlarm(Alarm::default_with_id(0)),
            SessionCommand::DeleteAlarm(0),
        ] {
            assert_eq!(
                wait(handle.dispatch(command).expect("queue the rejected read")).await,
                Err(CommandError::Model(ModelError::InvalidSleepOperation)),
                "{command:?}"
            );
        }
        handle.close().await.expect("close the virtual link");
    }

    #[tokio::test(start_paused = true)]
    async fn the_virtual_sleep_a30_reads_and_writes_the_timer_and_alarms() {
        let handle = SessionRunner::start(VirtualD1301, target());
        ready(&handle).await;

        let timer = wait(
            handle
                .dispatch(SessionCommand::ReadAutoStopTimer)
                .expect("queue the timer read"),
        )
        .await
        .expect("read the timer report");
        assert_eq!(
            timer,
            CommandOutcome::AutoStopTimer(AutoStopTimer {
                enabled: Some(false),
                duration_minutes: 30,
                unknown: 1,
                time_left_seconds: 60,
            })
        );

        let alarms = wait(
            handle
                .dispatch(SessionCommand::ReadAlarms)
                .expect("queue the alarm read"),
        )
        .await
        .expect("read the alarm list");
        assert_eq!(alarms, CommandOutcome::Alarms(filled_alarms()));

        let timer = wait(
            handle
                .dispatch(SessionCommand::SetAutoStopTimer(AutoStopTimerSetting {
                    enabled: true,
                    duration_minutes: 45,
                }))
                .expect("queue the timer write"),
        )
        .await
        .expect("write the timer");
        assert_eq!(
            timer,
            CommandOutcome::AutoStopTimer(AutoStopTimer {
                enabled: Some(true),
                duration_minutes: 45,
                unknown: 1,
                time_left_seconds: 60,
            })
        );

        let updated = wait(
            handle
                .dispatch(SessionCommand::SetAlarm(updated_alarm()))
                .expect("queue the alarm update"),
        )
        .await
        .expect("update the alarm");
        assert_eq!(updated, CommandOutcome::Alarms(changed_alarms()));

        let deleted = wait(
            handle
                .dispatch(SessionCommand::DeleteAlarm(1))
                .expect("queue the alarm delete"),
        )
        .await
        .expect("delete the alarm");
        assert_eq!(deleted, CommandOutcome::Alarms(vec![updated_alarm()]));

        let confirmed = wait(
            handle
                .dispatch(SessionCommand::ReadAlarms)
                .expect("queue the confirming read"),
        )
        .await
        .expect("read the changed list again");
        assert_eq!(
            confirmed,
            CommandOutcome::Alarms(vec![updated_alarm()]),
            "the targeted write is visible to the next read"
        );
        handle.close().await.expect("close the virtual link");
    }

    fn filled_alarms() -> Vec<Alarm> {
        vec![
            Alarm {
                id: 0,
                enabled: false,
                time: 405,
                repeat: AlarmRepeat::from_bits_truncate(0),
                wake_up_tune: AlarmWakeUpTune::Bloom,
                volume: 50,
                snooze_duration_in_minutes: 10,
            },
            Alarm {
                id: 1,
                enabled: true,
                time: 661,
                repeat: AlarmRepeat::SUNDAY,
                wake_up_tune: AlarmWakeUpTune::Nature,
                volume: 75,
                snooze_duration_in_minutes: 5,
            },
        ]
    }

    fn updated_alarm() -> Alarm {
        Alarm {
            id: 0,
            enabled: true,
            time: 465,
            repeat: AlarmRepeat::from_bits_truncate(0),
            wake_up_tune: AlarmWakeUpTune::Glow,
            volume: 50,
            snooze_duration_in_minutes: 5,
        }
    }

    fn changed_alarms() -> Vec<Alarm> {
        let mut alarms = filled_alarms();
        alarms[0] = updated_alarm();
        alarms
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

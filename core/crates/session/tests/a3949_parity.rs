//! Replays the legacy A3949 equalizer, touch-tone, button and reset formats.
//!
//! The outbound frames are the legacy driver's documented command bodies
//! (`02 83` equalizer with DRC, `01 83` touch tone, `04 81` button action and
//! `04 82` reset). The inbound replies before and after each operation are the
//! measured P20i capture with the documented field patched, so the read-back
//! assertions do not depend on the codec under test.

#![forbid(unsafe_code)]

#[cfg(test)]
#[path = "support/capture_replay.rs"]
mod capture_replay;

#[cfg(test)]
mod tests {
    use std::{collections::VecDeque, time::Duration};

    use bytes::Bytes;
    use openscl4_models::{
        A3949_EQUALIZER_BANDS, A3949_EQUALIZER_PRESET, A3949_TOUCH_TONE, Button, DISABLED_ACTION,
        DeviceState, EqualizerSetting, Gesture, HostDevice, IDENTITY_COMMAND, ModelError,
        STATE_COMMAND,
    };
    use openscl4_protocol::{Direction, encode_frame};
    use openscl4_session::{
        CommandError, CommandOutcome, ConnectionState, DispatchError, IoStage, QuickPresetValues,
        SessionCommand, SessionError, SessionRunner,
    };
    use openscl4_transport::{ConnectTarget, RedactedMac};
    use tokio::time::timeout;

    use super::capture_replay::Replay;

    const CAPTURED_STATE: &[u8] = include_bytes!("../../../data/a3949-state.bin");

    /// `08 EE 00 00 00 02 83 20 00` followed by the 22-byte body of the legacy
    /// `r50i_set_eq_matches_soundcore_app` request and its additive checksum.
    const EQUALIZER_WRITE: &[u8] =
        b"\x08\xee\0\0\0\x02\x83\x20\0\x0e\0\x78\x96\x96\x8c\xa0\xaa\x96\xa0\x78\0\x77\x7b\x7a\x78\x7b\x7c\x78\x7d\x78\0\x19";
    const EQUALIZER_ACK: &[u8] = b"\x09\xff\0\0\x01\x02\x83\x0a\0\x98";
    /// `01 83` with the measured one-byte touch-tone body.
    const TOUCH_TONE_WRITE: &[u8] = b"\x08\xee\0\0\0\x01\x83\x0b\0\x01\x86";
    const TOUCH_TONE_ACK: &[u8] = b"\x09\xff\0\0\x01\x01\x83\x0a\0\x97";
    /// `04 81` with the connected half of the left single press set to action 2
    /// (Previous Song). The legacy driver packs both TWS halves of an action
    /// into one byte as `(disconnected << 4) | connected`
    /// (`lib/src/devices/soundcore/common/structures/button_configuration.rs::ActionStatus::byte`,
    /// sent by `state_modifier.rs`), so the measured disconnected `F` is kept
    /// and the body carries `F2`.
    const BUTTON_WRITE: &[u8] = b"\x08\xee\0\0\0\x04\x81\x0d\0\0\x02\xf2\x7c";
    /// The same `04 81` write for a split pair: the disconnected high nibble
    /// becomes 3 while the connected low nibble keeps the measured `F`, so the
    /// legacy packed byte is `3F`.
    const BUTTON_WRITE_DISCONNECTED: &[u8] = b"\x08\xee\0\0\0\x04\x81\x0d\0\0\x02\x3f\xc9";
    /// Assigning action 0 (Volume Up) while the connected half is 6 and the
    /// disconnected half is already 0 packs to `00`.
    const BUTTON_WRITE_ACTION_ZERO: &[u8] = b"\x08\xee\0\0\0\x04\x81\x0d\0\0\x02\0\x8a";
    const BUTTON_ACK: &[u8] = b"\x09\xff\0\0\x01\x04\x81\x0a\0\x98";
    /// A mismatching read-back is re-read every 100 ms until the 1500 ms reply
    /// window of the acknowledged write expires, so it consumes fifteen state
    /// replies before it completes.
    const READ_BACK_REPLIES: usize = 15;
    /// `04 82` with the measured empty body.
    const RESET_BUTTONS_WRITE: &[u8] = b"\x08\xee\0\0\0\x04\x82\x0a\0\x86";
    const RESET_BUTTONS_ACK: &[u8] = b"\x09\xff\0\0\x01\x04\x82\x0a\0\x99";

    const BUTTON_LEFT_SINGLE: usize = 55;
    const LEFT_SINGLE: (Button, Gesture) = (Button::Left, Gesture::Single);
    const PIANO: EqualizerSetting = EqualizerSetting {
        preset_id: 0x000e,
        volume_adjustments: [0, 30, 30, 20, 40, 50, 30, 40, 0, -120],
    };

    #[tokio::test(start_paused = true)]
    async fn confirms_the_legacy_equalizer_with_drc_write_by_read_back() {
        let request = state_request();
        let baseline = captured_body();
        let changed = with_bands(&baseline, PIANO);
        let mut exchanges = VecDeque::from([
            (identity_request(), None),
            (request.clone(), Some(inbound(&baseline))),
        ]);
        exchanges.push_back((request.clone(), Some(inbound(&baseline))));
        exchanges.push_back((
            Bytes::from_static(EQUALIZER_WRITE),
            Some(Bytes::from_static(EQUALIZER_ACK)),
        ));
        exchanges.push_back((request.clone(), Some(inbound(&changed))));

        let handle = SessionRunner::start(Replay(exchanges), target());
        let initial = ready(&handle).await;
        let outcome = handle
            .dispatch(SessionCommand::ApplyQuickPreset(QuickPresetValues {
                equalizer: Some(PIANO),
                ..QuickPresetValues::default()
            }))
            .expect("accept the equalizer command")
            .wait()
            .await
            .expect("confirm the equalizer write");
        let CommandOutcome::Applied(state) = outcome else {
            panic!("expected an applied equalizer outcome");
        };
        assert_eq!(state.equalizer, Some(PIANO));
        assert_eq!(state.model, initial.model);
        handle.close().await.expect("release the link");
    }

    /// The legacy A3949 registration has no custom preset (`custom_preset_id:
    /// None`) and exposes `VolumeAdjustments` as read-only
    /// (`lib/src/devices/soundcore/a3949.rs::has_no_custom_equalizer`), so only
    /// the 22 legacy preset-table curves are writable. A custom-profile marker
    /// (`0xFEFE`), an id outside the table, or a preset id paired with another
    /// preset's curve is rejected before any `02 83` frame.
    #[tokio::test(start_paused = true)]
    async fn rejects_a_custom_equalizer_curve_before_sending_a_frame() {
        let request = state_request();
        let baseline = captured_body();
        let exchanges = VecDeque::from([
            (identity_request(), None),
            (request, Some(inbound(&baseline))),
        ]);

        let handle = SessionRunner::start(Replay(exchanges), target());
        let initial = ready(&handle).await;
        let custom = EqualizerSetting {
            preset_id: 0xfefe,
            volume_adjustments: PIANO.volume_adjustments,
        };
        let unknown_id = EqualizerSetting {
            preset_id: 0x0016,
            volume_adjustments: PIANO.volume_adjustments,
        };
        let mismatched_curve = EqualizerSetting {
            preset_id: PIANO.preset_id,
            volume_adjustments: [0, 0, 0, 0, 0, 0, 0, 0, 0, -120],
        };
        for setting in [custom, unknown_id, mismatched_curve] {
            let result = handle
                .dispatch(SessionCommand::ApplyQuickPreset(QuickPresetValues {
                    equalizer: Some(setting),
                    ..QuickPresetValues::default()
                }))
                .expect("accept the equalizer command")
                .wait()
                .await;
            assert_eq!(
                result,
                Err(CommandError::Model(ModelError::InvalidEqualizerWrite)),
                "{setting:?}"
            );
            let view = handle.confirmed_view().await.expect("confirmed view");
            assert_eq!(view.connection, ConnectionState::Ready(initial));
        }
        handle.close().await.expect("release the link");
    }

    /// The legacy state parser reads the ten-band equalizer block through
    /// `VolumeAdjustments::take_optional`
    /// (`lib/src/devices/soundcore/common/structures/volume_adjustments.rs`),
    /// where a first band byte of `FF` means the block is not present. The
    /// session reports no curve and refuses an equalizer write before a frame.
    #[tokio::test(start_paused = true)]
    async fn refuses_the_equalizer_write_when_the_band_block_is_absent() {
        let request = state_request();
        let mut baseline = captured_body();
        baseline[A3949_EQUALIZER_BANDS.start] = u8::MAX;
        let exchanges = VecDeque::from([
            (identity_request(), None),
            (request, Some(inbound(&baseline))),
        ]);

        let handle = SessionRunner::start(Replay(exchanges), target());
        let initial = ready(&handle).await;
        assert_eq!(initial.equalizer, None);
        let result = handle
            .dispatch(SessionCommand::ApplyQuickPreset(QuickPresetValues {
                equalizer: Some(PIANO),
                ..QuickPresetValues::default()
            }))
            .err();
        assert_eq!(result, Some(DispatchError::EqualizerUnavailable));
        let view = handle.confirmed_view().await.expect("confirmed view");
        assert_eq!(view.connection, ConnectionState::Ready(initial));
        handle.close().await.expect("release the link");
    }

    #[tokio::test(start_paused = true)]
    async fn confirms_the_legacy_touch_tone_write_by_read_back() {
        let request = state_request();
        let baseline = captured_body();
        let mut changed = baseline.clone();
        changed[A3949_TOUCH_TONE] = 1;
        let mut exchanges = VecDeque::from([
            (identity_request(), None),
            (request.clone(), Some(inbound(&baseline))),
        ]);
        exchanges.push_back((request.clone(), Some(inbound(&baseline))));
        exchanges.push_back((
            Bytes::from_static(TOUCH_TONE_WRITE),
            Some(Bytes::from_static(TOUCH_TONE_ACK)),
        ));
        exchanges.push_back((request.clone(), Some(inbound(&changed))));

        let handle = SessionRunner::start(Replay(exchanges), target());
        assert_eq!(ready(&handle).await.touch_tone, Some(false));
        let outcome = handle
            .dispatch(SessionCommand::SetTouchTone(true))
            .expect("accept the touch-tone command")
            .wait()
            .await
            .expect("confirm the touch-tone write");
        let CommandOutcome::Applied(state) = outcome else {
            panic!("expected an applied touch-tone outcome");
        };
        assert_eq!(state.touch_tone, Some(true));
        handle.close().await.expect("release the link");
    }

    #[tokio::test(start_paused = true)]
    async fn refuses_to_restore_a_gesture_into_the_other_tws_half() {
        let baseline = captured_body();
        let mut changed = baseline.clone();
        changed[BUTTON_LEFT_SINGLE + 1] = 0xf2;
        let mut split = changed.clone();
        split[1] = 0;
        let request = state_request();
        let handle = SessionRunner::start(
            Replay(VecDeque::from([
                (identity_request(), None),
                (request.clone(), Some(inbound(&baseline))),
                (request.clone(), Some(inbound(&baseline))),
                (
                    Bytes::from_static(BUTTON_WRITE),
                    Some(Bytes::from_static(BUTTON_ACK)),
                ),
                (request.clone(), Some(inbound(&changed))),
                (request, Some(inbound(&split))),
            ])),
            target(),
        );
        assert_eq!(ready(&handle).await.tws_connected, Some(true));
        let button = |action| SessionCommand::SetButtonActionForTws {
            button: LEFT_SINGLE.0,
            gesture: LEFT_SINGLE.1,
            action,
            tws_connected: true,
        };
        let changed = handle
            .dispatch(button(Some(2)))
            .expect("queue change")
            .wait()
            .await;
        assert!(matches!(changed, Ok(CommandOutcome::Applied(_))));
        let restored = handle
            .dispatch(button(None))
            .expect("queue restore")
            .wait()
            .await;
        assert_eq!(
            restored,
            Err(CommandError::Model(ModelError::ButtonTwsChanged {
                expected: true,
                observed: Some(false),
            }))
        );
        handle.close().await.expect("no restore frame was sent");
    }

    #[tokio::test(start_paused = true)]
    async fn writes_the_connected_half_and_preserves_the_disconnected_half() {
        let request = state_request();
        let baseline = captured_body();
        let mut changed = baseline.clone();
        changed[BUTTON_LEFT_SINGLE + 1] = 0xf2;
        let mut exchanges = VecDeque::from([
            (identity_request(), None),
            (request.clone(), Some(inbound(&baseline))),
        ]);
        exchanges.push_back((request.clone(), Some(inbound(&baseline))));
        exchanges.push_back((
            Bytes::from_static(BUTTON_WRITE),
            Some(Bytes::from_static(BUTTON_ACK)),
        ));
        exchanges.push_back((request.clone(), Some(inbound(&changed))));

        let handle = SessionRunner::start(Replay(exchanges), target());
        let initial = ready(&handle).await;
        assert_eq!(
            button_action(initial, LEFT_SINGLE.0, LEFT_SINGLE.1),
            Some(DISABLED_ACTION)
        );
        let outcome = handle
            .dispatch(SessionCommand::SetButtonAction {
                button: LEFT_SINGLE.0,
                gesture: LEFT_SINGLE.1,
                action: Some(2),
            })
            .expect("accept the button command")
            .wait()
            .await
            .expect("confirm the button write");
        let CommandOutcome::Applied(state) = outcome else {
            panic!("expected an applied button outcome");
        };
        let status = state
            .buttons
            .expect("measured buttons")
            .status(LEFT_SINGLE.0, LEFT_SINGLE.1)
            .expect("measured entry");
        assert_eq!(status.action(true), 2);
        assert_eq!(status.action(false), DISABLED_ACTION);
        handle.close().await.expect("release the link");
    }

    #[tokio::test(start_paused = true)]
    async fn writes_the_disconnected_half_and_preserves_the_connected_half() {
        let request = state_request();
        let baseline = disconnected_body();
        let mut changed = baseline.clone();
        changed[BUTTON_LEFT_SINGLE + 1] = 0x3f;
        let mut exchanges = VecDeque::from([
            (identity_request(), None),
            (request.clone(), Some(inbound(&baseline))),
        ]);
        exchanges.push_back((request.clone(), Some(inbound(&baseline))));
        exchanges.push_back((
            Bytes::from_static(BUTTON_WRITE_DISCONNECTED),
            Some(Bytes::from_static(BUTTON_ACK)),
        ));
        exchanges.push_back((request.clone(), Some(inbound(&changed))));

        let handle = SessionRunner::start(Replay(exchanges), target());
        let initial = ready(&handle).await;
        assert_eq!(initial.tws_connected, Some(false));
        let outcome = handle
            .dispatch(SessionCommand::SetButtonAction {
                button: LEFT_SINGLE.0,
                gesture: LEFT_SINGLE.1,
                action: Some(3),
            })
            .expect("accept the button command")
            .wait()
            .await
            .expect("confirm the button write");
        let CommandOutcome::Applied(state) = outcome else {
            panic!("expected an applied button outcome");
        };
        let status = state
            .buttons
            .expect("measured buttons")
            .status(LEFT_SINGLE.0, LEFT_SINGLE.1)
            .expect("measured entry");
        assert_eq!(status.action(true), DISABLED_ACTION);
        assert_eq!(status.action(false), 3);
        handle.close().await.expect("release the link");
    }

    /// A one-earbud write is built from the fresh pre-read state. The present
    /// earbud is the host device, so a fresh read that reports the other host
    /// must refuse the write before any frame instead of addressing the
    /// absent earbud's half.
    #[tokio::test(start_paused = true)]
    async fn refuses_a_one_earbud_button_write_when_the_fresh_host_side_changed() {
        let request = state_request();
        let baseline = disconnected_body();
        let mut changed = baseline.clone();
        changed[0] = 1;
        let exchanges = VecDeque::from([
            (identity_request(), None),
            (request.clone(), Some(inbound(&baseline))),
            (request.clone(), Some(inbound(&changed))),
        ]);

        let handle = SessionRunner::start(Replay(exchanges), target());
        let initial = ready(&handle).await;
        assert_eq!(initial.host_device, Some(HostDevice::Left));
        let result = handle
            .dispatch(SessionCommand::SetButtonAction {
                button: LEFT_SINGLE.0,
                gesture: LEFT_SINGLE.1,
                action: Some(2),
            })
            .expect("accept the button command")
            .wait()
            .await;
        assert_eq!(
            result,
            Err(CommandError::Model(ModelError::ButtonUnavailable))
        );
        handle
            .close()
            .await
            .expect("release the link without a frame");
    }

    /// A write the device ignores keeps the previous actions while the earbuds
    /// split. Re-selecting the action half from the response's TWS status would
    /// read the already-requested disconnected action and claim `Applied`; the
    /// changed connected half still reports the old action.
    #[tokio::test(start_paused = true)]
    async fn does_not_confirm_a_button_write_rejected_after_the_tws_status_changes() {
        let request = state_request();
        let mut baseline = captured_body();
        // Connected half 6 (Play Pause), disconnected half 0 (Volume Up).
        baseline[BUTTON_LEFT_SINGLE + 1] = 0x06;
        let mut changed = baseline.clone();
        changed[1] = 0;
        let mut exchanges = VecDeque::from([
            (identity_request(), None),
            (request.clone(), Some(inbound(&baseline))),
        ]);
        exchanges.push_back((request.clone(), Some(inbound(&baseline))));
        exchanges.push_back((
            Bytes::from_static(BUTTON_WRITE_ACTION_ZERO),
            Some(Bytes::from_static(BUTTON_ACK)),
        ));
        for _ in 0..READ_BACK_REPLIES {
            exchanges.push_back((request.clone(), Some(inbound(&changed))));
        }

        let handle = SessionRunner::start(Replay(exchanges), target());
        let initial = ready(&handle).await;
        assert_eq!(initial.tws_connected, Some(true));
        let result = handle
            .dispatch(SessionCommand::SetButtonAction {
                button: LEFT_SINGLE.0,
                gesture: LEFT_SINGLE.1,
                action: Some(0),
            })
            .expect("accept the button command")
            .wait()
            .await;
        assert_eq!(
            result,
            Err(CommandError::ButtonActionMismatch {
                button: LEFT_SINGLE.0,
                gesture: LEFT_SINGLE.1,
                requested: Some(0),
                observed: Some(6),
            })
        );
        handle.close().await.expect("release the link");
    }

    #[tokio::test(start_paused = true)]
    async fn rejects_the_equalizer_write_without_touching_a_split_pair() {
        let request = state_request();
        let baseline = disconnected_body();
        let exchanges = VecDeque::from([
            (identity_request(), None),
            (request, Some(inbound(&baseline))),
        ]);

        let handle = SessionRunner::start(Replay(exchanges), target());
        let initial = ready(&handle).await;
        let result = handle
            .dispatch(SessionCommand::ApplyQuickPreset(QuickPresetValues {
                equalizer: Some(PIANO),
                ..QuickPresetValues::default()
            }))
            .err();
        assert_eq!(result, Some(DispatchError::EqualizerUnavailable));
        let view = handle.confirmed_view().await.expect("confirmed view");
        assert_eq!(view.connection, ConnectionState::Ready(initial));
        handle.close().await.expect("release the link");
    }

    #[tokio::test(start_paused = true)]
    async fn accepts_the_reset_buttons_action_after_the_device_acknowledgement() {
        let request = state_request();
        let baseline = captured_body();
        let mut exchanges = VecDeque::from([
            (identity_request(), None),
            (request.clone(), Some(inbound(&baseline))),
        ]);
        exchanges.push_back((request.clone(), Some(inbound(&baseline))));
        exchanges.push_back((
            Bytes::from_static(RESET_BUTTONS_WRITE),
            Some(Bytes::from_static(RESET_BUTTONS_ACK)),
        ));
        exchanges.push_back((request.clone(), Some(inbound(&baseline))));

        let handle = SessionRunner::start(Replay(exchanges), target());
        ready(&handle).await;
        let outcome = handle
            .dispatch(SessionCommand::ResetButtons)
            .expect("accept the reset command")
            .wait()
            .await
            .expect("confirm the reset action");
        let CommandOutcome::Accepted(state) = outcome else {
            panic!("expected an accepted reset outcome");
        };
        assert_eq!(state.model, openscl4_models::ModelDriver::A3949);
        handle.close().await.expect("release the link");
    }

    #[tokio::test(start_paused = true)]
    async fn a_missed_acknowledgement_keeps_an_explicit_reset_retry_available() {
        let request = state_request();
        let baseline = captured_body();
        let mut exchanges = VecDeque::from([
            (identity_request(), None),
            (request.clone(), Some(inbound(&baseline))),
        ]);
        exchanges.push_back((request.clone(), Some(inbound(&baseline))));
        // The device never acknowledges the reset action. A reset has no
        // readable value, so the missed acknowledgement completes unconfirmed
        // without a fallback read-back.
        exchanges.push_back((Bytes::from_static(RESET_BUTTONS_WRITE), None));
        exchanges.push_back((request.clone(), Some(inbound(&baseline))));
        exchanges.push_back((
            Bytes::from_static(RESET_BUTTONS_WRITE),
            Some(Bytes::from_static(RESET_BUTTONS_ACK)),
        ));
        exchanges.push_back((request, Some(inbound(&baseline))));

        let handle = SessionRunner::start(Replay(exchanges), target());
        let initial = ready(&handle).await;
        let result = handle
            .dispatch(SessionCommand::ResetButtons)
            .expect("accept the reset command")
            .wait()
            .await;
        assert_eq!(
            result,
            Err(CommandError::Unconfirmed(SessionError::Timeout(
                IoStage::Receive
            )))
        );
        // The fresh state read still refreshes the published snapshot, which
        // stays the unchanged measured state.
        let view = handle.confirmed_view().await.expect("confirmed view");
        assert_eq!(view.connection, ConnectionState::Ready(initial));
        let retried = handle
            .dispatch(SessionCommand::ResetButtons)
            .expect("queue an explicit reset retry")
            .wait()
            .await;
        assert_eq!(retried, Ok(CommandOutcome::Accepted(initial)));
        handle.close().await.expect("release the link");
    }

    /// The missed reset acknowledgement completes first and the queued command
    /// then runs on its own state read, write and read-back.
    ///
    /// The next command must start only after the previous result is published:
    /// starting it from inside the acknowledgement timeout built its request
    /// and then dropped it, leaving the command off the queue with no frame and
    /// no deadline. The replay pins every frame of the sequence, so the queued
    /// touch-tone write is proven to reach the wire.
    #[tokio::test(start_paused = true)]
    async fn starts_the_queued_command_after_the_missed_acknowledgement_result() {
        let request = state_request();
        let mut baseline = captured_body();
        baseline[A3949_TOUCH_TONE] = 0;
        let mut changed = baseline.clone();
        changed[A3949_TOUCH_TONE] = 1;
        let exchanges = VecDeque::from([
            (identity_request(), None),
            (request.clone(), Some(inbound(&baseline))),
            // The reset reads the current state and sends its action.
            (request.clone(), Some(inbound(&baseline))),
            (Bytes::from_static(RESET_BUTTONS_WRITE), None),
            // The queued touch-tone write starts after the reset result: its
            // current-state read, the write, its acknowledgement and the
            // read-back that confirms it.
            (request.clone(), Some(inbound(&baseline))),
            (
                Bytes::from_static(TOUCH_TONE_WRITE),
                Some(Bytes::from_static(TOUCH_TONE_ACK)),
            ),
            (request.clone(), Some(inbound(&changed))),
        ]);

        let handle = SessionRunner::start(Replay(exchanges), target());
        ready(&handle).await;
        let reset = handle
            .dispatch(SessionCommand::ResetButtons)
            .expect("accept the reset command");
        let touch_tone = handle
            .dispatch(SessionCommand::SetTouchTone(true))
            .expect("accept the touch-tone command");

        let reset_result = timeout(Duration::from_secs(5), reset.wait())
            .await
            .expect("the reset acknowledgement deadline must complete");
        assert_eq!(
            reset_result,
            Err(CommandError::Unconfirmed(SessionError::Timeout(
                IoStage::Receive
            )))
        );

        let touch_tone_result = timeout(Duration::from_secs(5), touch_tone.wait())
            .await
            .expect("the queued command must not hang without a frame or deadline")
            .expect("confirm the queued touch-tone write");
        let CommandOutcome::Applied(state) = touch_tone_result else {
            panic!("expected an applied touch-tone outcome");
        };
        assert_eq!(state.touch_tone, Some(true));
        // The replay's close checks that every fixed exchange ran and nothing
        // else was transmitted.
        handle.close().await.expect("release the link");
    }

    #[tokio::test(start_paused = true)]
    async fn rejects_unsupported_button_action_ids_before_sending_a_frame() {
        let request = state_request();
        let baseline = captured_body();
        let exchanges = VecDeque::from([
            (identity_request(), None),
            (request, Some(inbound(&baseline))),
        ]);

        let handle = SessionRunner::start(Replay(exchanges), target());
        let initial = ready(&handle).await;
        // The legacy A3949 registration assigns {0, 1, 2, 3, 5, 6}; the
        // unsupported ids are rejected before any 04 81 frame is sent.
        for action in [4u8, 7, 9, 0x0e, DISABLED_ACTION, 0x10] {
            let result = handle
                .dispatch(SessionCommand::SetButtonAction {
                    button: LEFT_SINGLE.0,
                    gesture: LEFT_SINGLE.1,
                    action: Some(action),
                })
                .expect("accept the button command")
                .wait()
                .await;
            assert_eq!(
                result,
                Err(CommandError::Model(ModelError::InvalidButtonWrite)),
                "action {action:#04x}"
            );
        }
        let view = handle.confirmed_view().await.expect("confirmed view");
        assert_eq!(view.connection, ConnectionState::Ready(initial));
        handle.close().await.expect("release the link");
    }

    fn target() -> ConnectTarget {
        ConnectTarget {
            service: None,
            mac: RedactedMac::from_octets([0; 6]),
        }
    }

    async fn ready(handle: &openscl4_session::SessionHandle) -> openscl4_session::DeviceState {
        let view = handle.confirmed_view().await.expect("confirmed state");
        let ConnectionState::Ready(state) = view.connection else {
            panic!("expected a ready A3949");
        };
        state
    }

    fn button_action(state: DeviceState, button: Button, gesture: Gesture) -> Option<u8> {
        let tws = state.tws_connected?;
        Some(state.buttons?.status(button, gesture)?.action(tws))
    }

    fn identity_request() -> Bytes {
        encode_frame(Direction::Outbound, IDENTITY_COMMAND, &[]).expect("identity request")
    }

    fn state_request() -> Bytes {
        encode_frame(Direction::Outbound, STATE_COMMAND, &[]).expect("state request")
    }

    fn inbound(body: &[u8]) -> Bytes {
        encode_frame(Direction::Inbound, STATE_COMMAND, body).expect("state reply")
    }

    fn captured_body() -> Vec<u8> {
        CAPTURED_STATE[9..CAPTURED_STATE.len() - 1].to_vec()
    }

    /// The measured body with the earbuds disconnected, the left earbud as the
    /// host and only the disconnected action nibble set on the left single
    /// press. The measured one-earbud P20i variant has the right earbud as the
    /// host; the model tests cover that side's validation.
    fn disconnected_body() -> Vec<u8> {
        let mut body = captured_body();
        body[0] = 0;
        body[1] = 0;
        body[BUTTON_LEFT_SINGLE + 1] = 0x0f;
        body
    }

    fn with_bands(body: &[u8], setting: EqualizerSetting) -> Vec<u8> {
        let mut changed = body.to_vec();
        changed[A3949_EQUALIZER_PRESET].copy_from_slice(&setting.preset_id.to_le_bytes());
        for (band, gain) in setting.volume_adjustments.iter().enumerate() {
            changed[A3949_EQUALIZER_BANDS.start + band] = (gain + 120) as u8;
        }
        changed
    }
}

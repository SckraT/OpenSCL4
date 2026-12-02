#![forbid(unsafe_code)]

#[cfg(test)]
#[path = "support/capture_replay.rs"]
mod capture_replay;

#[cfg(test)]
mod tests {
    use std::{
        collections::VecDeque,
        sync::{Arc, Mutex},
        time::Duration,
    };

    use async_trait::async_trait;
    use bytes::Bytes;
    use openscl4_models::{
        A3959_AMBIENT_SOUND_MODE_CYCLE, AmbientSoundModeCycle, AmbientSoundModeCycleState,
        AutoPowerOff, AutoPowerOffSetting, EqualizerSetting, ModelError,
    };
    use openscl4_protocol::{Direction, FrameDecoder, encode_frame};
    use openscl4_session::{
        A3959MultiScene, A3959NoiseCancelingMode, CommandError, CommandOutcome, CommandResult,
        ConnectionState, DeviceState, DispatchError, FamilyButton, IoStage, ModelDriver,
        PendingCommand, PresetFieldMismatch, QuickPresetValues, SessionCommand, SessionError,
        SessionHandle, SessionRunner, SoundMode,
    };
    use openscl4_transport::{
        ConnectTarget, LinkRx, LinkTx, RedactedMac, TransportError, TransportLink,
        TransportProvider,
    };
    use openscl4_transport_mock::{VirtualA3944, VirtualA3945, VirtualA3948, VirtualA3959};

    use super::capture_replay::Replay;

    // Wire opcodes from the legacy fixtures and packet builders.
    const IDENTITY_COMMAND: [u8; 2] = [0x01, 0x05];
    const STATE_COMMAND: [u8; 2] = [0x01, 0x01];
    const SOUND_MODE_COMMAND: [u8; 2] = [0x06, 0x81];
    const GAMING_MODE_COMMAND: [u8; 2] = [0x01, 0x87];
    const A3944_EQUALIZER_COMMAND: [u8; 2] = [0x02, 0x83];
    const A3945_EQUALIZER_COMMAND: [u8; 2] = [0x02, 0x81];
    const A3948_EQUALIZER_COMMAND: [u8; 2] = [0x02, 0x83];
    const A3959_EQUALIZER_COMMAND: [u8; 2] = [0x02, 0x83];
    const AUTO_POWER_OFF_COMMAND: [u8; 2] = [0x01, 0x86];

    const A3944_FRAME: &[u8] = include_bytes!("../../../data/a3944-pilot-state.bin");
    const A3945_FRAME: &[u8] = include_bytes!("../../../data/a3945-pilot-state.bin");
    const A3948_FRAME: &[u8] = include_bytes!("../../../data/a3948-pilot-state.bin");
    const A3959_FRAME: &[u8] = include_bytes!("../../../data/a3959-pilot-state.bin");

    const SOUND_MODE_CYCLE_COMMAND: [u8; 2] = [0x06, 0x82];
    /// The legacy `SetAmbientSoundModeCycle` body for noise canceling and normal:
    /// the three low bits of the one-byte mask are the transferred setting.
    const A3959_CYCLE_WRITE: [u8; 1] = [0x05];
    /// The exact legacy-derived outbound `06 82` frame for [`A3959_CYCLE_WRITE`]:
    /// header `08 EE`, command `06 82`, length `0B 00`, body `05`, checksum `8E`.
    const A3959_CYCLE_FRAME: &[u8] = b"\x08\xee\x00\x00\x00\x06\x82\x0b\x00\x05\x8e";
    /// The measured A3959 cycle byte: the three documented flags occupy its low
    /// bits and the reserved upper bits are outside the transferred setting.
    const A3959_MEASURED_CYCLE: u8 = 0x33;

    /// The A3944 legacy test's Acoustic-preset write body.
    const A3944_ACOUSTIC_WRITE: &[u8] = &[
        1, 0, 160, 130, 140, 140, 160, 160, 160, 140, 120, 0, 125, 118, 123, 120, 124, 122, 124,
        121, 120, 0,
    ];
    /// The A3945 legacy test's TrebleReducer two-channel write body.
    const A3945_TREBLE_WRITE: &[u8] = &[
        0x15, 0, 0x78, 0x78, 0x78, 0x64, 0x5a, 0x50, 0x50, 0x3c, 0x78, 0, 0x78, 0x78, 0x78, 0x64,
        0x5a, 0x50, 0x50, 0x3c, 0x78, 0,
    ];
    /// The A3959 legacy test's expectation for the requested curve.
    const A3959_LEGACY_EQ_WRITE: &[u8] = &[
        254, 254, 101, 120, 161, 171, 171, 152, 133, 85, 120, 120, 118, 119, 124, 123, 124, 121,
        123, 114, 120, 0,
    ];
    const BUTTON_COMMAND: [u8; 2] = [0x04, 0x81];
    /// The legacy `04 83` second frame that enables a disabled family button.
    const BUTTON_ENABLED_COMMAND: [u8; 2] = [0x04, 0x83];
    const TOUCH_TONE_COMMAND: [u8; 2] = [0x01, 0x83];
    const WEARING_DETECTION_COMMAND: [u8; 2] = [0x01, 0x81];

    /// The legacy `04 82` reset frame from the button-configuration builder:
    /// no body and the additive checksum of the preceding bytes.
    const BUTTON_RESET_FRAME: &[u8] = b"\x08\xee\x00\x00\x00\x04\x82\x0a\x00\x86";
    /// The inbound `04 82` acknowledgement of that action.
    const BUTTON_RESET_ACK: &[u8] = b"\x09\xff\x00\x00\x01\x04\x82\x0a\x00\x99";
    /// The legacy `01 81` wearing-detection write with the enabled flag.
    const WEARING_DETECTION_ON_FRAME: &[u8] = b"\x08\xee\x00\x00\x00\x01\x81\x0b\x00\x01\x84";
    /// The inbound `01 81` acknowledgement of that write.
    const WEARING_DETECTION_ACK: &[u8] = b"\x09\xff\x00\x00\x01\x01\x81\x0a\x00\x95";
    /// The inbound `06 81` acknowledgement the legacy driver waits for.
    const SOUND_MODE_ACK: &[u8] = b"\x09\xff\x00\x00\x01\x06\x81\x0a\x00\x9a";
    /// The fixed single-command sub-mode frames, produced by the legacy
    /// seven-byte builder from the measured block. Each changes one field and
    /// echoes the other six.
    const NC_ADAPTIVE_FRAME: &[u8] =
        b"\x08\xee\x00\x00\x00\x06\x81\x11\x00\x00\x55\x00\x01\x01\xff\x01\xe5";
    const MANUAL_3_FRAME: &[u8] =
        b"\x08\xee\x00\x00\x00\x06\x81\x11\x00\x00\x35\x00\x00\x01\xff\x01\xc4";
    const SENSITIVITY_7_FRAME: &[u8] =
        b"\x08\xee\x00\x00\x00\x06\x81\x11\x00\x00\x55\x00\x00\x01\x07\x01\xec";
    const WIND_OFF_FRAME: &[u8] =
        b"\x08\xee\x00\x00\x00\x06\x81\x11\x00\x00\x55\x00\x00\x00\xff\x01\xe3";
    const MULTI_INDOOR_FRAME: &[u8] =
        b"\x08\xee\x00\x00\x00\x06\x81\x11\x00\x00\x55\x00\x02\x01\xff\x02\xe7";
    /// The number of state reads the read-back window allows for an
    /// acknowledged write that never appears in the reported state.
    const READ_BACK_REPLIES: usize = 15;

    /// The A3945 TrebleReducer curve from the legacy test, kept as a fixed
    /// fixture so the write is not generated by the codec under test.
    const A3945_REQUESTED: EqualizerSetting = EqualizerSetting {
        preset_id: 0x0015,
        volume_adjustments: [0, 0, 0, -20, -30, -40, -40, -60, 0, -120],
    };
    /// Wire bytes of [`A3945_REQUESTED`].
    const A3945_REQUESTED_BANDS: [u8; 10] = [120, 120, 120, 100, 90, 80, 80, 60, 120, 0];
    /// The first channel of the fixed A3945 reference state.
    const A3945_INITIAL_LEFT: EqualizerSetting = EqualizerSetting {
        preset_id: 0,
        volume_adjustments: [0, 0, 0, 0, 0, 0, 0, 0, 1, 2],
    };

    #[tokio::test(start_paused = true)]
    async fn reads_the_reference_state_of_each_virtual_model() {
        assert_a3944_reference(VirtualA3944).await;
        assert_a3945_reference(VirtualA3945).await;
        assert_a3948_reference(VirtualA3948).await;
        assert_a3959_reference(VirtualA3959).await;
    }

    #[tokio::test(start_paused = true)]
    async fn a3945_reads_its_case_battery_from_the_virtual_device() {
        let (handle, frames) = start(VirtualA3945);
        let state = ready(&handle).await;
        assert_eq!(state.battery.case, Some(0));
        handle.close().await.expect("close virtual link");

        // State-only discovery: the unavailable identity probe is followed by
        // one verified state read and no writes.
        let commands: Vec<[u8; 2]> = frames
            .lock()
            .expect("request trace")
            .iter()
            .filter_map(|frame| command(frame))
            .collect();
        assert_eq!(commands, vec![[0x01, 0x05], [0x01, 0x01]]);
    }

    #[tokio::test(start_paused = true)]
    async fn a3945_writes_wearing_detection_to_the_virtual_device() {
        let (handle, frames) = start(VirtualA3945);
        assert_eq!(ready(&handle).await.wearing_detection, Some(false));
        let state = applied(
            wait(
                handle
                    .dispatch(SessionCommand::SetWearingDetection(true))
                    .expect("queue wearing detection"),
            )
            .await
            .expect("confirm wearing detection"),
        );
        assert_eq!(state.wearing_detection, Some(true));
        handle.close().await.expect("close virtual link");
        assert!(
            sent_requests(&frames).contains(&Bytes::from_static(WEARING_DETECTION_ON_FRAME)),
            "the legacy 01 81 frame reached the device"
        );
    }

    #[tokio::test(start_paused = true)]
    async fn a3945_accepts_the_button_reset_from_the_virtual_acknowledgement() {
        let (handle, frames) = start(VirtualA3945);
        ready(&handle).await;
        let outcome = wait(
            handle
                .dispatch(SessionCommand::ResetButtons)
                .expect("queue the reset"),
        )
        .await
        .expect("acknowledged reset");
        assert!(matches!(outcome, CommandOutcome::Accepted(_)));
        handle.close().await.expect("close virtual link");
        assert!(
            sent_requests(&frames).contains(&Bytes::from_static(BUTTON_RESET_FRAME)),
            "the legacy 04 82 frame reached the device"
        );
    }

    #[tokio::test(start_paused = true)]
    async fn a3959_gaming_mode_follows_the_firmware_boundary() {
        // The captured 01.64 state exposes the flag and confirms the write.
        let (handle, frames) = start(VirtualA3959);
        let initial = ready(&handle).await;
        assert_eq!(initial.gaming_mode, Some(false));
        let enabled = applied(
            wait(
                handle
                    .dispatch(SessionCommand::SetGamingMode(true))
                    .expect("queue gaming mode"),
            )
            .await
            .expect("confirm gaming mode"),
        );
        assert_eq!(enabled.gaming_mode, Some(true));
        let disabled = applied(
            wait(
                handle
                    .dispatch(SessionCommand::SetGamingMode(false))
                    .expect("queue gaming off"),
            )
            .await
            .expect("confirm gaming off"),
        );
        assert_eq!(disabled.gaming_mode, Some(false));
        handle.close().await.expect("close virtual link");
        let requests: Vec<Bytes> = frames.lock().expect("request trace").clone();
        assert!(requests.contains(&request(GAMING_MODE_COMMAND, &[1])));
        assert!(requests.contains(&request(GAMING_MODE_COMMAND, &[0])));

        // The 01.59 state reports no flag, so the condition rejects the write
        // before transmission even though the capability is present.
        let (handle, frames) = start(VirtualA3959::with_old_firmware());
        let initial = ready(&handle).await;
        assert_eq!(initial.gaming_mode, None);
        assert_eq!(
            wait(
                handle
                    .dispatch(SessionCommand::SetGamingMode(true))
                    .expect("queue the typed rejection"),
            )
            .await,
            Err(CommandError::Model(ModelError::InvalidGamingModeWrite))
        );
        let requests: Vec<Bytes> = frames.lock().expect("request trace").clone();
        assert!(
            !requests
                .iter()
                .any(|frame| command(frame) == Some(GAMING_MODE_COMMAND)),
            "the unavailable flag must not be written"
        );
        handle.close().await.expect("close virtual link");
    }

    #[tokio::test(start_paused = true)]
    async fn a3944_rejects_gaming_and_ambient_writes_before_transmission() {
        let (handle, frames) = start(VirtualA3944);
        ready(&handle).await;
        assert_eq!(
            wait(
                handle
                    .dispatch(SessionCommand::SetGamingMode(true))
                    .expect("queue the typed rejection"),
            )
            .await,
            Err(CommandError::Model(ModelError::InvalidGamingModeWrite))
        );
        assert_eq!(
            wait(
                handle
                    .dispatch(SessionCommand::SetAmbientSoundMode(SoundMode::Normal))
                    .expect("queue the typed rejection"),
            )
            .await,
            Err(CommandError::Model(ModelError::InvalidSoundModeWrite))
        );
        let requests: Vec<Bytes> = frames.lock().expect("request trace").clone();
        assert!(
            !requests.iter().any(|frame| matches!(
                command(frame),
                Some(GAMING_MODE_COMMAND | SOUND_MODE_COMMAND)
            )),
            "rejected capabilities must not reach the device"
        );
        handle.close().await.expect("close virtual link");
    }

    #[tokio::test(start_paused = true)]
    async fn confirms_the_a3944_acoustic_curve_from_a_preset_reply() {
        let mut reply = body(A3944_FRAME);
        reply[32..34].copy_from_slice(&1_u16.to_le_bytes());
        reply[34..44].copy_from_slice(&[160, 130, 140, 140, 160, 160, 160, 140, 120, 0]);
        let replay = Replay(VecDeque::from([
            (request(IDENTITY_COMMAND, &[]), None),
            (
                request(STATE_COMMAND, &[]),
                Some(inbound(&body(A3944_FRAME))),
            ),
            (
                request(STATE_COMMAND, &[]),
                Some(inbound(&body(A3944_FRAME))),
            ),
            (request(A3944_EQUALIZER_COMMAND, A3944_ACOUSTIC_WRITE), None),
            (request(STATE_COMMAND, &[]), Some(inbound(&reply))),
        ]));
        let handle = SessionRunner::start(replay, target());
        let initial = ready(&handle).await;
        let acoustic = EqualizerSetting {
            preset_id: 1,
            volume_adjustments: [40, 10, 20, 20, 40, 40, 40, 20, 0, -120],
        };
        let applied = apply_equalizer(&handle, acoustic).await;
        assert_eq!(applied.equalizer, Some(acoustic));
        assert_ne!(initial.equalizer, Some(acoustic));
        handle.close().await.expect("close virtual link");
    }

    #[tokio::test(start_paused = true)]
    async fn confirms_the_a3945_two_channel_curve_from_preset_replies() {
        let mut reply = body(A3945_FRAME);
        reply[32..34].copy_from_slice(&0x0015_u16.to_le_bytes());
        reply[34..44].copy_from_slice(&[120, 120, 120, 100, 90, 80, 80, 60, 120, 0]);
        reply[44..54].copy_from_slice(&[120, 120, 120, 100, 90, 80, 80, 60, 120, 0]);
        let replay = Replay(VecDeque::from([
            (request(IDENTITY_COMMAND, &[]), None),
            (
                request(STATE_COMMAND, &[]),
                Some(inbound(&body(A3945_FRAME))),
            ),
            (
                request(STATE_COMMAND, &[]),
                Some(inbound(&body(A3945_FRAME))),
            ),
            (request(A3945_EQUALIZER_COMMAND, A3945_TREBLE_WRITE), None),
            (request(STATE_COMMAND, &[]), Some(inbound(&reply))),
        ]));
        let handle = SessionRunner::start(replay, target());
        let initial = ready(&handle).await;
        assert_eq!(initial.equalizer, Some(A3945_INITIAL_LEFT));
        assert_eq!(initial.equalizer_left, Some(A3945_INITIAL_LEFT));
        assert_eq!(
            initial.equalizer_right,
            Some(EqualizerSetting {
                preset_id: 0,
                volume_adjustments: [0, 0, 0, 0, 0, 0, 0, 0, 3, 4],
            })
        );
        let applied = apply_equalizer(&handle, A3945_REQUESTED).await;
        assert_eq!(applied.equalizer, Some(A3945_REQUESTED));
        assert_eq!(applied.equalizer_left, Some(A3945_REQUESTED));
        assert_eq!(applied.equalizer_right, Some(A3945_REQUESTED));
        handle.close().await.expect("close virtual link");
    }

    #[tokio::test(start_paused = true)]
    async fn confirms_the_a3948_drc_curve_from_preset_replies() {
        let requested = EqualizerSetting {
            preset_id: 0xfefe,
            volume_adjustments: [0; 10],
        };
        let mut write = vec![0xfe, 0xfe];
        write.extend_from_slice(&[0x78; 10]);
        write.extend_from_slice(&[0x78; 9]);
        write.push(0);
        let mut reply = body(A3948_FRAME);
        reply[32..34].copy_from_slice(&0xfefe_u16.to_le_bytes());
        reply[34..44].copy_from_slice(&[0x78; 10]);
        let replay = Replay(VecDeque::from([
            (request(IDENTITY_COMMAND, &[]), None),
            (
                request(STATE_COMMAND, &[]),
                Some(inbound(&body(A3948_FRAME))),
            ),
            (
                request(STATE_COMMAND, &[]),
                Some(inbound(&body(A3948_FRAME))),
            ),
            (request(A3948_EQUALIZER_COMMAND, &write), None),
            (request(STATE_COMMAND, &[]), Some(inbound(&reply))),
        ]));
        let handle = SessionRunner::start(replay, target());
        assert_eq!(
            ready(&handle).await.equalizer,
            Some(EqualizerSetting {
                preset_id: 2,
                volume_adjustments: [40, 30, 10, 0, 0, 0, 0, 0, 0, -120],
            })
        );
        assert_eq!(
            apply_equalizer(&handle, requested).await.equalizer,
            Some(requested)
        );
        handle.close().await.expect("close virtual link");
    }

    #[tokio::test(start_paused = true)]
    async fn confirms_the_a3959_drc_curve_from_preset_replies() {
        let requested = EqualizerSetting {
            preset_id: 0xfefe,
            volume_adjustments: [-19, 0, 41, 51, 51, 32, 13, -35, 0, 0],
        };
        let mut reply = body(A3959_FRAME);
        reply[32..34].copy_from_slice(&0xfefe_u16.to_le_bytes());
        reply[34..44].copy_from_slice(&[101, 120, 161, 171, 171, 152, 133, 85, 120, 120]);
        let replay = Replay(VecDeque::from([
            (request(IDENTITY_COMMAND, &[]), None),
            (
                request(STATE_COMMAND, &[]),
                Some(inbound(&body(A3959_FRAME))),
            ),
            (
                request(STATE_COMMAND, &[]),
                Some(inbound(&body(A3959_FRAME))),
            ),
            (
                request(A3959_EQUALIZER_COMMAND, A3959_LEGACY_EQ_WRITE),
                None,
            ),
            (request(STATE_COMMAND, &[]), Some(inbound(&reply))),
        ]));
        let handle = SessionRunner::start(replay, target());
        ready(&handle).await;
        assert_eq!(
            apply_equalizer(&handle, requested).await.equalizer,
            Some(requested)
        );
        handle.close().await.expect("close virtual link");
    }

    /// Regression: the shared client rules hide the equalizer while only one
    /// earbud is connected. Every claimed model must refuse the command when it
    /// is accepted and send no equalizer frame, while the readable settings stay
    /// available.
    #[tokio::test(start_paused = true)]
    async fn each_family_model_refuses_the_equalizer_with_one_earbud() {
        for (model, frame) in [
            (ModelDriver::A3944, A3944_FRAME),
            (ModelDriver::A3945, A3945_FRAME),
            (ModelDriver::A3948, A3948_FRAME),
            (ModelDriver::A3959, A3959_FRAME),
        ] {
            let mut disconnected = body(frame);
            disconnected[1] = 0;
            disconnected[3] = u8::MAX;
            let replay = Replay(VecDeque::from([
                (request(IDENTITY_COMMAND, &[]), None),
                (request(STATE_COMMAND, &[]), Some(inbound(&disconnected))),
            ]));
            // The replay has no equalizer exchange, so any write would fail the
            // expected-frame assertion instead of reaching the link.
            let handle = SessionRunner::start(replay, target());
            let state = ready(&handle).await;
            assert_eq!(state.tws_connected, Some(false), "{}", model.code());
            assert_eq!(state.battery.right, None, "{}", model.code());

            assert_eq!(
                handle.dispatch(equalizer_preset()).err(),
                Some(DispatchError::EqualizerUnavailable),
                "{} accepted the equalizer with one earbud",
                model.code()
            );
            assert_eq!(
                handle.set_eq_live(A3945_REQUESTED).err(),
                Some(DispatchError::EqualizerUnavailable),
                "{} accepted a live curve with one earbud",
                model.code()
            );
            handle.close().await.expect("close replay link");
        }
    }

    /// The pair can separate between command acceptance and the fresh state read
    /// before the write. The second check must reject the write and send no frame.
    #[tokio::test(start_paused = true)]
    async fn a_fresh_state_loses_the_equalizer_before_the_write() {
        let connected = body(A3945_FRAME);
        let mut disconnected = connected.clone();
        disconnected[1] = 0;
        disconnected[3] = u8::MAX;
        let replay = Replay(VecDeque::from([
            (request(IDENTITY_COMMAND, &[]), None),
            (request(STATE_COMMAND, &[]), Some(inbound(&connected))),
            (request(STATE_COMMAND, &[]), Some(inbound(&disconnected))),
        ]));
        let handle = SessionRunner::start(replay, target());
        ready(&handle).await;
        // The connected snapshot admits the command ...
        let pending = handle
            .dispatch(equalizer_preset())
            .expect("the connected state admits the equalizer");
        assert_eq!(
            wait(pending).await,
            Err(CommandError::Model(ModelError::EqualizerUnavailable))
        );
        // ... but the fresh state read before the frame reports one earbud.
        handle.close().await.expect("close replay link");
    }

    #[tokio::test(start_paused = true)]
    async fn confirms_the_a3959_ambient_mode_cycle_from_preset_replies() {
        let initial = body(A3959_FRAME);
        let mut normal = initial.clone();
        normal[64] = 0x02;
        normal[66] = 0x02;
        let anc_reply = inbound(&initial);
        let normal_reply = inbound(&normal);
        let replay = Replay(VecDeque::from([
            (request(IDENTITY_COMMAND, &[]), None),
            (request(STATE_COMMAND, &[]), Some(anc_reply.clone())),
            (request(STATE_COMMAND, &[]), Some(anc_reply.clone())),
            (
                request(
                    SOUND_MODE_COMMAND,
                    &[0x02, 0x55, 0x02, 0x00, 0x01, 0xff, 0x01],
                ),
                None,
            ),
            (request(STATE_COMMAND, &[]), Some(normal_reply.clone())),
            (request(STATE_COMMAND, &[]), Some(normal_reply.clone())),
            (
                request(
                    SOUND_MODE_COMMAND,
                    &[0x00, 0x55, 0x00, 0x00, 0x01, 0xff, 0x01],
                ),
                None,
            ),
            (request(STATE_COMMAND, &[]), Some(anc_reply)),
        ]));
        let handle = SessionRunner::start(replay, target());
        assert_eq!(
            ready(&handle).await.sound_mode,
            Some(SoundMode::NoiseCanceling)
        );
        let changed = applied(
            wait(
                handle
                    .dispatch(SessionCommand::SetAmbientSoundMode(SoundMode::Normal))
                    .expect("queue normal"),
            )
            .await
            .expect("confirm normal"),
        );
        assert_eq!(changed.sound_mode, Some(SoundMode::Normal));
        assert_eq!(
            changed.auto_power_off,
            Some(AutoPowerOff {
                enabled: true,
                duration: 0,
            })
        );
        let restored = applied(
            wait(
                handle
                    .dispatch(SessionCommand::SetAmbientSoundMode(
                        SoundMode::NoiseCanceling,
                    ))
                    .expect("queue noise canceling"),
            )
            .await
            .expect("confirm noise canceling"),
        );
        assert_eq!(restored.sound_mode, Some(SoundMode::NoiseCanceling));
        handle.close().await.expect("close virtual link");
    }

    /// Applies the documented `06 82` effect to a measured state: only the three
    /// documented low bits of the cycle byte change. Every other byte, including
    /// the reserved upper bits of the cycle byte, stays as captured.
    fn with_cycle(initial: &[u8], offset: usize, cycle: u8) -> Vec<u8> {
        let mut body = initial.to_vec();
        body[offset] = (body[offset] & 0xf8) | (cycle & 0x07);
        body
    }

    #[tokio::test(start_paused = true)]
    async fn confirms_the_a3959_ambient_sound_mode_cycle_from_a_fresh_state() {
        let initial = body(A3959_FRAME).to_vec();
        assert_eq!(
            initial[A3959_AMBIENT_SOUND_MODE_CYCLE],
            A3959_MEASURED_CYCLE
        );
        // The confirming reply is the measured body with only the documented
        // low cycle bits patched: every neighbouring byte stays as captured.
        let applied_body = with_cycle(
            &initial,
            A3959_AMBIENT_SOUND_MODE_CYCLE,
            A3959_CYCLE_WRITE[0],
        );
        assert_eq!(
            applied_body[..A3959_AMBIENT_SOUND_MODE_CYCLE],
            initial[..A3959_AMBIENT_SOUND_MODE_CYCLE]
        );
        assert_eq!(
            applied_body[A3959_AMBIENT_SOUND_MODE_CYCLE + 1..],
            initial[A3959_AMBIENT_SOUND_MODE_CYCLE + 1..]
        );
        let (handle, frames) = start_scripted(
            ModelDriver::A3959,
            vec![initial.clone(), initial, applied_body],
        );
        assert_eq!(
            ready(&handle).await.ambient_sound_mode_cycle,
            Some(AmbientSoundModeCycleState::Shared(AmbientSoundModeCycle {
                noise_canceling: true,
                transparency: true,
                normal: false,
            }))
        );

        let cycle = AmbientSoundModeCycle {
            noise_canceling: true,
            transparency: false,
            normal: true,
        };
        let CommandOutcome::Applied(state) = wait(
            handle
                .dispatch(SessionCommand::SetAmbientSoundModeCycle(cycle))
                .expect("queue the ambient cycle"),
        )
        .await
        .expect("confirm the ambient cycle from its fresh state") else {
            panic!("a cycle write is confirmed by a fresh read-back")
        };
        assert_eq!(
            state.ambient_sound_mode_cycle,
            Some(AmbientSoundModeCycleState::Shared(cycle))
        );
        // Neighbouring measured fields are preserved, not re-derived.
        assert_eq!(state.battery.left, Some(50));
        assert_eq!(state.battery.right, Some(60));
        assert_eq!(
            state.firmware_left.map(|version| version.to_string()),
            Some("01.64".to_owned())
        );
        assert_eq!(state.sound_mode, Some(SoundMode::NoiseCanceling));
        assert_eq!(state.touch_tone, Some(true));
        assert_eq!(state.gaming_mode, Some(false));
        assert_eq!(
            state.auto_power_off,
            Some(AutoPowerOff {
                enabled: true,
                duration: 0,
            })
        );
        assert_eq!(state.dual_connections, Some(true));
        assert!(
            sent_requests(&frames).contains(&Bytes::from_static(A3959_CYCLE_FRAME)),
            "the fixed legacy-derived 06 82 frame reached the device"
        );
        handle.close().await.expect("close scripted link");
    }

    #[tokio::test(start_paused = true)]
    async fn an_a3959_cycle_reply_that_keeps_the_old_cycle_is_a_typed_mismatch() {
        let initial = body(A3959_FRAME).to_vec();
        let (handle, _frames) = start_scripted(
            ModelDriver::A3959,
            vec![initial.clone(), initial.clone(), initial],
        );
        ready(&handle).await;

        let cycle = AmbientSoundModeCycle {
            noise_canceling: true,
            transparency: false,
            normal: true,
        };
        assert_eq!(
            wait(
                handle
                    .dispatch(SessionCommand::SetAmbientSoundModeCycle(cycle))
                    .expect("queue the ambient cycle"),
            )
            .await,
            Err(CommandError::AmbientSoundModeCycleMismatch {
                requested: cycle,
                observed: Some(AmbientSoundModeCycleState::Shared(AmbientSoundModeCycle {
                    noise_canceling: true,
                    transparency: true,
                    normal: false,
                },)),
            }),
            "a reply that keeps the old cycle must not confirm the write"
        );
        handle.close().await.expect("close scripted link");
    }

    #[tokio::test(start_paused = true)]
    async fn a_family_model_without_the_cycle_registration_refuses_it_before_any_frame() {
        // The A3944 driver registers no ambient sound mode cycle, so the session
        // refuses the command before any `06 82` frame.
        let initial = body(A3944_FRAME).to_vec();
        let (handle, frames) = start_scripted(ModelDriver::A3944, vec![initial]);
        ready(&handle).await;
        assert_eq!(
            handle
                .dispatch(SessionCommand::SetAmbientSoundModeCycle(
                    AmbientSoundModeCycle {
                        noise_canceling: true,
                        transparency: false,
                        normal: true,
                    },
                ))
                .err(),
            Some(DispatchError::AmbientSoundModeCycleUnavailable)
        );
        assert!(!sent_commands(&frames).contains(&SOUND_MODE_CYCLE_COMMAND));
        handle.close().await.expect("close scripted link");
    }

    #[tokio::test(start_paused = true)]
    async fn confirms_the_a3959_auto_power_off_values_from_preset_replies() {
        let initial = body(A3959_FRAME);
        let mut disabled = initial.clone();
        disabled[75] = 0;
        disabled[76] = 0;
        let mut enabled_three = initial.clone();
        enabled_three[75] = 1;
        enabled_three[76] = 3;
        let initial_reply = inbound(&initial);
        let disabled_reply = inbound(&disabled);
        let enabled_three_reply = inbound(&enabled_three);
        let replay = Replay(VecDeque::from([
            (request(IDENTITY_COMMAND, &[]), None),
            (request(STATE_COMMAND, &[]), Some(initial_reply.clone())),
            (request(STATE_COMMAND, &[]), Some(initial_reply)),
            (request(AUTO_POWER_OFF_COMMAND, &[0x00, 0x00]), None),
            (request(STATE_COMMAND, &[]), Some(disabled_reply.clone())),
            (request(STATE_COMMAND, &[]), Some(disabled_reply)),
            (request(AUTO_POWER_OFF_COMMAND, &[0x01, 0x03]), None),
            (request(STATE_COMMAND, &[]), Some(enabled_three_reply)),
        ]));
        let handle = SessionRunner::start(replay, target());
        assert_eq!(
            ready(&handle).await.auto_power_off,
            Some(AutoPowerOff {
                enabled: true,
                duration: 0,
            })
        );
        let disabled = applied(
            wait(
                handle
                    .dispatch(SessionCommand::SetAutoPowerOff(
                        AutoPowerOffSetting::Disabled,
                    ))
                    .expect("queue disable"),
            )
            .await
            .expect("confirm disable"),
        );
        assert_eq!(
            disabled.auto_power_off,
            Some(AutoPowerOff {
                enabled: false,
                duration: 0,
            })
        );
        let enabled = applied(
            wait(
                handle
                    .dispatch(SessionCommand::SetAutoPowerOff(
                        AutoPowerOffSetting::Enabled(3),
                    ))
                    .expect("queue enable"),
            )
            .await
            .expect("confirm enable"),
        );
        assert_eq!(
            enabled.auto_power_off,
            Some(AutoPowerOff {
                enabled: true,
                duration: 3,
            })
        );
        handle.close().await.expect("close virtual link");
    }

    #[tokio::test(start_paused = true)]
    async fn a3959_rejects_an_auto_power_off_duration_outside_the_family_table() {
        let replay = Replay(VecDeque::from([
            (request(IDENTITY_COMMAND, &[]), None),
            (
                request(STATE_COMMAND, &[]),
                Some(inbound(&body(A3959_FRAME))),
            ),
        ]));
        let handle = SessionRunner::start(replay, target());
        ready(&handle).await;
        assert_eq!(
            wait(
                handle
                    .dispatch(SessionCommand::SetAutoPowerOff(
                        AutoPowerOffSetting::Enabled(4),
                    ))
                    .expect("queue the rejected duration"),
            )
            .await,
            Err(CommandError::Model(ModelError::InvalidAutoPowerOffWrite))
        );
        handle.close().await.expect("close virtual link");
    }

    #[tokio::test(start_paused = true)]
    async fn confirms_the_a3945_gaming_mode_cycle_from_preset_replies() {
        let mut enabled = body(A3945_FRAME);
        enabled[68] = 1;
        let initial_reply = inbound(&body(A3945_FRAME));
        let enabled_reply = inbound(&enabled);
        let replay = Replay(VecDeque::from([
            (request(IDENTITY_COMMAND, &[]), None),
            (request(STATE_COMMAND, &[]), Some(initial_reply.clone())),
            (request(STATE_COMMAND, &[]), Some(initial_reply.clone())),
            (request(GAMING_MODE_COMMAND, &[0x01]), None),
            (request(STATE_COMMAND, &[]), Some(enabled_reply.clone())),
            (request(STATE_COMMAND, &[]), Some(enabled_reply)),
            (request(GAMING_MODE_COMMAND, &[0x00]), None),
            (request(STATE_COMMAND, &[]), Some(initial_reply)),
        ]));
        let handle = SessionRunner::start(replay, target());
        assert_eq!(ready(&handle).await.gaming_mode, Some(false));
        let enabled = applied(
            wait(
                handle
                    .dispatch(SessionCommand::SetGamingMode(true))
                    .expect("queue gaming mode"),
            )
            .await
            .expect("confirm gaming mode"),
        );
        assert_eq!(enabled.gaming_mode, Some(true));
        let disabled = applied(
            wait(
                handle
                    .dispatch(SessionCommand::SetGamingMode(false))
                    .expect("queue gaming off"),
            )
            .await
            .expect("confirm gaming off"),
        );
        assert_eq!(disabled.gaming_mode, Some(false));
        handle.close().await.expect("close virtual link");
    }

    #[tokio::test(start_paused = true)]
    async fn reads_one_earbud_state_and_the_absent_percentages() {
        let mut one_earbud = body(A3948_FRAME);
        one_earbud[1] = 0;
        one_earbud[3] = u8::MAX;
        let replay = Replay(VecDeque::from([
            (request(IDENTITY_COMMAND, &[]), None),
            (request(STATE_COMMAND, &[]), Some(inbound(&one_earbud))),
        ]));
        let handle = SessionRunner::start(replay, target());
        let state = ready(&handle).await;
        assert_eq!(state.battery.left, Some(100));
        assert_eq!(state.battery.right, None);
        assert_eq!(state.battery.case, None);
        handle.close().await.expect("close virtual link");
    }

    #[tokio::test(start_paused = true)]
    async fn an_unidentified_state_stays_read_only() {
        let mut unknown = body(A3944_FRAME);
        unknown[16..32].copy_from_slice(b"0000TEST00000000");
        let replay = Replay(VecDeque::from([
            (request(IDENTITY_COMMAND, &[]), None),
            (request(STATE_COMMAND, &[]), Some(inbound(&unknown))),
        ]));
        let handle = SessionRunner::start(replay, target());
        let view = tokio::time::timeout(Duration::from_secs(10), handle.confirmed_view())
            .await
            .expect("read-only view deadline")
            .expect("read-only view");
        assert!(matches!(view.connection, ConnectionState::Unidentified(_)));
        assert_eq!(
            handle
                .dispatch(SessionCommand::SetAmbientSoundMode(SoundMode::Normal))
                .err(),
            Some(DispatchError::ReadOnly)
        );
        handle.close().await.expect("close virtual link");
    }

    /// A stereo write cannot be confirmed by a state that omits one of the
    /// channels it changes, even with both earbuds connected.
    #[tokio::test(start_paused = true)]
    async fn a3945_refuses_a_stereo_write_whose_state_omits_a_channel() {
        let mut absent = body(A3945_FRAME);
        absent[44] = u8::MAX;
        let replay = Replay(VecDeque::from([
            (request(IDENTITY_COMMAND, &[]), None),
            (request(STATE_COMMAND, &[]), Some(inbound(&absent))),
        ]));
        let handle = SessionRunner::start(replay, target());
        let state = ready(&handle).await;
        assert!(state.equalizer_left.is_some());
        assert_eq!(state.equalizer_right, None);
        assert_eq!(
            handle.dispatch(equalizer_preset()).err(),
            Some(DispatchError::EqualizerUnavailable)
        );
        handle.close().await.expect("close replay link");
    }

    /// Regression: a stereo equalizer write is confirmed only when both channels
    /// report the requested curve. A reply that changed only the first channel
    /// leaves the second as the legacy fixture reported it.
    #[tokio::test(start_paused = true)]
    async fn a3945_rejects_a_reply_that_changed_only_the_first_channel() {
        let initial = body(A3945_FRAME).to_vec();
        let mut partial = initial.clone();
        partial[32..34].copy_from_slice(&0x0015_u16.to_le_bytes());
        partial[34..44].copy_from_slice(&A3945_REQUESTED_BANDS);
        // The second channel keeps the fixed reference curve.
        let (handle, frames) =
            start_scripted(ModelDriver::A3945, vec![initial.clone(), initial, partial]);
        ready(&handle).await;
        let result = wait(
            handle
                .dispatch(equalizer_preset())
                .expect("queue the equalizer write"),
        )
        .await;
        assert!(
            matches!(
                result,
                Err(CommandError::PresetMismatch {
                    field: PresetFieldMismatch::Equalizer { .. },
                    ..
                })
            ),
            "an unchanged second channel must not confirm the write: {result:?}"
        );
        handle.close().await.expect("close scripted link");
        assert_eq!(
            sent_commands(&frames)
                .into_iter()
                .filter(|command| *command == A3945_EQUALIZER_COMMAND)
                .count(),
            1,
            "the equalizer write is not retried"
        );
    }

    /// The A3948 legacy registration ignores the per-button enabled byte, so
    /// the write is confirmed by the changed action half only. The read-back is
    /// a fixed state patched at the documented button offsets, not a reply the
    /// codec under test derives from the write.
    #[tokio::test(start_paused = true)]
    async fn confirms_the_a3948_button_and_touch_tone_writes() {
        let initial = body(A3948_FRAME).to_vec();
        let mut button_changed = initial.clone();
        // The state order is single/single/double/double/long/long; the button
        // entry starts at body offset 55 and each entry is two bytes. The fixed
        // RightSinglePress entry is `00 F0`: a cleared legacy enabled byte with
        // the valid VolumeUp action in the connected half.
        button_changed[58] = 0xF3;
        let mut touch_tone_changed = button_changed.clone();
        touch_tone_changed[72] = 0;
        let (handle, frames) = start_scripted(
            ModelDriver::A3948,
            vec![
                initial.clone(),
                initial,
                button_changed.clone(),
                button_changed,
                touch_tone_changed,
            ],
        );
        ready(&handle).await;

        let outcome = wait(
            handle
                .dispatch(SessionCommand::SetFamilyButtonAction {
                    button: FamilyButton::RightSinglePress,
                    action: Some(3),
                })
                .expect("queue the button action"),
        )
        .await
        .expect("confirm the button action");
        let state = applied(outcome);
        assert_eq!(
            state
                .family_buttons
                .and_then(|buttons| buttons.status(FamilyButton::RightSinglePress)),
            Some(openscl4_models::FamilyButtonStatus {
                enabled: None,
                tws_enabled: None,
                connected_action: 3,
                disconnected_action: 0xF,
            })
        );

        wait(
            handle
                .dispatch(SessionCommand::SetTouchTone(false))
                .expect("queue the touch tone"),
        )
        .await
        .expect("confirm the touch tone");
        handle.close().await.expect("close scripted link");

        let requests = sent_requests(&frames);
        assert!(requests.contains(&request(BUTTON_COMMAND, &[1, 2, 0xF3])));
        assert!(requests.contains(&request(TOUCH_TONE_COMMAND, &[0])));
    }

    /// The A3959 legacy test writes an action byte and the disabled action byte.
    #[tokio::test(start_paused = true)]
    async fn confirms_the_a3959_button_action_and_disabled_values() {
        let initial = body(A3959_FRAME).to_vec();
        let mut action_changed = initial.clone();
        action_changed[55] = 0xF0;
        let mut disabled = action_changed.clone();
        disabled[55] = 0xFF;
        let (handle, frames) = start_scripted(
            ModelDriver::A3959,
            vec![
                initial.clone(),
                initial,
                action_changed.clone(),
                action_changed,
                disabled,
            ],
        );
        ready(&handle).await;

        wait(
            handle
                .dispatch(SessionCommand::SetFamilyButtonAction {
                    button: FamilyButton::LeftSinglePress,
                    action: Some(0),
                })
                .expect("queue the button action"),
        )
        .await
        .expect("confirm the button action");
        wait(
            handle
                .dispatch(SessionCommand::SetFamilyButtonAction {
                    button: FamilyButton::LeftSinglePress,
                    action: None,
                })
                .expect("queue the button disable"),
        )
        .await
        .expect("confirm the button disable");
        handle.close().await.expect("close scripted link");

        let requests = sent_requests(&frames);
        assert!(requests.contains(&request(BUTTON_COMMAND, &[0, 2, 0xF0])));
        assert!(requests.contains(&request(BUTTON_COMMAND, &[0, 2, 0xFF])));
    }

    /// The A3945 legacy registration is the enabled-flag variant: enabling a
    /// disabled button sends the `04 81` action frame and then the `04 83`
    /// enabled flag as one session command, confirmed by a fresh read-back.
    #[tokio::test(start_paused = true)]
    async fn enables_a_disabled_a3945_button_with_the_two_frame_sequence() {
        let initial = body(A3945_FRAME).to_vec();
        assert_eq!(initial[54], 0, "LeftDoublePress starts disabled");
        let mut applied = initial.clone();
        // The entry order is left double, left long, right double, right long,
        // left single, right single; each entry is the enabled byte and the
        // packed action byte.
        applied[54] = 1;
        applied[55] = 0x03;
        let (handle, frames) =
            start_scripted(ModelDriver::A3945, vec![initial.clone(), initial, applied]);
        ready(&handle).await;
        let CommandOutcome::Applied(state) = wait(
            handle
                .dispatch(SessionCommand::SetFamilyButtonAction {
                    button: FamilyButton::LeftDoublePress,
                    action: Some(3),
                })
                .expect("queue the enabled button action"),
        )
        .await
        .expect("both frames and the read-back confirm the write") else {
            panic!("a button write is confirmed by a read-back")
        };
        let status = state
            .family_buttons
            .and_then(|buttons| buttons.status(FamilyButton::LeftDoublePress))
            .expect("left double-press entry");
        assert_eq!(status.enabled(true), Some(true));
        assert_eq!(status.connected_action, 3);
        handle.close().await.expect("close scripted link");

        let requests = sent_requests(&frames);
        assert!(requests.contains(&request(BUTTON_COMMAND, &[0, 0, 0x03])));
        assert!(requests.contains(&request(BUTTON_ENABLED_COMMAND, &[0, 0, 1])));
    }

    /// The A3944 layout shares the A3948 button format; the fixed body keeps the
    /// disconnected action half the legacy registration reports.
    #[tokio::test(start_paused = true)]
    async fn confirms_the_a3944_button_action() {
        let initial = body(A3944_FRAME).to_vec();
        let mut changed = initial.clone();
        // LeftLongPress is the fifth two-byte entry: enabled at 63, action at 64.
        changed[64] = 0x33;
        let (handle, frames) =
            start_scripted(ModelDriver::A3944, vec![initial.clone(), initial, changed]);
        ready(&handle).await;
        let outcome = wait(
            handle
                .dispatch(SessionCommand::SetFamilyButtonAction {
                    button: FamilyButton::LeftLongPress,
                    action: Some(3),
                })
                .expect("queue the button action"),
        )
        .await
        .expect("confirm the button action");
        let state = applied(outcome);
        assert_eq!(
            state
                .family_buttons
                .and_then(|buttons| buttons.status(FamilyButton::LeftLongPress)),
            Some(openscl4_models::FamilyButtonStatus {
                enabled: None,
                tws_enabled: None,
                connected_action: 3,
                disconnected_action: 3,
            })
        );
        handle.close().await.expect("close scripted link");
        assert!(sent_requests(&frames).contains(&request(BUTTON_COMMAND, &[0, 1, 0x33])));
    }

    /// Regression: the write changes the action half selected by the TWS status of
    /// the fresh state. A read-back reply that reports the other TWS status must
    /// be compared with that saved half, not re-select the half from the reply.
    ///
    /// The fixed A3944 state reports LeftLongPress as PreviousSong (2) while both
    /// earbuds are connected and as NextSong (3) while they are separated. The
    /// reply below keeps the connected half unchanged, so the write was ignored;
    /// the separated half already carried the requested id.
    #[tokio::test(start_paused = true)]
    async fn a3944_rejects_a_button_read_back_after_the_tws_status_changes() {
        let initial = body(A3944_FRAME).to_vec();
        assert_eq!(
            initial[1], 1,
            "the fixed A3944 state reports both earbuds connected"
        );
        assert_eq!(initial[63], 1, "LeftLongPress starts enabled");
        assert_eq!(initial[64], 0x32, "LeftLongPress: connected 2, separated 3");

        // The device ignored the write: the connected half still reports
        // PreviousSong, and only the reported TWS status changed.
        let mut ignored = initial.clone();
        ignored[1] = 0;
        let (handle, frames) =
            start_scripted(ModelDriver::A3944, vec![initial.clone(), initial, ignored]);
        ready(&handle).await;

        let result = wait(
            handle
                .dispatch(SessionCommand::SetFamilyButtonAction {
                    button: FamilyButton::LeftLongPress,
                    action: Some(3),
                })
                .expect("queue the button action"),
        )
        .await;
        assert_eq!(
            result,
            Err(CommandError::FamilyButtonMismatch {
                button: FamilyButton::LeftLongPress,
                requested: Some(3),
                observed: Some(2),
            }),
            "the separated half already carried the requested id, but the write changed the connected half"
        );
        handle.close().await.expect("close scripted link");
        assert!(sent_requests(&frames).contains(&request(BUTTON_COMMAND, &[0, 1, 0x33])));
    }

    /// Regression: a read-back whose changed half reports the disabled action
    /// must not confirm the write. The A3944 registration ignores the legacy
    /// enabled byte, so the disabled state comes from the `0xF` action nibble,
    /// not from the flag.
    #[tokio::test(start_paused = true)]
    async fn a3944_rejects_a_button_read_back_that_reports_the_disabled_action() {
        let initial = body(A3944_FRAME).to_vec();
        assert_eq!(
            initial[63], 1,
            "LeftLongPress carries the ignored legacy enabled byte"
        );
        // The device reports the requested id in the separated half but keeps
        // the connected half at the disabled action, so the write was ignored.
        let mut disabled = initial.clone();
        disabled[64] = 0x3F;
        let (handle, frames) =
            start_scripted(ModelDriver::A3944, vec![initial.clone(), initial, disabled]);
        ready(&handle).await;

        let result = wait(
            handle
                .dispatch(SessionCommand::SetFamilyButtonAction {
                    button: FamilyButton::LeftLongPress,
                    action: Some(3),
                })
                .expect("queue the button action"),
        )
        .await;
        assert_eq!(
            result,
            Err(CommandError::FamilyButtonMismatch {
                button: FamilyButton::LeftLongPress,
                requested: Some(3),
                observed: None,
            }),
            "the separated half carries the requested id, but the changed half reports the disabled action"
        );
        handle.close().await.expect("close scripted link");
        assert!(sent_requests(&frames).contains(&request(BUTTON_COMMAND, &[0, 1, 0x33])));
    }

    /// Regression: the A3944 and A3948 legacy registrations set
    /// `ignore_enabled_flag`, so the per-button enabled byte must not gate the
    /// button write. A state whose changed half carries a valid action (`00 F0`)
    /// admits the single action frame and confirms it by the action only.
    #[tokio::test(start_paused = true)]
    async fn a3944_family_button_writes_ignore_the_legacy_enabled_byte() {
        for (model, frame) in [
            (ModelDriver::A3944, A3944_FRAME),
            (ModelDriver::A3948, A3948_FRAME),
        ] {
            // RightSinglePress is two bytes: the legacy enabled byte followed by
            // the TWS low-bits action byte. Clear the ignored flag and keep the
            // valid VolumeUp action in the connected half.
            let mut initial = body(frame);
            initial[57] = 0;
            initial[58] = 0xF0;
            let mut changed = initial.clone();
            changed[58] = 0xF3;
            let (handle, frames) = start_scripted(model, vec![initial.clone(), initial, changed]);
            ready(&handle).await;

            let state = applied(
                wait(
                    handle
                        .dispatch(SessionCommand::SetFamilyButtonAction {
                            button: FamilyButton::RightSinglePress,
                            action: Some(3),
                        })
                        .expect("queue the button action"),
                )
                .await
                .expect("confirm the button action"),
            );
            assert_eq!(
                state
                    .family_buttons
                    .and_then(|buttons| buttons.status(FamilyButton::RightSinglePress)),
                Some(openscl4_models::FamilyButtonStatus {
                    enabled: None,
                    tws_enabled: None,
                    connected_action: 3,
                    disconnected_action: 0xF,
                }),
                "{}",
                model.code()
            );
            handle.close().await.expect("close scripted link");
            assert!(
                sent_requests(&frames).contains(&request(BUTTON_COMMAND, &[1, 2, 0xF3])),
                "{} sends one action frame",
                model.code()
            );
        }
    }

    /// A button whose changed half really carries the disabled action cannot be
    /// enabled by the one-write contract, so the command is refused before the
    /// frame even when the ignored legacy enabled byte is set.
    #[tokio::test(start_paused = true)]
    async fn a3944_family_button_writes_refuse_the_disabled_action() {
        for (model, frame) in [
            (ModelDriver::A3944, A3944_FRAME),
            (ModelDriver::A3948, A3948_FRAME),
        ] {
            let mut initial = body(frame);
            initial[57] = 1;
            initial[58] = 0x0F;
            let (handle, frames) = start_scripted(model, vec![initial]);
            ready(&handle).await;
            assert_eq!(
                handle
                    .dispatch(SessionCommand::SetFamilyButtonAction {
                        button: FamilyButton::RightSinglePress,
                        action: Some(0),
                    })
                    .err(),
                Some(DispatchError::ButtonsUnavailable),
                "{}",
                model.code()
            );
            handle.close().await.expect("close scripted link");
            assert!(
                !sent_commands(&frames).contains(&BUTTON_COMMAND),
                "{} sent the refused button write",
                model.code()
            );
        }
    }

    /// The A3945 legacy registration is the enabled-flag variant: its button
    /// actions are admitted and a disabled button's write is the two-frame
    /// sequence. An action outside `COMMON_ACTIONS_WITHOUT_SOUND_MODES` is
    /// refused before any frame, as is a one-command disable the registration
    /// does not express.
    #[tokio::test(start_paused = true)]
    async fn a3945_button_actions_use_the_two_frame_contract() {
        let initial = body(A3945_FRAME).to_vec();
        let (handle, frames) = start_scripted(ModelDriver::A3945, vec![initial]);
        ready(&handle).await;
        assert_eq!(
            wait(
                handle
                    .dispatch(SessionCommand::SetFamilyButtonAction {
                        button: FamilyButton::LeftSinglePress,
                        action: Some(4),
                    })
                    .expect("queue the action outside the registration"),
            )
            .await,
            Err(CommandError::Model(ModelError::InvalidButtonWrite))
        );
        assert_eq!(
            handle
                .dispatch(SessionCommand::SetFamilyButtonAction {
                    button: FamilyButton::LeftSinglePress,
                    action: None,
                })
                .err(),
            Some(DispatchError::ButtonsUnavailable),
            "the A3945 registration has no one-command disable"
        );
        handle.close().await.expect("close scripted link");
        assert!(
            !sent_commands(&frames).contains(&BUTTON_COMMAND),
            "the refused button write reached the link"
        );
    }

    /// Only the equalizer needs both earbuds: the remaining writes of the family
    /// stay available while the TWS status reports one earbud.
    #[tokio::test(start_paused = true)]
    async fn one_earbud_keeps_the_other_settings_available() {
        // A3945 gaming mode and touch tone.
        let mut a3945_disconnected = body(A3945_FRAME);
        a3945_disconnected[1] = 0;
        a3945_disconnected[3] = u8::MAX;
        let mut gaming = a3945_disconnected.clone();
        gaming[68] = 1;
        let mut touch = gaming.clone();
        touch[66] = 1;
        let (handle, frames) = start_scripted(
            ModelDriver::A3945,
            vec![
                a3945_disconnected.clone(),
                a3945_disconnected,
                gaming.clone(),
                gaming,
                touch,
            ],
        );
        let state = ready(&handle).await;
        assert_eq!(state.tws_connected, Some(false));
        let state = applied(
            wait(
                handle
                    .dispatch(SessionCommand::SetGamingMode(true))
                    .expect("queue gaming mode"),
            )
            .await
            .expect("confirm gaming mode"),
        );
        assert_eq!(state.gaming_mode, Some(true));
        assert_eq!(state.tws_connected, Some(false));
        wait(
            handle
                .dispatch(SessionCommand::SetTouchTone(true))
                .expect("queue the touch tone"),
        )
        .await
        .expect("confirm the touch tone");
        handle.close().await.expect("close scripted link");
        let requests = sent_requests(&frames);
        assert!(requests.contains(&request(GAMING_MODE_COMMAND, &[1])));
        assert!(requests.contains(&request(TOUCH_TONE_COMMAND, &[1])));

        // A3959 ambient mode and auto power off.
        let mut a3959_disconnected = body(A3959_FRAME);
        a3959_disconnected[1] = 0;
        a3959_disconnected[3] = u8::MAX;
        let mut normal = a3959_disconnected.clone();
        normal[64] = 0x02;
        normal[66] = 0x02;
        let mut auto_power_off = normal.clone();
        auto_power_off[75] = 0;
        auto_power_off[76] = 0;
        let (handle, frames) = start_scripted(
            ModelDriver::A3959,
            vec![
                a3959_disconnected.clone(),
                a3959_disconnected,
                normal.clone(),
                normal,
                auto_power_off,
            ],
        );
        ready(&handle).await;
        let state = applied(
            wait(
                handle
                    .dispatch(SessionCommand::SetAmbientSoundMode(SoundMode::Normal))
                    .expect("queue the ambient mode"),
            )
            .await
            .expect("confirm the ambient mode"),
        );
        assert_eq!(state.sound_mode, Some(SoundMode::Normal));
        assert_eq!(state.tws_connected, Some(false));
        wait(
            handle
                .dispatch(SessionCommand::SetAutoPowerOff(
                    AutoPowerOffSetting::Disabled,
                ))
                .expect("queue the auto power off"),
        )
        .await
        .expect("confirm the auto power off");
        handle.close().await.expect("close scripted link");
        let requests = sent_requests(&frames);
        assert!(requests.contains(&request(
            SOUND_MODE_COMMAND,
            &[0x02, 0x55, 0x02, 0x00, 0x01, 0xff, 0x01]
        )));
        assert!(requests.contains(&request(AUTO_POWER_OFF_COMMAND, &[0x00, 0x00])));

        // A3944 and A3948 keep their touch tone and buttons available.
        for (model, frame) in [
            (ModelDriver::A3944, A3944_FRAME),
            (ModelDriver::A3948, A3948_FRAME),
        ] {
            let mut disconnected = body(frame);
            disconnected[1] = 0;
            disconnected[3] = u8::MAX;
            let mut touch = disconnected.clone();
            let offset = 72;
            touch[offset] = 0;
            let (handle, frames) =
                start_scripted(model, vec![disconnected.clone(), disconnected, touch]);
            ready(&handle).await;
            wait(
                handle
                    .dispatch(SessionCommand::SetTouchTone(false))
                    .expect("queue the touch tone"),
            )
            .await
            .expect("confirm the touch tone");
            handle.close().await.expect("close scripted link");
            assert!(
                sent_requests(&frames).contains(&request(TOUCH_TONE_COMMAND, &[0])),
                "{}",
                model.code()
            );
        }
    }

    fn equalizer_preset() -> SessionCommand {
        SessionCommand::ApplyQuickPreset(QuickPresetValues {
            equalizer: Some(EqualizerSetting {
                preset_id: 0,
                volume_adjustments: [0; 10],
            }),
            ..QuickPresetValues::default()
        })
    }

    fn sent_commands(frames: &Arc<Mutex<Vec<Bytes>>>) -> Vec<[u8; 2]> {
        frames
            .lock()
            .expect("request trace")
            .iter()
            .filter_map(|frame| command(frame))
            .collect()
    }

    fn sent_requests(frames: &Arc<Mutex<Vec<Bytes>>>) -> Vec<Bytes> {
        frames.lock().expect("request trace").clone()
    }

    /// Starts a session against fixed state frames and records the requests.
    ///
    /// The device answers every write with an empty acknowledgement and every
    /// state read with the next fixed frame; the last frame repeats. Replies are
    /// therefore independent of the writes under test.
    fn start_scripted(
        model: ModelDriver,
        states: Vec<Vec<u8>>,
    ) -> (SessionHandle, Arc<Mutex<Vec<Bytes>>>) {
        let frames = Arc::new(Mutex::new(Vec::new()));
        let handle = SessionRunner::start(
            ScriptedDevice::new(model, states, Arc::clone(&frames)),
            target(),
        );
        (handle, frames)
    }

    struct ScriptedDevice {
        identity: Bytes,
        states: Arc<Mutex<VecDeque<Vec<u8>>>>,
        fallback: Vec<u8>,
        frames: Arc<Mutex<Vec<Bytes>>>,
    }

    impl ScriptedDevice {
        fn new(model: ModelDriver, states: Vec<Vec<u8>>, frames: Arc<Mutex<Vec<Bytes>>>) -> Self {
            let fallback = states.last().cloned().expect("at least one fixed state");
            // The identity probe carries the fixed firmware prefix and the
            // synthetic serial of the same measured state layout.
            let identity = model_identity(model, &fallback);
            Self {
                identity,
                states: Arc::new(Mutex::new(states.into())),
                fallback,
                frames,
            }
        }
    }

    fn model_identity(model: ModelDriver, state: &[u8]) -> Bytes {
        let mut identity = Vec::with_capacity(26);
        identity.extend_from_slice(&state[6..16]);
        identity.extend_from_slice(&state[16..32]);
        assert_eq!(
            ModelDriver::identify(&identity),
            Ok(model),
            "the fixed identity names the model"
        );
        Bytes::from(identity)
    }

    #[async_trait]
    impl TransportProvider for ScriptedDevice {
        async fn connect(
            &self,
            _target: &ConnectTarget,
        ) -> Result<Box<dyn TransportLink>, TransportError> {
            Ok(Box::new(ScriptedLink {
                decoder: FrameDecoder::default(),
                identity: self.identity.clone(),
                states: Arc::clone(&self.states),
                fallback: self.fallback.clone(),
                frames: Arc::clone(&self.frames),
            }))
        }
    }

    struct ScriptedLink {
        decoder: FrameDecoder,
        identity: Bytes,
        states: Arc<Mutex<VecDeque<Vec<u8>>>>,
        fallback: Vec<u8>,
        frames: Arc<Mutex<Vec<Bytes>>>,
    }

    impl TransportLink for ScriptedLink {
        fn split(self: Box<Self>) -> (Box<dyn LinkTx>, Box<dyn LinkRx>) {
            let (replies, incoming) = tokio::sync::mpsc::unbounded_channel();
            (
                Box::new(ScriptedTx {
                    decoder: self.decoder,
                    identity: self.identity,
                    states: self.states,
                    fallback: self.fallback,
                    frames: self.frames,
                    replies,
                }),
                Box::new(ScriptedRx(incoming)),
            )
        }
    }

    struct ScriptedTx {
        decoder: FrameDecoder,
        identity: Bytes,
        states: Arc<Mutex<VecDeque<Vec<u8>>>>,
        fallback: Vec<u8>,
        frames: Arc<Mutex<Vec<Bytes>>>,
        replies: tokio::sync::mpsc::UnboundedSender<Bytes>,
    }

    #[async_trait]
    impl LinkTx for ScriptedTx {
        async fn send(&mut self, request: Bytes) -> Result<(), TransportError> {
            self.frames
                .lock()
                .expect("request trace")
                .push(request.clone());
            self.decoder.push(&request);
            while let Ok(Some(frame)) = self.decoder.next_frame() {
                if frame.direction != Direction::Outbound {
                    continue;
                }
                let reply = if frame.command == IDENTITY_COMMAND && frame.body.is_empty() {
                    encode_frame(Direction::Inbound, IDENTITY_COMMAND, &self.identity)
                } else if frame.command == STATE_COMMAND && frame.body.is_empty() {
                    let mut states = self.states.lock().expect("scripted state frames");
                    let state = states.pop_front().unwrap_or_else(|| self.fallback.clone());
                    encode_frame(Direction::Inbound, STATE_COMMAND, &state)
                } else {
                    encode_frame(Direction::Inbound, frame.command, &[])
                }
                .map_err(|_| TransportError::Closed)?;
                self.replies
                    .send(reply)
                    .map_err(|_| TransportError::Closed)?;
            }
            Ok(())
        }

        async fn close(&mut self) {}
    }

    struct ScriptedRx(tokio::sync::mpsc::UnboundedReceiver<Bytes>);

    #[async_trait]
    impl LinkRx for ScriptedRx {
        async fn recv(&mut self) -> Result<Bytes, TransportError> {
            self.0.recv().await.ok_or(TransportError::Closed)
        }
    }

    /// Touch tone is the one additional setting the family shares; its command
    /// and one-byte body come from the legacy flag module and its state byte is
    /// documented by every family parser.
    #[tokio::test(start_paused = true)]
    async fn confirms_touch_tone_on_every_family_model() {
        for (model, frame, offset, initial, requested) in [
            (ModelDriver::A3944, A3944_FRAME, 72, true, false),
            (ModelDriver::A3945, A3945_FRAME, 66, false, true),
            (ModelDriver::A3948, A3948_FRAME, 72, true, false),
            (ModelDriver::A3959, A3959_FRAME, 72, true, false),
        ] {
            let initial_state = body(frame);
            let mut changed = initial_state.clone();
            changed[offset] = u8::from(requested);
            let (handle, frames) =
                start_scripted(model, vec![initial_state.clone(), initial_state, changed]);
            assert_eq!(
                ready(&handle).await.touch_tone,
                Some(initial),
                "{}",
                model.code()
            );
            let state = applied(
                wait(
                    handle
                        .dispatch(SessionCommand::SetTouchTone(requested))
                        .expect("queue the touch tone"),
                )
                .await
                .expect("confirm the touch tone"),
            );
            assert_eq!(state.touch_tone, Some(requested), "{}", model.code());
            handle.close().await.expect("close scripted link");
            assert!(
                sent_requests(&frames)
                    .contains(&request(TOUCH_TONE_COMMAND, &[u8::from(requested)])),
                "{}",
                model.code()
            );
        }
    }

    #[tokio::test(start_paused = true)]
    async fn a3945_confirms_the_wearing_detection_flag_by_read_back() {
        let initial = body(A3945_FRAME);
        let mut enabled = initial.clone();
        enabled[openscl4_models::A3945_WEARING_DETECTION] = 1;
        let replay = Replay(VecDeque::from([
            (request(IDENTITY_COMMAND, &[]), None),
            (request(STATE_COMMAND, &[]), Some(inbound(&initial))),
            (request(STATE_COMMAND, &[]), Some(inbound(&initial))),
            (
                Bytes::from_static(WEARING_DETECTION_ON_FRAME),
                Some(Bytes::from_static(WEARING_DETECTION_ACK)),
            ),
            (request(STATE_COMMAND, &[]), Some(inbound(&enabled))),
        ]));
        let handle = SessionRunner::start(replay, target());
        assert_eq!(ready(&handle).await.wearing_detection, Some(false));
        let state = applied(
            wait(
                handle
                    .dispatch(SessionCommand::SetWearingDetection(true))
                    .expect("queue wearing detection"),
            )
            .await
            .expect("confirm wearing detection"),
        );
        assert_eq!(state.wearing_detection, Some(true));
        handle.close().await.expect("close virtual link");
    }

    #[tokio::test(start_paused = true)]
    async fn an_unknown_wearing_detection_byte_is_refused_before_the_frame() {
        let mut initial = body(A3945_FRAME);
        initial[openscl4_models::A3945_WEARING_DETECTION] = 2;
        let (handle, frames) = start_scripted(ModelDriver::A3945, vec![initial]);
        assert_eq!(ready(&handle).await.wearing_detection, None);
        assert!(matches!(
            handle.dispatch(SessionCommand::SetWearingDetection(true)),
            Err(DispatchError::WearingDetectionUnavailable)
        ));
        handle.close().await.expect("close scripted link");
        assert!(!sent_commands(&frames).contains(&WEARING_DETECTION_COMMAND));
    }

    #[tokio::test(start_paused = true)]
    async fn reset_buttons_is_accepted_only_with_the_device_acknowledgement() {
        for (model, frame) in [
            (ModelDriver::A3945, A3945_FRAME),
            (ModelDriver::A3948, A3948_FRAME),
            (ModelDriver::A3959, A3959_FRAME),
        ] {
            let initial = body(frame);
            let replay = Replay(VecDeque::from([
                (request(IDENTITY_COMMAND, &[]), None),
                (request(STATE_COMMAND, &[]), Some(inbound(&initial))),
                (request(STATE_COMMAND, &[]), Some(inbound(&initial))),
                (
                    Bytes::from_static(BUTTON_RESET_FRAME),
                    Some(Bytes::from_static(BUTTON_RESET_ACK)),
                ),
                (request(STATE_COMMAND, &[]), Some(inbound(&initial))),
            ]));
            let handle = SessionRunner::start(replay, target());
            ready(&handle).await;
            let outcome = wait(
                handle
                    .dispatch(SessionCommand::ResetButtons)
                    .expect("queue the reset"),
            )
            .await
            .expect("acknowledged reset");
            let CommandOutcome::Accepted(state) = outcome else {
                panic!("a reset has no read-back confirmation: {outcome:?}");
            };
            assert_eq!(state.model, model, "{}", model.code());
            handle.close().await.expect("close virtual link");
        }
    }

    #[tokio::test(start_paused = true)]
    async fn reset_buttons_without_an_acknowledgement_is_unconfirmed() {
        let initial = body(A3945_FRAME);
        // A missed acknowledgement is not reconciled with a state read: only
        // the acknowledgement may accept the reset, so no fallback read follows.
        let replay = Replay(VecDeque::from([
            (request(IDENTITY_COMMAND, &[]), None),
            (request(STATE_COMMAND, &[]), Some(inbound(&initial))),
            (request(STATE_COMMAND, &[]), Some(inbound(&initial))),
            (Bytes::from_static(BUTTON_RESET_FRAME), None),
        ]));
        let handle = SessionRunner::start(replay, target());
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
        handle.close().await.expect("close virtual link");
    }

    #[tokio::test(start_paused = true)]
    async fn the_a3944_does_not_register_the_button_reset() {
        let initial = body(A3944_FRAME);
        let replay = Replay(VecDeque::from([
            (request(IDENTITY_COMMAND, &[]), None),
            (request(STATE_COMMAND, &[]), Some(inbound(&initial))),
        ]));
        let handle = SessionRunner::start(replay, target());
        ready(&handle).await;
        let result = wait(
            handle
                .dispatch(SessionCommand::ResetButtons)
                .expect("queue the refused reset"),
        )
        .await;
        assert_eq!(
            result,
            Err(CommandError::Model(ModelError::InvalidButtonReset))
        );
        handle.close().await.expect("close virtual link");
    }

    #[tokio::test(start_paused = true)]
    async fn a3959_submodes_write_one_frame_and_confirm_by_read_back() {
        let initial = body(A3959_FRAME);
        let cases: [(SessionCommand, &[u8], usize, u8); 4] = [
            (
                SessionCommand::SetNoiseCancelingMode(A3959NoiseCancelingMode::Adaptive),
                NC_ADAPTIVE_FRAME,
                67,
                1,
            ),
            (
                SessionCommand::SetManualNoiseCanceling(3),
                MANUAL_3_FRAME,
                65,
                0x35,
            ),
            (
                SessionCommand::SetAdaptiveNoiseCancelingSensitivity(7),
                SENSITIVITY_7_FRAME,
                69,
                7,
            ),
            (
                SessionCommand::SetWindNoiseSuppression(false),
                WIND_OFF_FRAME,
                68,
                0,
            ),
        ];
        for (command, expected_frame, offset, value) in cases {
            let mut changed = initial.clone();
            changed[offset] = value;
            let replay = Replay(VecDeque::from([
                (request(IDENTITY_COMMAND, &[]), None),
                (request(STATE_COMMAND, &[]), Some(inbound(&initial))),
                (request(STATE_COMMAND, &[]), Some(inbound(&initial))),
                (
                    Bytes::from_static(expected_frame),
                    Some(Bytes::from_static(SOUND_MODE_ACK)),
                ),
                (request(STATE_COMMAND, &[]), Some(inbound(&changed))),
            ]));
            let handle = SessionRunner::start(replay, target());
            ready(&handle).await;
            let state = applied(
                wait(handle.dispatch(command).expect("queue the sub-mode"))
                    .await
                    .expect("confirm the sub-mode"),
            );
            let modes = state.a3959_sound_modes().expect("A3959 sound modes");
            match command {
                SessionCommand::SetNoiseCancelingMode(mode) => {
                    assert_eq!(modes.noise_canceling_mode, mode);
                }
                SessionCommand::SetManualNoiseCanceling(level) => {
                    assert_eq!(modes.manual_noise_canceling, level);
                }
                SessionCommand::SetAdaptiveNoiseCancelingSensitivity(level) => {
                    assert_eq!(modes.adaptive_sensitivity, level);
                }
                SessionCommand::SetWindNoiseSuppression(enabled) => {
                    assert_eq!(modes.wind_noise_suppression, enabled);
                }
                _ => panic!("unexpected sub-mode command"),
            }
            handle.close().await.expect("close virtual link");
        }
    }

    #[tokio::test(start_paused = true)]
    async fn a3959_multi_scene_submode_is_a_single_write_in_the_multi_scene_mode() {
        let mut initial = body(A3959_FRAME);
        initial[67] = 2;
        let mut changed = initial.clone();
        changed[70] = 2;
        let replay = Replay(VecDeque::from([
            (request(IDENTITY_COMMAND, &[]), None),
            (request(STATE_COMMAND, &[]), Some(inbound(&initial))),
            (request(STATE_COMMAND, &[]), Some(inbound(&initial))),
            (
                Bytes::from_static(MULTI_INDOOR_FRAME),
                Some(Bytes::from_static(SOUND_MODE_ACK)),
            ),
            (request(STATE_COMMAND, &[]), Some(inbound(&changed))),
        ]));
        let handle = SessionRunner::start(replay, target());
        ready(&handle).await;
        let state = applied(
            wait(
                handle
                    .dispatch(SessionCommand::SetMultiSceneNoiseCanceling(
                        A3959MultiScene::Indoor,
                    ))
                    .expect("queue the multi-scene sub-mode"),
            )
            .await
            .expect("confirm the multi-scene sub-mode"),
        );
        assert_eq!(
            state
                .a3959_sound_modes()
                .expect("A3959 sound modes")
                .multi_scene,
            Some(A3959MultiScene::Indoor)
        );
        handle.close().await.expect("close virtual link");
    }

    #[tokio::test(start_paused = true)]
    async fn a3959_submode_read_back_mismatch_is_typed() {
        let initial = body(A3959_FRAME);
        let mut exchanges = VecDeque::from([
            (request(IDENTITY_COMMAND, &[]), None),
            (request(STATE_COMMAND, &[]), Some(inbound(&initial))),
            (request(STATE_COMMAND, &[]), Some(inbound(&initial))),
            (
                Bytes::from_static(NC_ADAPTIVE_FRAME),
                Some(Bytes::from_static(SOUND_MODE_ACK)),
            ),
        ]);
        for _ in 0..READ_BACK_REPLIES {
            exchanges.push_back((request(STATE_COMMAND, &[]), Some(inbound(&initial))));
        }
        let handle = SessionRunner::start(Replay(exchanges), target());
        ready(&handle).await;
        let result = wait(
            handle
                .dispatch(SessionCommand::SetNoiseCancelingMode(
                    A3959NoiseCancelingMode::Adaptive,
                ))
                .expect("queue the sub-mode"),
        )
        .await;
        assert_eq!(
            result,
            Err(CommandError::SoundModeSettingMismatch {
                requested: openscl4_models::A3959SoundModeSetting::NoiseCanceling(
                    A3959NoiseCancelingMode::Adaptive,
                ),
                observed: Some(openscl4_models::A3959SoundModeSetting::NoiseCanceling(
                    A3959NoiseCancelingMode::Manual,
                )),
            })
        );
        handle.close().await.expect("close virtual link");
    }

    #[tokio::test(start_paused = true)]
    async fn a3959_submodes_run_the_ordered_legacy_migration_steps() {
        // The virtual device applies every step of the ordered `06 81` plan, so
        // the fresh read-back confirms the final block of the migration.
        for command in [
            SessionCommand::SetNoiseCancelingMode(A3959NoiseCancelingMode::Adaptive),
            SessionCommand::SetWindNoiseSuppression(false),
            SessionCommand::SetMultiSceneNoiseCanceling(A3959MultiScene::Indoor),
        ] {
            let handle = SessionRunner::start(VirtualA3959, target());
            ready(&handle).await;
            let outcome = wait(handle.dispatch(command).expect("queue the migration")).await;
            applied(outcome.expect("applied migration"));
            handle.close().await.expect("close virtual link");
        }
    }
    #[tokio::test(start_paused = true)]
    async fn a3959_submode_values_outside_the_legacy_range_are_refused() {
        let initial = body(A3959_FRAME);
        for command in [
            SessionCommand::SetManualNoiseCanceling(0),
            SessionCommand::SetManualNoiseCanceling(6),
            SessionCommand::SetAdaptiveNoiseCancelingSensitivity(11),
        ] {
            let replay = Replay(VecDeque::from([
                (request(IDENTITY_COMMAND, &[]), None),
                (request(STATE_COMMAND, &[]), Some(inbound(&initial))),
            ]));
            let handle = SessionRunner::start(replay, target());
            ready(&handle).await;
            let result = wait(handle.dispatch(command).expect("queue the refused value")).await;
            handle.close().await.expect("close virtual link");
            assert_eq!(
                result,
                Err(CommandError::Model(ModelError::InvalidSoundModeWrite))
            );
        }

        // A model without the seven-byte block refuses the sub-mode command.
        let initial = body(A3944_FRAME);
        let replay = Replay(VecDeque::from([
            (request(IDENTITY_COMMAND, &[]), None),
            (request(STATE_COMMAND, &[]), Some(inbound(&initial))),
        ]));
        let handle = SessionRunner::start(replay, target());
        ready(&handle).await;
        let result = wait(
            handle
                .dispatch(SessionCommand::SetWindNoiseSuppression(true))
                .expect("queue the refused sub-mode"),
        )
        .await;
        handle.close().await.expect("close virtual link");
        assert_eq!(
            result,
            Err(CommandError::Model(ModelError::InvalidSoundModeWrite))
        );
    }

    async fn assert_a3944_reference<P: TransportProvider>(provider: P) {
        let (handle, frames) = start(provider);
        let state = ready(&handle).await;
        assert_eq!(state.model, ModelDriver::A3944);
        assert_eq!(state.battery.left, Some(100));
        assert_eq!(state.battery.right, Some(100));
        assert_eq!(state.battery.case, None);
        assert_eq!(firmware(&state), versions("02.27", "02.27"));
        assert_eq!(
            state.equalizer,
            Some(EqualizerSetting {
                preset_id: 0,
                volume_adjustments: [0, 0, 0, 0, 0, 0, 0, 0, 0, -120],
            })
        );
        assert_eq!(state.sound_mode, None);
        assert_eq!(state.gaming_mode, None);
        assert_eq!(trace(&frames), vec![[0x01, 0x05], [0x01, 0x01]]);
        handle.close().await.expect("close virtual link");
    }

    async fn assert_a3945_reference<P: TransportProvider>(provider: P) {
        let (handle, _) = start(provider);
        let state = ready(&handle).await;
        assert_eq!(state.model, ModelDriver::A3945);
        assert_eq!(state.battery.left, Some(0));
        assert_eq!(state.battery.right, Some(0));
        assert_eq!(state.battery.case, Some(0));
        assert_eq!(firmware(&state), versions("00.00", "00.00"));
        assert_eq!(state.equalizer, Some(A3945_INITIAL_LEFT));
        assert_eq!(state.equalizer_left, Some(A3945_INITIAL_LEFT));
        assert_eq!(state.gaming_mode, Some(false));
        assert_eq!(state.tws_connected, Some(true));
        assert_eq!(state.touch_tone, Some(false));
        handle.close().await.expect("close virtual link");
    }

    async fn assert_a3948_reference<P: TransportProvider>(provider: P) {
        let (handle, _) = start(provider);
        let state = ready(&handle).await;
        assert_eq!(state.model, ModelDriver::A3948);
        assert_eq!(state.battery.left, Some(100));
        assert_eq!(state.battery.right, Some(100));
        assert_eq!(
            state.equalizer,
            Some(EqualizerSetting {
                preset_id: 2,
                volume_adjustments: [40, 30, 10, 0, 0, 0, 0, 0, 0, -120],
            })
        );
        handle.close().await.expect("close virtual link");
    }

    async fn assert_a3959_reference<P: TransportProvider>(provider: P) {
        let (handle, _) = start(provider);
        let state = ready(&handle).await;
        assert_eq!(state.model, ModelDriver::A3959);
        assert_eq!(state.battery.left, Some(50));
        assert_eq!(state.battery.right, Some(60));
        assert_eq!(firmware(&state), versions("01.64", "01.64"));
        assert_eq!(state.sound_mode, Some(SoundMode::NoiseCanceling));
        assert_eq!(state.gaming_mode, Some(false));
        assert_eq!(
            state.auto_power_off,
            Some(AutoPowerOff {
                enabled: true,
                duration: 0,
            })
        );
        handle.close().await.expect("close virtual link");
    }

    async fn apply_equalizer(handle: &SessionHandle, setting: EqualizerSetting) -> DeviceState {
        applied(
            wait(
                handle
                    .dispatch(SessionCommand::ApplyQuickPreset(QuickPresetValues {
                        equalizer: Some(setting),
                        ..QuickPresetValues::default()
                    }))
                    .expect("queue the equalizer change"),
            )
            .await
            .expect("confirm the equalizer change"),
        )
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

    fn body(frame: &[u8]) -> Vec<u8> {
        assert_eq!(frame[5..7], [0x01, 0x01]);
        frame[9..frame.len() - 1].to_vec()
    }

    fn request(command: [u8; 2], body: &[u8]) -> Bytes {
        encode_frame(Direction::Outbound, command, body).expect("outbound frame")
    }

    fn inbound(body: &[u8]) -> Bytes {
        encode_frame(Direction::Inbound, STATE_COMMAND, body).expect("inbound state frame")
    }

    fn firmware(state: &DeviceState) -> (Option<String>, Option<String>) {
        (
            state.firmware_left.map(|version| version.to_string()),
            state.firmware_right.map(|version| version.to_string()),
        )
    }

    fn versions(left: &str, right: &str) -> (Option<String>, Option<String>) {
        (Some(left.to_owned()), Some(right.to_owned()))
    }

    fn command(frame: &[u8]) -> Option<[u8; 2]> {
        frame.get(5..7)?.try_into().ok()
    }

    fn trace(frames: &Arc<Mutex<Vec<Bytes>>>) -> Vec<[u8; 2]> {
        frames
            .lock()
            .expect("request trace")
            .iter()
            .filter_map(|frame| command(frame))
            .collect()
    }

    fn start<P: TransportProvider>(provider: P) -> (SessionHandle, Arc<Mutex<Vec<Bytes>>>) {
        let frames = Arc::new(Mutex::new(Vec::new()));
        let handle = SessionRunner::start(
            Recording {
                inner: provider,
                frames: Arc::clone(&frames),
            },
            target(),
        );
        (handle, frames)
    }

    struct Recording<P> {
        inner: P,
        frames: Arc<Mutex<Vec<Bytes>>>,
    }

    #[async_trait]
    impl<P: TransportProvider> TransportProvider for Recording<P> {
        async fn connect(
            &self,
            target: &ConnectTarget,
        ) -> Result<Box<dyn TransportLink>, TransportError> {
            let (tx, rx) = self.inner.connect(target).await?.split();
            Ok(Box::new(RecordingLink {
                tx: RecordingTx {
                    inner: tx,
                    frames: Arc::clone(&self.frames),
                },
                rx,
            }))
        }
    }

    struct RecordingLink {
        tx: RecordingTx,
        rx: Box<dyn LinkRx>,
    }

    impl TransportLink for RecordingLink {
        fn split(self: Box<Self>) -> (Box<dyn LinkTx>, Box<dyn LinkRx>) {
            (Box::new(self.tx), self.rx)
        }
    }

    struct RecordingTx {
        inner: Box<dyn LinkTx>,
        frames: Arc<Mutex<Vec<Bytes>>>,
    }

    #[async_trait]
    impl LinkTx for RecordingTx {
        async fn send(&mut self, request: Bytes) -> Result<(), TransportError> {
            self.frames
                .lock()
                .expect("request trace")
                .push(request.clone());
            self.inner.send(request).await
        }

        async fn close(&mut self) {
            self.inner.close().await;
        }
    }

    /// The snapshot of a command confirmed by a read-back. A reset-style
    /// acknowledgement is not a read-back confirmation and must not pass here.
    #[tokio::test(start_paused = true)]
    async fn a3959_surround_sound_and_low_battery_are_confirmed_from_the_state() {
        let handle = SessionRunner::start(VirtualA3959, target());
        ready(&handle).await;
        for command in [
            SessionCommand::SetSurroundSound(true),
            SessionCommand::SetLowBatteryPrompt(false),
        ] {
            let outcome = wait(handle.dispatch(command).expect("queue the flag write")).await;
            applied(outcome.expect("flag write applied"));
        }
        let view = handle.confirmed_view().await.expect("confirmed view");
        let ConnectionState::Ready(state) = view.connection else {
            panic!("expected a confirmed state");
        };
        assert_eq!(state.surround_sound, Some(true));
        assert_eq!(state.settings.low_battery_prompt, Some(false));
        handle.close().await.expect("close virtual link");
    }

    #[tokio::test(start_paused = true)]
    async fn a3959_multipoint_actions_are_confirmed_by_a_fresh_complete_list() {
        let handle = SessionRunner::start(VirtualA3959, target());
        ready(&handle).await;
        let view = handle.confirmed_view().await.expect("confirmed view");
        let peers = view.peers.clone().expect("the enabled multipoint list");
        assert!(peers.len() >= 2);
        let connected = peers
            .iter()
            .find(|peer| peer.connected)
            .expect("a connected peer");
        let disconnected = peers
            .iter()
            .find(|peer| !peer.connected)
            .expect("a remembered disconnected peer");
        for command in [
            SessionCommand::DisconnectPeer { id: connected.id },
            SessionCommand::ConnectPeer { id: connected.id },
            SessionCommand::ForgetPeer {
                id: disconnected.id,
            },
        ] {
            let outcome = wait(handle.dispatch(command).expect("queue the peer action")).await;
            applied(outcome.expect("peer action applied"));
        }
        handle.close().await.expect("close virtual link");
    }
    fn applied(outcome: CommandOutcome) -> DeviceState {
        match outcome {
            CommandOutcome::Applied(state) => state,
            CommandOutcome::Accepted(_) => panic!("expected a read-back confirmation"),
            other => panic!("expected an applied state write, got {other:?}"),
        }
    }
}

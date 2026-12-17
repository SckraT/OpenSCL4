//! End-to-end sessions for the measured Liberty 4 NC and P40i formats.
//!
//! Each test drives `SessionRunner` on a scripted transport. Every outbound
//! frame is compared byte for byte with the published reference, and every
//! write is confirmed by the independent device replies that follow it.

#![forbid(unsafe_code)]

#[cfg(test)]
#[path = "support/capture_replay.rs"]
mod capture_replay;

#[cfg(test)]
mod tests {
    use std::{
        collections::VecDeque,
        sync::{
            Arc, Mutex,
            atomic::{AtomicBool, Ordering},
        },
        time::Duration,
    };

    use async_trait::async_trait;
    use bytes::Bytes;
    use openscl4_models::{
        A3947_BUTTONS, A3947_EQUALIZER_BANDS, A3947_GAMING_MODE, A3947_GAMING_MODE_COMMAND,
        A3947_SOUND_MODE_FIELDS, A3955_AMBIENT_SOUND_MODE_CYCLE, A3955_BUTTONS,
        A3955_EQUALIZER_BANDS, A3955_SOUND_MODE_FIELDS, AmbientSoundModeCycle,
        AmbientSoundModeCycleState, AutoPowerOff, AutoPowerOffSetting, EqualizerSetting,
        ExtendedSoundModeSetting, FamilyButton, ImmersiveExperience, LimitHighVolume, ModelError,
        MultiSceneNoiseCanceling, NoiseCancelingMode, SoundMode, TransparencyMode,
        TransportationMode, VolumeLimitRefreshRate,
    };
    use openscl4_protocol::{Direction, FrameDecoder, encode_frame};
    use openscl4_session::{
        CommandError, CommandOutcome, ConnectionState, DeviceState, DispatchError,
        PresetFieldMismatch, SessionCommand, SessionHandle, SessionRunner,
    };
    use openscl4_transport::{
        ConnectTarget, LinkRx, LinkTx, RedactedMac, TransportError, TransportLink,
        TransportProvider,
    };
    use openscl4_transport_mock::{VirtualA3947, VirtualA3955};

    use super::capture_replay::Replay;

    // Reference wire opcodes from the legacy fixtures and packet builders.
    const IDENTITY_COMMAND: [u8; 2] = [0x01, 0x05];
    const STATE_COMMAND: [u8; 2] = [0x01, 0x01];
    const SOUND_MODE_COMMAND: [u8; 2] = [0x06, 0x81];
    const SOUND_MODE_CYCLE_COMMAND: [u8; 2] = [0x06, 0x82];
    const EQUALIZER_COMMAND: [u8; 2] = [0x03, 0x87];
    const IMMERSIVE_EXPERIENCE_COMMAND: [u8; 2] = [0x12, 0x81];

    /// The legacy `SetAmbientSoundModeCycle` body for transparency and normal:
    /// the three low bits of the one-byte mask are the transferred setting.
    const A3955_CYCLE_WRITE: [u8; 1] = [0x06];
    /// The exact legacy-derived outbound `06 82` frame for [`A3955_CYCLE_WRITE`]:
    /// header `08 EE`, command `06 82`, length `0B 00`, body `06`, checksum `8F`.
    const A3955_CYCLE_FRAME: &[u8] = b"\x08\xee\x00\x00\x00\x06\x82\x0b\x00\x06\x8f";
    /// The measured P40i cycle byte: the three documented flags occupy its low
    /// bits and the reserved upper bits are outside the transferred setting.
    const A3955_MEASURED_CYCLE: u8 = 0x35;

    /// The masked `01 01` state responses from `core/data` and the measured
    /// equalizer write bodies from the legacy golden tests.
    const A3947_STATE: &[u8] = include_bytes!("../../../data/a3947-pilot-state.bin");
    const A3955_STATE: &[u8] = include_bytes!("../../../data/a3955-pilot-state.bin");
    const A3947_EQ_WRITE: &[u8] = include_bytes!("../../../data/a3947-eq-write.bin");
    const A3955_EQ_WRITE: &[u8] = include_bytes!("../../../data/a3955-eq-write.bin");
    const BUTTON_COMMAND: [u8; 2] = [0x04, 0x81];
    const BUTTON_ENABLED_COMMAND: [u8; 2] = [0x04, 0x83];
    const RESET_BUTTONS_COMMAND: [u8; 2] = [0x04, 0x82];
    const AUTO_POWER_OFF_COMMAND: [u8; 2] = [0x01, 0x86];
    const ANC_PERSONALIZED_COMMAND: [u8; 2] = [0x03, 0x90];

    const A3947_CURVE: EqualizerSetting = EqualizerSetting {
        preset_id: 0xfefe,
        volume_adjustments: [0, 1, 2, 3, 4, 5, 6, 7, 0, 0],
    };
    const A3955_CURVE: EqualizerSetting = EqualizerSetting {
        preset_id: 0xfefe,
        volume_adjustments: [60, -60, 60, -60, 60, -60, 60, -60, 0, 0],
    };

    #[tokio::test(start_paused = true)]
    async fn confirms_liberty_sound_mode_gaming_and_equalizer_from_preset_replies() {
        let initial = fixture_body(A3947_STATE);
        let normal = with_byte(&initial, 126, 0x02);
        let gaming = with_byte(&initial, 143, 0x01);
        let custom = with_equalizer(&initial, A3947_EQ_WRITE, 37..39, 39..59);
        let replay = Replay(VecDeque::from([
            (request(IDENTITY_COMMAND, &[]), None),
            (
                request(STATE_COMMAND, &[]),
                Some(inbound(STATE_COMMAND, &initial)),
            ),
            // Normal ambient mode, confirmed by a fresh state response.
            (
                request(STATE_COMMAND, &[]),
                Some(inbound(STATE_COMMAND, &initial)),
            ),
            (
                request(
                    SOUND_MODE_COMMAND,
                    &[0x02, 0x50, 0x01, 0x00, 0x01, 0x01, 0x03],
                ),
                Some(ack(SOUND_MODE_COMMAND)),
            ),
            (
                request(STATE_COMMAND, &[]),
                Some(inbound(STATE_COMMAND, &normal)),
            ),
            // Restore noise canceling.
            (
                request(STATE_COMMAND, &[]),
                Some(inbound(STATE_COMMAND, &normal)),
            ),
            (
                request(
                    SOUND_MODE_COMMAND,
                    &[0x00, 0x50, 0x01, 0x00, 0x01, 0x01, 0x03],
                ),
                Some(ack(SOUND_MODE_COMMAND)),
            ),
            (
                request(STATE_COMMAND, &[]),
                Some(inbound(STATE_COMMAND, &initial)),
            ),
            // Gaming mode is the Liberty 4 NC specific flag.
            (
                request(STATE_COMMAND, &[]),
                Some(inbound(STATE_COMMAND, &initial)),
            ),
            (
                request(A3947_GAMING_MODE_COMMAND, &[0x01]),
                Some(ack(A3947_GAMING_MODE_COMMAND)),
            ),
            (
                request(STATE_COMMAND, &[]),
                Some(inbound(STATE_COMMAND, &gaming)),
            ),
            // Equalizer write, confirmed by the derived read-back state.
            (
                request(STATE_COMMAND, &[]),
                Some(inbound(STATE_COMMAND, &initial)),
            ),
            (
                request(EQUALIZER_COMMAND, A3947_EQ_WRITE),
                Some(ack(EQUALIZER_COMMAND)),
            ),
            (
                request(STATE_COMMAND, &[]),
                Some(inbound(STATE_COMMAND, &custom)),
            ),
        ]));
        let handle = SessionRunner::start(replay, target());
        let baseline = ready(&handle).await;
        assert_eq!(baseline.model, openscl4_session::ModelDriver::A3947);
        assert_eq!(baseline.battery.left, Some(40));
        assert_eq!(baseline.battery.right, Some(80));
        assert_eq!(baseline.battery.case, Some(40));
        assert_eq!(
            baseline.firmware_left.map(|version| version.to_string()),
            Some("05.88".to_owned())
        );
        assert_eq!(baseline.sound_mode, Some(SoundMode::NoiseCanceling));
        assert_eq!(baseline.gaming_mode, Some(false));
        assert_eq!(
            baseline.auto_power_off,
            Some(AutoPowerOff {
                enabled: true,
                duration: 1,
            })
        );
        assert_eq!(baseline.tws_connected, Some(true));

        let normal_state = applied(
            wait(
                handle
                    .dispatch(SessionCommand::SetAmbientSoundMode(SoundMode::Normal))
                    .expect("queue normal"),
            )
            .await
            .expect("confirm normal"),
        );
        assert_eq!(normal_state.sound_mode, Some(SoundMode::Normal));

        let restored = applied(
            wait(
                handle
                    .dispatch(SessionCommand::SetAmbientSoundMode(
                        SoundMode::NoiseCanceling,
                    ))
                    .expect("queue restore"),
            )
            .await
            .expect("confirm restore"),
        );
        assert_eq!(restored.sound_mode, Some(SoundMode::NoiseCanceling));

        let gaming_state = applied(
            wait(
                handle
                    .dispatch(SessionCommand::SetGamingMode(true))
                    .expect("queue gaming mode"),
            )
            .await
            .expect("confirm gaming mode"),
        );
        assert_eq!(gaming_state.gaming_mode, Some(true));

        let eq_state = applied(
            wait(
                handle
                    .dispatch(SessionCommand::ApplyQuickPreset(
                        openscl4_session::QuickPresetValues {
                            equalizer: Some(A3947_CURVE),
                            ..openscl4_session::QuickPresetValues::default()
                        },
                    ))
                    .expect("queue the equalizer curve"),
            )
            .await
            .expect("confirm the equalizer curve"),
        );
        assert_eq!(eq_state.equalizer, Some(A3947_CURVE));
        assert_eq!(eq_state.equalizer_left, Some(A3947_CURVE));
        assert_eq!(eq_state.equalizer_right, Some(A3947_CURVE));
        assert_eq!(ready(&handle).await.equalizer, Some(A3947_CURVE));
        handle.close().await.expect("close virtual link");
    }

    /// Regression: the review found that a read-back which changes only the
    /// first equalizer channel was reported as `Applied` for the stereo write.
    /// This reply keeps the second channel at the fresh state's curve.
    #[tokio::test(start_paused = true)]
    async fn a_liberty_equalizer_read_back_of_one_channel_is_not_applied() {
        let initial = fixture_body(A3947_STATE);
        let first_channel_only = with_first_channel(&initial, A3947_EQ_WRITE);
        let mut exchanges = VecDeque::from([
            (request(IDENTITY_COMMAND, &[]), None),
            (
                request(STATE_COMMAND, &[]),
                Some(inbound(STATE_COMMAND, &initial)),
            ),
            // The fresh state the write is resolved against.
            (
                request(STATE_COMMAND, &[]),
                Some(inbound(STATE_COMMAND, &initial)),
            ),
            (
                request(EQUALIZER_COMMAND, A3947_EQ_WRITE),
                Some(ack(EQUALIZER_COMMAND)),
            ),
        ]);
        // Every read-back up to the deadline reports the partial update: the
        // first channel carries the requested curve while the second keeps the
        // fresh state's curve. The session reads again on its read-back interval
        // until the reply deadline expires.
        for _ in 0..15 {
            exchanges.push_back((
                request(STATE_COMMAND, &[]),
                Some(inbound(STATE_COMMAND, &first_channel_only)),
            ));
        }
        let handle = SessionRunner::start(Replay(exchanges), target());
        ready(&handle).await;

        let result = wait(
            handle
                .dispatch(SessionCommand::ApplyQuickPreset(
                    openscl4_session::QuickPresetValues {
                        equalizer: Some(A3947_CURVE),
                        ..openscl4_session::QuickPresetValues::default()
                    },
                ))
                .expect("queue the equalizer curve"),
        )
        .await;
        let Err(CommandError::PresetMismatch {
            field:
                PresetFieldMismatch::Equalizer { .. } | PresetFieldMismatch::StereoEqualizer { .. },
            ..
        }) = result
        else {
            panic!("a one-channel read-back must not confirm the stereo write: {result:?}");
        };
        handle.close().await.expect("close virtual link");
    }

    #[tokio::test(start_paused = true)]
    async fn confirms_p40i_sound_mode_and_equalizer_from_preset_replies() {
        let initial = fixture_body(A3955_STATE);
        let transparency = with_byte(&initial, 119, 0x01);
        let custom = with_equalizer(&initial, A3955_EQ_WRITE, 38..40, 40..60);
        let replay = Replay(VecDeque::from([
            (request(IDENTITY_COMMAND, &[]), None),
            (
                request(STATE_COMMAND, &[]),
                Some(inbound(STATE_COMMAND, &initial)),
            ),
            // Transparency, confirmed by a fresh state response.
            (
                request(STATE_COMMAND, &[]),
                Some(inbound(STATE_COMMAND, &initial)),
            ),
            (
                request(
                    SOUND_MODE_COMMAND,
                    &[0x01, 0x51, 0x01, 0x02, 0x01, 0xff, 0x01],
                ),
                Some(ack(SOUND_MODE_COMMAND)),
            ),
            (
                request(STATE_COMMAND, &[]),
                Some(inbound(STATE_COMMAND, &transparency)),
            ),
            // Restore noise canceling.
            (
                request(STATE_COMMAND, &[]),
                Some(inbound(STATE_COMMAND, &transparency)),
            ),
            (
                request(
                    SOUND_MODE_COMMAND,
                    &[0x00, 0x51, 0x01, 0x02, 0x01, 0xff, 0x01],
                ),
                Some(ack(SOUND_MODE_COMMAND)),
            ),
            (
                request(STATE_COMMAND, &[]),
                Some(inbound(STATE_COMMAND, &initial)),
            ),
            // Equalizer write, confirmed by the derived read-back state.
            (
                request(STATE_COMMAND, &[]),
                Some(inbound(STATE_COMMAND, &initial)),
            ),
            (
                request(EQUALIZER_COMMAND, A3955_EQ_WRITE),
                Some(ack(EQUALIZER_COMMAND)),
            ),
            (
                request(STATE_COMMAND, &[]),
                Some(inbound(STATE_COMMAND, &custom)),
            ),
        ]));
        let handle = SessionRunner::start(replay, target());
        let baseline = ready(&handle).await;
        assert_eq!(baseline.model, openscl4_session::ModelDriver::A3955);
        assert_eq!(baseline.battery.left, Some(100));
        assert_eq!(baseline.battery.right, Some(100));
        assert_eq!(baseline.battery.case, Some(60));
        assert_eq!(
            baseline.firmware_left.map(|version| version.to_string()),
            Some("01.61".to_owned())
        );
        assert_eq!(baseline.sound_mode, Some(SoundMode::NoiseCanceling));
        assert_eq!(baseline.gaming_mode, None);
        assert_eq!(baseline.tws_connected, Some(true));

        let transparency_state = applied(
            wait(
                handle
                    .dispatch(SessionCommand::SetAmbientSoundMode(SoundMode::Transparency))
                    .expect("queue transparency"),
            )
            .await
            .expect("confirm transparency"),
        );
        assert_eq!(transparency_state.sound_mode, Some(SoundMode::Transparency));

        let restored = applied(
            wait(
                handle
                    .dispatch(SessionCommand::SetAmbientSoundMode(
                        SoundMode::NoiseCanceling,
                    ))
                    .expect("queue restore"),
            )
            .await
            .expect("confirm restore"),
        );
        assert_eq!(restored.sound_mode, Some(SoundMode::NoiseCanceling));

        let eq_state = applied(
            wait(
                handle
                    .dispatch(SessionCommand::ApplyQuickPreset(
                        openscl4_session::QuickPresetValues {
                            equalizer: Some(A3955_CURVE),
                            ..openscl4_session::QuickPresetValues::default()
                        },
                    ))
                    .expect("queue the equalizer curve"),
            )
            .await
            .expect("confirm the equalizer curve"),
        );
        assert_eq!(eq_state.equalizer, Some(A3955_CURVE));
        assert_eq!(eq_state.equalizer_left, Some(A3955_CURVE));
        assert_eq!(eq_state.equalizer_right, Some(A3955_CURVE));
        handle.close().await.expect("close virtual link");
    }

    #[tokio::test(start_paused = true)]
    async fn accepts_the_p40i_immersive_experience_from_an_acknowledgement() {
        let initial = fixture_body(A3955_STATE);
        let replay = Replay(VecDeque::from([
            (request(IDENTITY_COMMAND, &[]), None),
            (
                request(STATE_COMMAND, &[]),
                Some(inbound(STATE_COMMAND, &initial)),
            ),
            (
                request(STATE_COMMAND, &[]),
                Some(inbound(STATE_COMMAND, &initial)),
            ),
            (
                request(IMMERSIVE_EXPERIENCE_COMMAND, &[0x02]),
                Some(ack(IMMERSIVE_EXPERIENCE_COMMAND)),
            ),
        ]));
        let handle = SessionRunner::start(replay, target());
        let baseline = ready(&handle).await;

        let outcome = wait(
            handle
                .dispatch(SessionCommand::SetImmersiveExperience(
                    ImmersiveExperience::MovieMode,
                ))
                .expect("queue movie mode"),
        )
        .await
        .expect("accept movie mode");
        let CommandOutcome::Accepted(state) = outcome else {
            panic!("a write-only action is accepted, not read back");
        };
        // The state does not report the experience; acceptance keeps the last
        // confirmed snapshot.
        assert_eq!(state, baseline);
        handle.close().await.expect("close virtual link");
    }

    #[tokio::test(start_paused = true)]
    async fn unacknowledged_immersive_experience_is_unconfirmed() {
        let initial = fixture_body(A3955_STATE);
        let replay = Replay(VecDeque::from([
            (request(IDENTITY_COMMAND, &[]), None),
            (
                request(STATE_COMMAND, &[]),
                Some(inbound(STATE_COMMAND, &initial)),
            ),
            (
                request(STATE_COMMAND, &[]),
                Some(inbound(STATE_COMMAND, &initial)),
            ),
            (request(IMMERSIVE_EXPERIENCE_COMMAND, &[0x02]), None),
        ]));
        let handle = SessionRunner::start(replay, target());
        ready(&handle).await;

        let result = wait(
            handle
                .dispatch(SessionCommand::SetImmersiveExperience(
                    ImmersiveExperience::MovieMode,
                ))
                .expect("queue movie mode"),
        )
        .await;
        assert!(
            matches!(result, Err(CommandError::Unconfirmed(_))),
            "{result:?}"
        );
        handle.close().await.expect("close virtual link");
    }

    /// A virtual P40i whose first `12 81` acknowledgement arrives after the
    /// confirmation deadline while recording every outbound frame.
    struct LateFirstImmersiveAck {
        frames: Arc<Mutex<Vec<Vec<u8>>>>,
        delay_first_ack: Arc<AtomicBool>,
    }

    impl LateFirstImmersiveAck {
        fn new() -> Self {
            Self {
                frames: Arc::new(Mutex::new(Vec::new())),
                delay_first_ack: Arc::new(AtomicBool::new(true)),
            }
        }
    }

    #[async_trait]
    impl TransportProvider for LateFirstImmersiveAck {
        async fn connect(
            &self,
            target: &ConnectTarget,
        ) -> Result<Box<dyn TransportLink>, TransportError> {
            let inner = VirtualA3955.connect(target).await?;
            Ok(Box::new(LateAckLink {
                inner,
                frames: Arc::clone(&self.frames),
                delay_first_ack: Arc::clone(&self.delay_first_ack),
            }))
        }
    }

    struct LateAckLink {
        inner: Box<dyn TransportLink>,
        frames: Arc<Mutex<Vec<Vec<u8>>>>,
        delay_first_ack: Arc<AtomicBool>,
    }

    impl TransportLink for LateAckLink {
        fn split(self: Box<Self>) -> (Box<dyn LinkTx>, Box<dyn LinkRx>) {
            let (tx, rx) = self.inner.split();
            (
                Box::new(LateAckTx {
                    inner: tx,
                    frames: self.frames,
                }),
                Box::new(LateAckRx {
                    inner: rx,
                    delay_first_ack: self.delay_first_ack,
                }),
            )
        }
    }

    struct LateAckTx {
        inner: Box<dyn LinkTx>,
        frames: Arc<Mutex<Vec<Vec<u8>>>>,
    }

    #[async_trait]
    impl LinkTx for LateAckTx {
        async fn send(&mut self, data: Bytes) -> Result<(), TransportError> {
            self.frames
                .lock()
                .expect("the frame recorder is never poisoned")
                .push(data.to_vec());
            self.inner.send(data).await
        }

        async fn close(&mut self) {
            self.inner.close().await;
        }
    }

    struct LateAckRx {
        inner: Box<dyn LinkRx>,
        delay_first_ack: Arc<AtomicBool>,
    }

    #[async_trait]
    impl LinkRx for LateAckRx {
        async fn recv(&mut self) -> Result<Bytes, TransportError> {
            let data = self.inner.recv().await?;
            if data.get(5..7) == Some(IMMERSIVE_EXPERIENCE_COMMAND.as_slice())
                && self.delay_first_ack.swap(false, Ordering::SeqCst)
            {
                // The device's acknowledgement arrives 500 ms after the
                // session's 1500 ms confirmation deadline.
                tokio::time::sleep(Duration::from_millis(2000)).await;
            }
            Ok(data)
        }
    }

    #[tokio::test(start_paused = true)]
    async fn a_late_p40i_ack_is_ignored_and_the_next_queued_action_is_accepted_once() {
        let provider = LateFirstImmersiveAck::new();
        let frames = Arc::clone(&provider.frames);
        let handle = SessionRunner::start(provider, target());
        let baseline = ready(&handle).await;

        let first = handle
            .dispatch(SessionCommand::SetImmersiveExperience(
                ImmersiveExperience::MovieMode,
            ))
            .expect("queue movie mode");
        let second = handle
            .dispatch(SessionCommand::SetImmersiveExperience(
                ImmersiveExperience::GamingMode,
            ))
            .expect("queue gaming mode behind the pending action");

        let first_result = wait(first).await;
        assert!(
            matches!(first_result, Err(CommandError::Unconfirmed(_))),
            "the first action's ACK misses the deadline: {first_result:?}"
        );
        let second_result = wait(second).await;
        assert!(
            matches!(second_result, Ok(CommandOutcome::Accepted(state)) if state == baseline),
            "the queued explicit action is accepted only by its own ACK: {second_result:?}"
        );

        // The late ACK of the first action has arrived by now; it must not be
        // replayed as a confirmation, trigger an automatic retry, or change
        // the confirmed unknown state.
        let recorded = frames
            .lock()
            .expect("the frame recorder is never poisoned")
            .iter()
            .filter(|frame| frame.get(5..7) == Some(IMMERSIVE_EXPERIENCE_COMMAND.as_slice()))
            .map(|frame| frame[9..frame.len() - 1].to_vec())
            .collect::<Vec<_>>();
        assert_eq!(recorded, vec![vec![0x02], vec![0x01]]);
        let view = handle.confirmed_view().await.expect("confirmed view");
        let ConnectionState::Ready(state) = view.connection else {
            panic!("the link stays usable after a late ACK");
        };
        assert_eq!(state, baseline, "the actual immersive mode remains unknown");
        handle.close().await.expect("close virtual link");
    }

    #[tokio::test(start_paused = true)]
    async fn repeating_a_p40i_immersive_action_is_another_acknowledged_action() {
        let handle = SessionRunner::start(VirtualA3955, target());
        let baseline = ready(&handle).await;
        for _ in 0..2 {
            let result = wait(
                handle
                    .dispatch(SessionCommand::SetImmersiveExperience(
                        ImmersiveExperience::MovieMode,
                    ))
                    .expect("queue movie mode"),
            )
            .await;
            assert!(
                matches!(result, Ok(CommandOutcome::Accepted(state)) if state == baseline),
                "a repeated explicit action is acknowledged again, never treated as AlreadyInState from a cached value: {result:?}"
            );
        }
        handle.close().await.expect("close virtual link");
    }

    #[tokio::test(start_paused = true)]
    async fn p40i_equalizer_write_is_rejected_while_earbuds_are_disconnected() {
        let mut disconnected = fixture_body(A3955_STATE);
        // The measured TWS status is the second state byte.
        disconnected[1] = 0;
        let replay = Replay(VecDeque::from([
            (request(IDENTITY_COMMAND, &[]), None),
            (
                request(STATE_COMMAND, &[]),
                Some(inbound(STATE_COMMAND, &disconnected)),
            ),
        ]));
        let handle = SessionRunner::start(replay, target());
        let baseline = ready(&handle).await;
        assert_eq!(baseline.tws_connected, Some(false));
        assert!(!baseline.equalizer_write_available());

        assert_eq!(
            handle.set_eq_live(A3955_CURVE),
            Err(DispatchError::EqualizerUnavailable)
        );
        assert_eq!(
            handle
                .dispatch(SessionCommand::ApplyQuickPreset(
                    openscl4_session::QuickPresetValues {
                        equalizer: Some(A3955_CURVE),
                        ..openscl4_session::QuickPresetValues::default()
                    },
                ))
                .err(),
            Some(DispatchError::EqualizerUnavailable)
        );
        handle.close().await.expect("close virtual link");
    }

    /// Regression: like the Liberty read-back above, a P40i reply that updates
    /// only the first channel leaves the second channel of the stereo write
    /// unconfirmed.
    #[tokio::test(start_paused = true)]
    async fn a_p40i_equalizer_read_back_of_one_channel_is_not_applied() {
        let initial = fixture_body(A3955_STATE);
        let first_channel_only = with_p40i_first_channel(&initial, A3955_EQ_WRITE);
        let mut exchanges = VecDeque::from([
            (request(IDENTITY_COMMAND, &[]), None),
            (
                request(STATE_COMMAND, &[]),
                Some(inbound(STATE_COMMAND, &initial)),
            ),
            // The fresh state the write is resolved against.
            (
                request(STATE_COMMAND, &[]),
                Some(inbound(STATE_COMMAND, &initial)),
            ),
            (
                request(EQUALIZER_COMMAND, A3955_EQ_WRITE),
                Some(ack(EQUALIZER_COMMAND)),
            ),
        ]);
        for _ in 0..15 {
            exchanges.push_back((
                request(STATE_COMMAND, &[]),
                Some(inbound(STATE_COMMAND, &first_channel_only)),
            ));
        }
        let handle = SessionRunner::start(Replay(exchanges), target());
        ready(&handle).await;

        let result = wait(
            handle
                .dispatch(SessionCommand::ApplyQuickPreset(
                    openscl4_session::QuickPresetValues {
                        equalizer: Some(A3955_CURVE),
                        ..openscl4_session::QuickPresetValues::default()
                    },
                ))
                .expect("queue the equalizer curve"),
        )
        .await;
        let Err(CommandError::PresetMismatch {
            field:
                PresetFieldMismatch::Equalizer { .. } | PresetFieldMismatch::StereoEqualizer { .. },
            ..
        }) = result
        else {
            panic!("a one-channel read-back must not confirm the stereo write: {result:?}");
        };
        handle.close().await.expect("close virtual link");
    }

    /// The TWS gate is checked again on the fresh state before the write frame:
    /// the state accepted the command while both earbuds were connected, and the
    /// earbuds disconnected before the write was encoded.
    #[tokio::test(start_paused = true)]
    async fn a_liberty_equalizer_write_is_rejected_when_tws_disconnects_before_the_frame() {
        let initial = fixture_body(A3947_STATE);
        let disconnected = with_byte(&initial, 1, 0);
        // The replay holds no equalizer frame: a rejected write must not transmit.
        let replay = Replay(VecDeque::from([
            (request(IDENTITY_COMMAND, &[]), None),
            (
                request(STATE_COMMAND, &[]),
                Some(inbound(STATE_COMMAND, &initial)),
            ),
            // The fresh state the write is resolved against reports one earbud.
            (
                request(STATE_COMMAND, &[]),
                Some(inbound(STATE_COMMAND, &disconnected)),
            ),
        ]));
        let handle = SessionRunner::start(replay, target());
        ready(&handle).await;

        let result = wait(
            handle
                .dispatch(SessionCommand::ApplyQuickPreset(
                    openscl4_session::QuickPresetValues {
                        equalizer: Some(A3947_CURVE),
                        ..openscl4_session::QuickPresetValues::default()
                    },
                ))
                .expect("queue the equalizer curve"),
        )
        .await;
        assert_eq!(
            result,
            Err(CommandError::Model(ModelError::EqualizerUnavailable))
        );
        handle.close().await.expect("close virtual link");
    }

    /// §7: an unrecognized TWS status byte is unknown, not a confirmed
    /// disconnected link, and it still does not admit the equalizer write.
    #[tokio::test(start_paused = true)]
    async fn an_unrecognized_tws_status_is_not_a_confirmed_disconnected_link() {
        let initial = fixture_body(A3947_STATE);
        let unknown = with_byte(&initial, 1, 0x02);
        let replay = Replay(VecDeque::from([
            (request(IDENTITY_COMMAND, &[]), None),
            (
                request(STATE_COMMAND, &[]),
                Some(inbound(STATE_COMMAND, &unknown)),
            ),
        ]));
        let handle = SessionRunner::start(replay, target());
        let baseline = ready(&handle).await;
        assert_eq!(baseline.tws_connected, None);
        assert!(!baseline.equalizer_write_available());
        assert_eq!(
            handle.set_eq_live(A3947_CURVE),
            Err(DispatchError::EqualizerUnavailable)
        );
        assert_eq!(
            handle
                .dispatch(SessionCommand::ApplyQuickPreset(
                    openscl4_session::QuickPresetValues {
                        equalizer: Some(A3947_CURVE),
                        ..openscl4_session::QuickPresetValues::default()
                    },
                ))
                .err(),
            Some(DispatchError::EqualizerUnavailable)
        );
        handle.close().await.expect("close virtual link");
    }

    /// §7: an unrecognized gaming-mode byte is unknown, not a confirmed `false`,
    /// and the write is refused before its frame.
    #[tokio::test(start_paused = true)]
    async fn an_unrecognized_gaming_flag_is_not_confirmed_off() {
        let initial = fixture_body(A3947_STATE);
        let unknown = with_byte(&initial, A3947_GAMING_MODE, 0x02);
        // The fresh state read is the only request after the queued command.
        let replay = Replay(VecDeque::from([
            (request(IDENTITY_COMMAND, &[]), None),
            (
                request(STATE_COMMAND, &[]),
                Some(inbound(STATE_COMMAND, &unknown)),
            ),
            (
                request(STATE_COMMAND, &[]),
                Some(inbound(STATE_COMMAND, &unknown)),
            ),
        ]));
        let handle = SessionRunner::start(replay, target());
        let baseline = ready(&handle).await;
        assert_eq!(baseline.gaming_mode, None);

        let result = wait(
            handle
                .dispatch(SessionCommand::SetGamingMode(true))
                .expect("queue the gaming mode"),
        )
        .await;
        assert_eq!(
            result,
            Err(CommandError::Model(ModelError::InvalidGamingModeWrite))
        );
        handle.close().await.expect("close virtual link");
    }

    /// The allowed TWS scenario: both earbuds connected, the live curve is
    /// written and confirmed by a fresh state on both channels.
    #[tokio::test(start_paused = true)]
    async fn a_connected_liberty_state_admits_a_live_equalizer_write() {
        let initial = fixture_body(A3947_STATE);
        let custom = with_equalizer(&initial, A3947_EQ_WRITE, 37..39, 39..59);
        let replay = Replay(VecDeque::from([
            (request(IDENTITY_COMMAND, &[]), None),
            (
                request(STATE_COMMAND, &[]),
                Some(inbound(STATE_COMMAND, &initial)),
            ),
            // The fresh state the write is resolved against.
            (
                request(STATE_COMMAND, &[]),
                Some(inbound(STATE_COMMAND, &initial)),
            ),
            (
                request(EQUALIZER_COMMAND, A3947_EQ_WRITE),
                Some(ack(EQUALIZER_COMMAND)),
            ),
            (
                request(STATE_COMMAND, &[]),
                Some(inbound(STATE_COMMAND, &custom)),
            ),
        ]));
        let handle = SessionRunner::start(replay, target());
        let baseline = ready(&handle).await;
        assert!(baseline.equalizer_write_available());
        handle
            .set_eq_live(A3947_CURVE)
            .expect("queue the live curve");

        let mut view = handle.subscribe();
        let confirmed = tokio::time::timeout(
            std::time::Duration::from_secs(3),
            view.wait_for(|view| {
                matches!(
                    view.connection,
                    ConnectionState::Ready(state) if state.equalizer == Some(A3947_CURVE)
                )
            }),
        )
        .await
        .expect("read-back deadline")
        .expect("confirmed curve");
        let ConnectionState::Ready(state) = confirmed.connection else {
            panic!("expected a confirmed state");
        };
        // The snapshot guard holds the watch read lock; drop it before the
        // session publishes the closed view.
        drop(confirmed);
        assert_eq!(state.equalizer_left, Some(A3947_CURVE));
        assert_eq!(state.equalizer_right, Some(A3947_CURVE));
        handle.close().await.expect("close virtual link");
    }

    /// The same TWS re-check applies to a coalesced live curve: the value was
    /// accepted while both earbuds were connected, and the fresh state before
    /// the write drops it without transmitting the frame.
    #[tokio::test(start_paused = true)]
    async fn a_live_equalizer_write_is_dropped_when_tws_disconnects_before_the_frame() {
        let initial = fixture_body(A3947_STATE);
        let disconnected = with_byte(&initial, 1, 0);
        // No equalizer frame is queued: the rejected write must not transmit.
        let replay = Replay(VecDeque::from([
            (request(IDENTITY_COMMAND, &[]), None),
            (
                request(STATE_COMMAND, &[]),
                Some(inbound(STATE_COMMAND, &initial)),
            ),
            (
                request(STATE_COMMAND, &[]),
                Some(inbound(STATE_COMMAND, &disconnected)),
            ),
        ]));
        let handle = SessionRunner::start(replay, target());
        ready(&handle).await;
        handle
            .set_eq_live(A3947_CURVE)
            .expect("queue the live curve");

        // Let the deferred write run, read the fresh state, and reject it.
        tokio::time::sleep(std::time::Duration::from_millis(300)).await;
        let view = handle.subscribe();
        let view = view.borrow();
        assert!(
            matches!(
                view.connection,
                ConnectionState::Ready(state)
                    if state.tws_connected == Some(false)
                        && state.equalizer != Some(A3947_CURVE)
            ),
            "the fresh disconnected state is published without the live curve"
        );
        drop(view);
        handle.close().await.expect("close virtual link");
    }

    #[tokio::test(start_paused = true)]
    async fn confirms_a_liberty_noise_canceling_submode_write_from_a_fresh_state() {
        let initial = fixture_body(A3947_STATE);
        // The legacy migration step for a requirement that is already met is a
        // single 06 81 write carrying the whole re-encoded block.
        let adaptive = with_byte(&initial, 129, 0x01);
        let replay = Replay(VecDeque::from([
            (request(IDENTITY_COMMAND, &[]), None),
            (
                request(STATE_COMMAND, &[]),
                Some(inbound(STATE_COMMAND, &initial)),
            ),
            (
                request(STATE_COMMAND, &[]),
                Some(inbound(STATE_COMMAND, &initial)),
            ),
            (
                request(
                    SOUND_MODE_COMMAND,
                    &[0x00, 0x50, 0x01, 0x01, 0x01, 0x01, 0x03],
                ),
                Some(ack(SOUND_MODE_COMMAND)),
            ),
            (
                request(STATE_COMMAND, &[]),
                Some(inbound(STATE_COMMAND, &adaptive)),
            ),
        ]));
        let handle = SessionRunner::start(replay, target());
        ready(&handle).await;

        let state = applied(
            wait(
                handle
                    .dispatch(SessionCommand::SetExtendedNoiseCancelingMode(
                        NoiseCancelingMode::Adaptive,
                    ))
                    .expect("queue the sub-mode"),
            )
            .await
            .expect("confirm the sub-mode"),
        );
        assert_eq!(
            state
                .extended_sound_modes
                .expect("extended fields")
                .noise_canceling_mode,
            Some(NoiseCancelingMode::Adaptive)
        );
        // The fields the write does not change keep the measured values.
        let modes = state.extended_sound_modes.expect("extended fields");
        assert_eq!(modes.transportation_mode, Some(TransportationMode::Car));
        assert_eq!(modes.manual_noise_canceling, Some(5));
        handle.close().await.expect("close virtual link");
    }

    #[tokio::test(start_paused = true)]
    async fn confirms_the_p40i_transparency_write_from_a_fresh_state() {
        // The measured state is in noise canceling; the transparency sub-mode is
        // a single migration step only while the ambient mode is transparency.
        let initial = with_byte(&fixture_body(A3955_STATE), 119, 0x01);
        let changed = with_byte(&initial, 121, 0x00);
        let replay = Replay(VecDeque::from([
            (request(IDENTITY_COMMAND, &[]), None),
            (
                request(STATE_COMMAND, &[]),
                Some(inbound(STATE_COMMAND, &initial)),
            ),
            (
                request(STATE_COMMAND, &[]),
                Some(inbound(STATE_COMMAND, &initial)),
            ),
            (
                request(
                    SOUND_MODE_COMMAND,
                    &[0x01, 0x51, 0x00, 0x02, 0x01, 0xff, 0x01],
                ),
                Some(ack(SOUND_MODE_COMMAND)),
            ),
            (
                request(STATE_COMMAND, &[]),
                Some(inbound(STATE_COMMAND, &changed)),
            ),
        ]));
        let handle = SessionRunner::start(replay, target());
        ready(&handle).await;

        let state = applied(
            wait(
                handle
                    .dispatch(SessionCommand::SetTransparencyMode(
                        TransparencyMode::FullyTransparent,
                    ))
                    .expect("queue the transparency write"),
            )
            .await
            .expect("confirm the transparency write"),
        );
        assert_eq!(state.sound_mode, Some(SoundMode::Transparency));
        assert_eq!(
            state
                .extended_sound_modes
                .expect("extended fields")
                .transparency_mode,
            Some(TransparencyMode::FullyTransparent)
        );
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
    async fn confirms_the_p40i_ambient_sound_mode_cycle_from_a_fresh_state() {
        let initial = fixture_body(A3955_STATE);
        assert_eq!(
            initial[A3955_AMBIENT_SOUND_MODE_CYCLE],
            A3955_MEASURED_CYCLE
        );
        // The fixed frame carries the legacy `06 82` command and the one-byte
        // cycle body; nothing else is transmitted.
        assert_eq!(&A3955_CYCLE_FRAME[5..7], &SOUND_MODE_CYCLE_COMMAND);
        assert_eq!(&A3955_CYCLE_FRAME[9..10], &A3955_CYCLE_WRITE);
        // The confirming reply is the measured body with only the documented
        // low cycle bits patched: every neighbouring field stays as captured.
        let applied_body = with_cycle(
            &initial,
            A3955_AMBIENT_SOUND_MODE_CYCLE,
            A3955_CYCLE_WRITE[0],
        );
        assert_eq!(
            applied_body[..A3955_AMBIENT_SOUND_MODE_CYCLE],
            initial[..A3955_AMBIENT_SOUND_MODE_CYCLE]
        );
        assert_eq!(
            applied_body[A3955_AMBIENT_SOUND_MODE_CYCLE + 1..],
            initial[A3955_AMBIENT_SOUND_MODE_CYCLE + 1..]
        );
        let replay = Replay(VecDeque::from([
            (request(IDENTITY_COMMAND, &[]), None),
            (
                request(STATE_COMMAND, &[]),
                Some(inbound(STATE_COMMAND, &initial)),
            ),
            (
                request(STATE_COMMAND, &[]),
                Some(inbound(STATE_COMMAND, &initial)),
            ),
            // The outbound frame is the fixed legacy-derived constant, not a
            // frame produced by the codec under test.
            (Bytes::from_static(A3955_CYCLE_FRAME), None),
            (
                request(STATE_COMMAND, &[]),
                Some(inbound(STATE_COMMAND, &applied_body)),
            ),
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
        assert_eq!(state.battery.left, Some(100));
        assert_eq!(state.battery.right, Some(100));
        assert_eq!(state.battery.case, Some(60));
        assert_eq!(
            state.firmware_left.map(|version| version.to_string()),
            Some("01.61".to_owned())
        );
        assert_eq!(state.sound_mode, Some(SoundMode::NoiseCanceling));
        assert_eq!(state.touch_tone, Some(false));
        assert_eq!(state.dual_connections, Some(true));
        handle.close().await.expect("close virtual link");
    }

    #[tokio::test(start_paused = true)]
    async fn a_p40i_cycle_reply_that_keeps_the_old_cycle_is_a_typed_mismatch() {
        let initial = fixture_body(A3955_STATE);
        let mut exchanges = VecDeque::from([
            (request(IDENTITY_COMMAND, &[]), None),
            (
                request(STATE_COMMAND, &[]),
                Some(inbound(STATE_COMMAND, &initial)),
            ),
            (
                request(STATE_COMMAND, &[]),
                Some(inbound(STATE_COMMAND, &initial)),
            ),
            (Bytes::from_static(A3955_CYCLE_FRAME), None),
        ]);
        // Every read-back up to the deadline still reports the old cycle byte.
        for _ in 0..15 {
            exchanges.push_back((
                request(STATE_COMMAND, &[]),
                Some(inbound(STATE_COMMAND, &initial)),
            ));
        }
        let handle = SessionRunner::start(Replay(exchanges), target());
        ready(&handle).await;

        let cycle = AmbientSoundModeCycle {
            noise_canceling: false,
            transparency: true,
            normal: true,
        };
        let result = wait(
            handle
                .dispatch(SessionCommand::SetAmbientSoundModeCycle(cycle))
                .expect("queue the ambient cycle"),
        )
        .await;
        assert_eq!(
            result,
            Err(CommandError::AmbientSoundModeCycleMismatch {
                requested: cycle,
                observed: Some(AmbientSoundModeCycleState::Shared(AmbientSoundModeCycle {
                    noise_canceling: true,
                    transparency: false,
                    normal: true,
                },)),
            }),
            "a reply that keeps the old cycle must not confirm the write"
        );
        handle.close().await.expect("close virtual link");
    }

    #[tokio::test(start_paused = true)]
    async fn a_driver_without_the_cycle_registration_refuses_it_before_any_frame() {
        // The A3947 driver registers no ambient sound mode cycle, so the
        // session refuses the command before any `06 82` frame; the replay
        // would fail on an unexpected request and its `close` asserts that
        // every scripted exchange ran.
        let initial = fixture_body(A3947_STATE);
        let replay = Replay(VecDeque::from([
            (request(IDENTITY_COMMAND, &[]), None),
            (
                request(STATE_COMMAND, &[]),
                Some(inbound(STATE_COMMAND, &initial)),
            ),
        ]));
        let handle = SessionRunner::start(replay, target());
        ready(&handle).await;

        assert_eq!(
            handle
                .dispatch(SessionCommand::SetAmbientSoundModeCycle(
                    AmbientSoundModeCycle {
                        noise_canceling: false,
                        transparency: true,
                        normal: true,
                    },
                ))
                .err(),
            Some(DispatchError::AmbientSoundModeCycleUnavailable)
        );
        handle.close().await.expect("close virtual link");
    }

    #[tokio::test(start_paused = true)]
    async fn confirms_a_liberty_manual_level_write_from_a_fresh_state() {
        let initial = fixture_body(A3947_STATE);
        // The measured state is in Manual noise canceling; the level is the high
        // nibble and the read-only adaptive level keeps the low nibble.
        let changed = with_byte(&initial, 127, 0x30);
        let replay = Replay(VecDeque::from([
            (request(IDENTITY_COMMAND, &[]), None),
            (
                request(STATE_COMMAND, &[]),
                Some(inbound(STATE_COMMAND, &initial)),
            ),
            (
                request(STATE_COMMAND, &[]),
                Some(inbound(STATE_COMMAND, &initial)),
            ),
            (
                request(
                    SOUND_MODE_COMMAND,
                    &[0x00, 0x30, 0x01, 0x00, 0x01, 0x01, 0x03],
                ),
                Some(ack(SOUND_MODE_COMMAND)),
            ),
            (
                request(STATE_COMMAND, &[]),
                Some(inbound(STATE_COMMAND, &changed)),
            ),
        ]));
        let handle = SessionRunner::start(replay, target());
        ready(&handle).await;

        let state = applied(
            wait(
                handle
                    .dispatch(SessionCommand::SetExtendedManualNoiseCanceling(3))
                    .expect("queue the manual level"),
            )
            .await
            .expect("confirm the manual level"),
        );
        assert_eq!(
            state
                .extended_sound_modes
                .expect("extended fields")
                .manual_noise_canceling,
            Some(3)
        );
        handle.close().await.expect("close virtual link");
    }

    #[tokio::test(start_paused = true)]
    async fn confirms_the_p40i_multi_scene_write_from_a_fresh_state() {
        let initial = fixture_body(A3955_STATE);
        let changed = with_byte(&initial, 125, 0x02);
        let replay = Replay(VecDeque::from([
            (request(IDENTITY_COMMAND, &[]), None),
            (
                request(STATE_COMMAND, &[]),
                Some(inbound(STATE_COMMAND, &initial)),
            ),
            (
                request(STATE_COMMAND, &[]),
                Some(inbound(STATE_COMMAND, &initial)),
            ),
            (
                request(
                    SOUND_MODE_COMMAND,
                    &[0x00, 0x51, 0x01, 0x02, 0x01, 0xff, 0x02],
                ),
                Some(ack(SOUND_MODE_COMMAND)),
            ),
            (
                request(STATE_COMMAND, &[]),
                Some(inbound(STATE_COMMAND, &changed)),
            ),
        ]));
        let handle = SessionRunner::start(replay, target());
        ready(&handle).await;

        let state = applied(
            wait(
                handle
                    .dispatch(SessionCommand::SetExtendedMultiSceneNoiseCanceling(
                        MultiSceneNoiseCanceling::Indoor,
                    ))
                    .expect("queue the multi-scene mode"),
            )
            .await
            .expect("confirm the multi-scene mode"),
        );
        assert_eq!(
            state
                .extended_sound_modes
                .expect("extended fields")
                .multi_scene_noise_canceling,
            Some(MultiSceneNoiseCanceling::Indoor)
        );
        handle.close().await.expect("close virtual link");
    }

    #[tokio::test(start_paused = true)]
    async fn confirms_the_p40i_ear_canal_anc_write_from_the_state() {
        let initial = fixture_body(A3955_STATE);
        let disabled = with_byte(&initial, 132, 0x00);
        let replay = Replay(VecDeque::from([
            (request(IDENTITY_COMMAND, &[]), None),
            (
                request(STATE_COMMAND, &[]),
                Some(inbound(STATE_COMMAND, &initial)),
            ),
            (
                request(STATE_COMMAND, &[]),
                Some(inbound(STATE_COMMAND, &initial)),
            ),
            (
                request(ANC_PERSONALIZED_COMMAND, &[0x00]),
                Some(ack(ANC_PERSONALIZED_COMMAND)),
            ),
            (
                request(STATE_COMMAND, &[]),
                Some(inbound(STATE_COMMAND, &disabled)),
            ),
        ]));
        let handle = SessionRunner::start(replay, target());
        ready(&handle).await;

        let state = applied(
            wait(
                handle
                    .dispatch(SessionCommand::SetAncPersonalizedToEarCanal(false))
                    .expect("queue the ear-canal flag"),
            )
            .await
            .expect("confirm the ear-canal flag"),
        );
        assert_eq!(state.anc_personalized_to_ear_canal, Some(false));
        handle.close().await.expect("close virtual link");
    }

    #[tokio::test(start_paused = true)]
    async fn confirms_a_liberty_button_action_from_the_button_block() {
        let initial = fixture_body(A3947_STATE);
        // The connected half of the Left single press action byte changes from
        // PlayPause (6) to VolumeDown (1); the disconnected half keeps 6.
        let changed = with_byte(&initial, 110, 0x61);
        let replay = Replay(VecDeque::from([
            (request(IDENTITY_COMMAND, &[]), None),
            (
                request(STATE_COMMAND, &[]),
                Some(inbound(STATE_COMMAND, &initial)),
            ),
            (
                request(STATE_COMMAND, &[]),
                Some(inbound(STATE_COMMAND, &initial)),
            ),
            (
                request(BUTTON_COMMAND, &[0x00, 0x02, 0x61]),
                Some(ack(BUTTON_COMMAND)),
            ),
            (
                request(STATE_COMMAND, &[]),
                Some(inbound(STATE_COMMAND, &changed)),
            ),
        ]));
        let handle = SessionRunner::start(replay, target());
        ready(&handle).await;

        let state = applied(
            wait(
                handle
                    .dispatch(SessionCommand::SetFamilyButtonAction {
                        button: FamilyButton::LeftSinglePress,
                        action: Some(1),
                    })
                    .expect("queue the button action"),
            )
            .await
            .expect("confirm the button action"),
        );
        assert_eq!(state.button_action(FamilyButton::LeftSinglePress), Some(1));
        handle.close().await.expect("close virtual link");
    }

    #[tokio::test(start_paused = true)]
    async fn liberty_button_enable_sends_the_enabled_frame_as_one_operation() {
        let initial = fixture_body(A3947_STATE);
        // The measured triple-press buttons report enabled=false; enabling one
        // needs the 04 83 frame after the 04 81 action frame, in legacy order.
        let changed = with_byte(&with_byte(&initial, 121, 0x01), 122, 0x20);
        let replay = Replay(VecDeque::from([
            (request(IDENTITY_COMMAND, &[]), None),
            (
                request(STATE_COMMAND, &[]),
                Some(inbound(STATE_COMMAND, &initial)),
            ),
            (
                request(STATE_COMMAND, &[]),
                Some(inbound(STATE_COMMAND, &initial)),
            ),
            (
                request(BUTTON_COMMAND, &[0x00, 0x05, 0x20]),
                Some(ack(BUTTON_COMMAND)),
            ),
            (
                request(BUTTON_ENABLED_COMMAND, &[0x00, 0x05, 0x01]),
                Some(ack(BUTTON_ENABLED_COMMAND)),
            ),
            (
                request(STATE_COMMAND, &[]),
                Some(inbound(STATE_COMMAND, &changed)),
            ),
        ]));
        let handle = SessionRunner::start(replay, target());
        ready(&handle).await;

        let state = applied(
            wait(
                handle
                    .dispatch(SessionCommand::SetFamilyButtonAction {
                        button: FamilyButton::LeftTriplePress,
                        action: Some(0),
                    })
                    .expect("queue the button action"),
            )
            .await
            .expect("confirm the button action"),
        );
        assert_eq!(state.button_action(FamilyButton::LeftTriplePress), Some(0));
        assert_eq!(
            state.button_enabled(FamilyButton::LeftTriplePress),
            Some(true)
        );
        handle.close().await.expect("close virtual link");
    }

    #[tokio::test(start_paused = true)]
    async fn p40i_button_disable_writes_the_disabled_action_half() {
        let initial = fixture_body(A3955_STATE);
        let disabled = with_byte(&initial, 112, 0x6f);
        let replay = Replay(VecDeque::from([
            (request(IDENTITY_COMMAND, &[]), None),
            (
                request(STATE_COMMAND, &[]),
                Some(inbound(STATE_COMMAND, &initial)),
            ),
            (
                request(STATE_COMMAND, &[]),
                Some(inbound(STATE_COMMAND, &initial)),
            ),
            (
                request(BUTTON_COMMAND, &[0x00, 0x00, 0x6f]),
                Some(ack(BUTTON_COMMAND)),
            ),
            (
                request(STATE_COMMAND, &[]),
                Some(inbound(STATE_COMMAND, &disabled)),
            ),
        ]));
        let handle = SessionRunner::start(replay, target());
        ready(&handle).await;

        let state = applied(
            wait(
                handle
                    .dispatch(SessionCommand::SetFamilyButtonAction {
                        button: FamilyButton::LeftDoublePress,
                        action: None,
                    })
                    .expect("queue the button disable"),
            )
            .await
            .expect("confirm the button disable"),
        );
        assert_eq!(state.button_action(FamilyButton::LeftDoublePress), None);
        handle.close().await.expect("close virtual link");
    }

    #[tokio::test(start_paused = true)]
    async fn reset_buttons_is_accepted_only_after_the_device_acknowledgement() {
        let initial = fixture_body(A3947_STATE);
        let replay = Replay(VecDeque::from([
            (request(IDENTITY_COMMAND, &[]), None),
            (
                request(STATE_COMMAND, &[]),
                Some(inbound(STATE_COMMAND, &initial)),
            ),
            (
                request(STATE_COMMAND, &[]),
                Some(inbound(STATE_COMMAND, &initial)),
            ),
            (
                request(RESET_BUTTONS_COMMAND, &[]),
                Some(ack(RESET_BUTTONS_COMMAND)),
            ),
            (
                request(STATE_COMMAND, &[]),
                Some(inbound(STATE_COMMAND, &initial)),
            ),
        ]));
        let handle = SessionRunner::start(replay, target());
        ready(&handle).await;

        let outcome = wait(
            handle
                .dispatch(SessionCommand::ResetButtons)
                .expect("queue reset"),
        )
        .await
        .expect("acknowledged reset");
        let CommandOutcome::Accepted(state) = outcome else {
            panic!(
                "reset has no measured post-reset state; the acknowledgement is the confirmation"
            );
        };
        assert_eq!(state.model, openscl4_session::ModelDriver::A3947);
        handle.close().await.expect("close virtual link");
    }

    #[tokio::test(start_paused = true)]
    async fn reset_buttons_without_an_acknowledgement_is_unconfirmed() {
        let initial = fixture_body(A3947_STATE);
        let replay = Replay(VecDeque::from([
            (request(IDENTITY_COMMAND, &[]), None),
            (
                request(STATE_COMMAND, &[]),
                Some(inbound(STATE_COMMAND, &initial)),
            ),
            (
                request(STATE_COMMAND, &[]),
                Some(inbound(STATE_COMMAND, &initial)),
            ),
            (request(RESET_BUTTONS_COMMAND, &[]), None),
        ]));
        let handle = SessionRunner::start(replay, target());
        ready(&handle).await;

        let result = wait(
            handle
                .dispatch(SessionCommand::ResetButtons)
                .expect("queue reset"),
        )
        .await;
        assert!(
            matches!(result, Err(CommandError::Unconfirmed(_))),
            "a state read must not confirm the reset: {result:?}"
        );
        handle.close().await.expect("close virtual link");
    }

    /// The A3947 duration table covers 10/20/30/60 minutes, so index 3 is the
    /// sixty-minute entry; the legacy writer sends `[enabled, index]` on `01 86`
    /// and a fresh `01 01` reply at 154..156 confirms it.
    #[tokio::test(start_paused = true)]
    async fn a3947_auto_power_off_sixty_minutes_is_confirmed_from_a_fresh_state() {
        let initial = fixture_body(A3947_STATE);
        let expected = with_auto_power_off(&initial, 154, 1, 3);
        let replay = Replay(VecDeque::from([
            (request(IDENTITY_COMMAND, &[]), None),
            (
                request(STATE_COMMAND, &[]),
                Some(inbound(STATE_COMMAND, &initial)),
            ),
            (
                request(STATE_COMMAND, &[]),
                Some(inbound(STATE_COMMAND, &initial)),
            ),
            (
                request(AUTO_POWER_OFF_COMMAND, &[0x01, 0x03]),
                Some(ack(AUTO_POWER_OFF_COMMAND)),
            ),
            (
                request(STATE_COMMAND, &[]),
                Some(inbound(STATE_COMMAND, &expected)),
            ),
        ]));
        let handle = SessionRunner::start(replay, target());
        ready(&handle).await;

        let state = applied(
            wait(
                handle
                    .dispatch(SessionCommand::SetAutoPowerOff(
                        AutoPowerOffSetting::Enabled(3),
                    ))
                    .expect("queue auto power off"),
            )
            .await
            .expect("acknowledged auto power off"),
        );
        assert_eq!(
            state.auto_power_off,
            Some(AutoPowerOff {
                enabled: true,
                duration: 3,
            })
        );
        handle.close().await.expect("close virtual link");
    }

    /// The P40i duration table also ends with the sixty-minute entry at index 3;
    /// its confirmed state carries the pair at 139..141.
    #[tokio::test(start_paused = true)]
    async fn a3955_auto_power_off_sixty_minutes_is_confirmed_from_a_fresh_state() {
        let initial = fixture_body(A3955_STATE);
        let expected = with_auto_power_off(&initial, 139, 1, 3);
        let replay = Replay(VecDeque::from([
            (request(IDENTITY_COMMAND, &[]), None),
            (
                request(STATE_COMMAND, &[]),
                Some(inbound(STATE_COMMAND, &initial)),
            ),
            (
                request(STATE_COMMAND, &[]),
                Some(inbound(STATE_COMMAND, &initial)),
            ),
            (
                request(AUTO_POWER_OFF_COMMAND, &[0x01, 0x03]),
                Some(ack(AUTO_POWER_OFF_COMMAND)),
            ),
            (
                request(STATE_COMMAND, &[]),
                Some(inbound(STATE_COMMAND, &expected)),
            ),
        ]));
        let handle = SessionRunner::start(replay, target());
        ready(&handle).await;

        let state = applied(
            wait(
                handle
                    .dispatch(SessionCommand::SetAutoPowerOff(
                        AutoPowerOffSetting::Enabled(3),
                    ))
                    .expect("queue auto power off"),
            )
            .await
            .expect("acknowledged auto power off"),
        );
        assert_eq!(
            state.auto_power_off,
            Some(AutoPowerOff {
                enabled: true,
                duration: 3,
            })
        );
        handle.close().await.expect("close virtual link");
    }

    #[tokio::test(start_paused = true)]
    async fn a3955_reset_buttons_is_accepted_only_after_the_acknowledgement() {
        let initial = fixture_body(A3955_STATE);
        let replay = Replay(VecDeque::from([
            (request(IDENTITY_COMMAND, &[]), None),
            (
                request(STATE_COMMAND, &[]),
                Some(inbound(STATE_COMMAND, &initial)),
            ),
            (
                request(STATE_COMMAND, &[]),
                Some(inbound(STATE_COMMAND, &initial)),
            ),
            (
                request(RESET_BUTTONS_COMMAND, &[]),
                Some(ack(RESET_BUTTONS_COMMAND)),
            ),
            (
                request(STATE_COMMAND, &[]),
                Some(inbound(STATE_COMMAND, &initial)),
            ),
        ]));
        let handle = SessionRunner::start(replay, target());
        ready(&handle).await;

        let outcome = wait(
            handle
                .dispatch(SessionCommand::ResetButtons)
                .expect("queue reset"),
        )
        .await
        .expect("acknowledged reset");
        let CommandOutcome::Accepted(state) = outcome else {
            panic!(
                "the P40i reset has no measured post-reset state; only the acknowledgement confirms it"
            );
        };
        assert_eq!(state.model, openscl4_session::ModelDriver::A3955);
        handle.close().await.expect("close virtual link");
    }

    #[tokio::test(start_paused = true)]
    async fn a3955_reset_buttons_without_an_acknowledgement_is_unconfirmed() {
        let initial = fixture_body(A3955_STATE);
        let replay = Replay(VecDeque::from([
            (request(IDENTITY_COMMAND, &[]), None),
            (
                request(STATE_COMMAND, &[]),
                Some(inbound(STATE_COMMAND, &initial)),
            ),
            (
                request(STATE_COMMAND, &[]),
                Some(inbound(STATE_COMMAND, &initial)),
            ),
            (request(RESET_BUTTONS_COMMAND, &[]), None),
        ]));
        let handle = SessionRunner::start(replay, target());
        ready(&handle).await;

        let result = wait(
            handle
                .dispatch(SessionCommand::ResetButtons)
                .expect("queue reset"),
        )
        .await;
        assert!(
            matches!(result, Err(CommandError::Unconfirmed(_))),
            "a state read must not confirm the P40i reset: {result:?}"
        );
        handle.close().await.expect("close virtual link");
    }

    #[tokio::test(start_paused = true)]
    async fn submode_changes_run_the_ordered_legacy_migration_steps() {
        // The measured Liberty state is in Manual noise canceling with a low
        // ambient mode of NoiseCanceling. Each case needs a parent change, the
        // requested field and the parent restored to the requested target.
        let cases = [
            (
                SessionCommand::SetTransparencyMode(TransparencyMode::FullyTransparent),
                vec![
                    [0x01, 0x50, 0x01, 0x00, 0x01, 0x01, 0x03],
                    [0x01, 0x50, 0x00, 0x00, 0x01, 0x01, 0x03],
                    [0x00, 0x50, 0x00, 0x00, 0x01, 0x01, 0x03],
                ],
            ),
            (
                SessionCommand::SetTransportationMode(TransportationMode::Bus),
                vec![
                    [0x00, 0x50, 0x01, 0x02, 0x01, 0x01, 0x03],
                    [0x00, 0x50, 0x01, 0x02, 0x01, 0x01, 0x02],
                    [0x00, 0x50, 0x01, 0x00, 0x01, 0x01, 0x02],
                ],
            ),
            (
                SessionCommand::SetEnvironmentDetection(false),
                vec![
                    [0x00, 0x50, 0x01, 0x01, 0x01, 0x01, 0x03],
                    [0x00, 0x50, 0x01, 0x01, 0x01, 0x00, 0x03],
                    [0x00, 0x50, 0x01, 0x00, 0x01, 0x00, 0x03],
                ],
            ),
        ];
        for (command, steps) in cases {
            let initial = fixture_body(A3947_STATE);
            let mut exchanges = VecDeque::from([
                (request(IDENTITY_COMMAND, &[]), None),
                (
                    request(STATE_COMMAND, &[]),
                    Some(inbound(STATE_COMMAND, &initial)),
                ),
                // The write is resolved from a fresh state read.
                (
                    request(STATE_COMMAND, &[]),
                    Some(inbound(STATE_COMMAND, &initial)),
                ),
            ]);
            for step in &steps {
                exchanges.push_back((
                    request(SOUND_MODE_COMMAND, step),
                    Some(ack(SOUND_MODE_COMMAND)),
                ));
            }
            let last = *steps.last().expect("a migration has steps");
            exchanges.push_back((
                request(STATE_COMMAND, &[]),
                Some(inbound(STATE_COMMAND, &with_block(&initial, last))),
            ));
            let handle = SessionRunner::start(Replay(exchanges), target());
            ready(&handle).await;
            let outcome = wait(handle.dispatch(command).expect("queue the migration")).await;
            applied(outcome.expect("applied migration"));
            handle.close().await.expect("close virtual link");
        }
    }
    #[tokio::test(start_paused = true)]
    async fn unknown_button_and_level_values_are_refused_before_the_frame() {
        let initial = fixture_body(A3947_STATE);
        for command in [
            SessionCommand::SetExtendedManualNoiseCanceling(6),
            SessionCommand::SetFamilyButtonAction {
                button: FamilyButton::LeftSinglePress,
                action: Some(9),
            },
        ] {
            let replay = Replay(VecDeque::from([
                (request(IDENTITY_COMMAND, &[]), None),
                (
                    request(STATE_COMMAND, &[]),
                    Some(inbound(STATE_COMMAND, &initial)),
                ),
            ]));
            let handle = SessionRunner::start(replay, target());
            ready(&handle).await;
            let result = wait(handle.dispatch(command).expect("queue the refused value")).await;
            handle.close().await.expect("close virtual link");
            assert!(
                matches!(
                    result,
                    Err(CommandError::Model(
                        ModelError::InvalidSoundModeWrite | ModelError::InvalidButtonWrite
                    ))
                ),
                "{result:?}"
            );
        }
    }

    // -- Single-step ANC sub-mode writes found untested by the review --------

    /// The Liberty 4 NC transportation scenario is one `06 81` step: the legacy
    /// `SoundModes::bytes()` formula re-encodes the whole block from the fresh
    /// state, so only the transportation byte changes. The fresh state is the
    /// captured frame with the documented noise-canceling sub-mode byte set to
    /// Transportation (`02`), and the read-back repeats it with only the
    /// documented transportation byte set to Bus (`02`).
    #[tokio::test(start_paused = true)]
    async fn confirms_a_liberty_transportation_mode_write_from_a_fresh_state() {
        let initial = with_byte(
            &fixture_body(A3947_STATE),
            A3947_SOUND_MODE_FIELDS.start + 3,
            0x02,
        );
        let changed = with_byte(&initial, A3947_SOUND_MODE_FIELDS.start + 6, 0x02);
        let replay = Replay(VecDeque::from([
            (request(IDENTITY_COMMAND, &[]), None),
            (
                request(STATE_COMMAND, &[]),
                Some(inbound(STATE_COMMAND, &initial)),
            ),
            (
                request(STATE_COMMAND, &[]),
                Some(inbound(STATE_COMMAND, &initial)),
            ),
            (
                request(
                    SOUND_MODE_COMMAND,
                    &[0x00, 0x50, 0x01, 0x02, 0x01, 0x01, 0x02],
                ),
                Some(ack(SOUND_MODE_COMMAND)),
            ),
            (
                request(STATE_COMMAND, &[]),
                Some(inbound(STATE_COMMAND, &changed)),
            ),
        ]));
        let handle = SessionRunner::start(replay, target());
        let baseline = ready(&handle).await;
        let before = baseline.extended_sound_modes.expect("extended fields");
        assert_eq!(
            before.noise_canceling_mode,
            Some(NoiseCancelingMode::Transportation)
        );
        assert_eq!(before.transportation_mode, Some(TransportationMode::Car));

        let state = applied(
            wait(
                handle
                    .dispatch(SessionCommand::SetTransportationMode(
                        TransportationMode::Bus,
                    ))
                    .expect("queue the transportation scenario"),
            )
            .await
            .expect("confirm the transportation scenario"),
        );
        let modes = state.extended_sound_modes.expect("extended fields");
        assert_eq!(modes.transportation_mode, Some(TransportationMode::Bus));
        // The write echoes the other six measured bytes.
        assert_eq!(
            modes.noise_canceling_mode,
            Some(NoiseCancelingMode::Transportation)
        );
        assert_eq!(modes.manual_noise_canceling, Some(5));
        assert_eq!(modes.wind_noise_suppression, Some(true));
        assert_eq!(modes.environment_detection, Some(true));
        handle.close().await.expect("close virtual link");
    }

    /// Environment detection is one `06 81` step while the noise-canceling
    /// sub-mode is Adaptive; the fresh state is the captured frame with the
    /// documented sub-mode byte patched to `01` and the read-back clears the
    /// documented environment-detection byte.
    #[tokio::test(start_paused = true)]
    async fn confirms_a_liberty_environment_detection_write_from_a_fresh_state() {
        let initial = with_byte(
            &fixture_body(A3947_STATE),
            A3947_SOUND_MODE_FIELDS.start + 3,
            0x01,
        );
        let changed = with_byte(&initial, A3947_SOUND_MODE_FIELDS.start + 5, 0x00);
        let replay = Replay(VecDeque::from([
            (request(IDENTITY_COMMAND, &[]), None),
            (
                request(STATE_COMMAND, &[]),
                Some(inbound(STATE_COMMAND, &initial)),
            ),
            (
                request(STATE_COMMAND, &[]),
                Some(inbound(STATE_COMMAND, &initial)),
            ),
            (
                request(
                    SOUND_MODE_COMMAND,
                    &[0x00, 0x50, 0x01, 0x01, 0x01, 0x00, 0x03],
                ),
                Some(ack(SOUND_MODE_COMMAND)),
            ),
            (
                request(STATE_COMMAND, &[]),
                Some(inbound(STATE_COMMAND, &changed)),
            ),
        ]));
        let handle = SessionRunner::start(replay, target());
        let baseline = ready(&handle).await;
        let before = baseline.extended_sound_modes.expect("extended fields");
        assert_eq!(
            before.noise_canceling_mode,
            Some(NoiseCancelingMode::Adaptive)
        );
        assert_eq!(before.environment_detection, Some(true));

        let state = applied(
            wait(
                handle
                    .dispatch(SessionCommand::SetEnvironmentDetection(false))
                    .expect("queue the environment detection"),
            )
            .await
            .expect("confirm the environment detection"),
        );
        let modes = state.extended_sound_modes.expect("extended fields");
        assert_eq!(modes.environment_detection, Some(false));
        assert_eq!(
            modes.noise_canceling_mode,
            Some(NoiseCancelingMode::Adaptive)
        );
        assert_eq!(modes.transportation_mode, Some(TransportationMode::Car));
        assert_eq!(modes.wind_noise_suppression, Some(true));
        handle.close().await.expect("close virtual link");
    }

    /// Wind-noise suppression is one `06 81` step on the captured Liberty
    /// state: only the low bit of the documented wind byte is cleared and the
    /// read-only detected bit stays.
    #[tokio::test(start_paused = true)]
    async fn confirms_a_liberty_wind_noise_suppression_write_from_a_fresh_state() {
        let initial = fixture_body(A3947_STATE);
        let changed = with_byte(&initial, A3947_SOUND_MODE_FIELDS.start + 4, 0x00);
        let replay = Replay(VecDeque::from([
            (request(IDENTITY_COMMAND, &[]), None),
            (
                request(STATE_COMMAND, &[]),
                Some(inbound(STATE_COMMAND, &initial)),
            ),
            (
                request(STATE_COMMAND, &[]),
                Some(inbound(STATE_COMMAND, &initial)),
            ),
            (
                request(
                    SOUND_MODE_COMMAND,
                    &[0x00, 0x50, 0x01, 0x00, 0x00, 0x01, 0x03],
                ),
                Some(ack(SOUND_MODE_COMMAND)),
            ),
            (
                request(STATE_COMMAND, &[]),
                Some(inbound(STATE_COMMAND, &changed)),
            ),
        ]));
        let handle = SessionRunner::start(replay, target());
        let baseline = ready(&handle).await;
        let before = baseline.extended_sound_modes.expect("extended fields");
        assert_eq!(before.wind_noise_suppression, Some(true));

        let state = applied(
            wait(
                handle
                    .dispatch(SessionCommand::SetExtendedWindNoiseSuppression(false))
                    .expect("queue the wind-noise suppression"),
            )
            .await
            .expect("confirm the wind-noise suppression"),
        );
        let modes = state.extended_sound_modes.expect("extended fields");
        assert_eq!(modes.wind_noise_suppression, Some(false));
        assert_eq!(modes.wind_noise_detected, Some(false));
        assert_eq!(modes.noise_canceling_mode, Some(NoiseCancelingMode::Manual));
        handle.close().await.expect("close virtual link");
    }

    /// The same one-step wind-noise write on the P40i: the body is the legacy
    /// seven-byte block with the documented wind byte cleared, and the
    /// read-only adaptive-sensitivity byte is echoed.
    #[tokio::test(start_paused = true)]
    async fn confirms_the_p40i_wind_noise_suppression_write_from_a_fresh_state() {
        let initial = fixture_body(A3955_STATE);
        let changed = with_byte(&initial, A3955_SOUND_MODE_FIELDS.start + 4, 0x00);
        let replay = Replay(VecDeque::from([
            (request(IDENTITY_COMMAND, &[]), None),
            (
                request(STATE_COMMAND, &[]),
                Some(inbound(STATE_COMMAND, &initial)),
            ),
            (
                request(STATE_COMMAND, &[]),
                Some(inbound(STATE_COMMAND, &initial)),
            ),
            (
                request(
                    SOUND_MODE_COMMAND,
                    &[0x00, 0x51, 0x01, 0x02, 0x00, 0xff, 0x01],
                ),
                Some(ack(SOUND_MODE_COMMAND)),
            ),
            (
                request(STATE_COMMAND, &[]),
                Some(inbound(STATE_COMMAND, &changed)),
            ),
        ]));
        let handle = SessionRunner::start(replay, target());
        let baseline = ready(&handle).await;
        assert_eq!(
            baseline
                .extended_sound_modes
                .expect("extended fields")
                .wind_noise_suppression,
            Some(true)
        );

        let state = applied(
            wait(
                handle
                    .dispatch(SessionCommand::SetExtendedWindNoiseSuppression(false))
                    .expect("queue the wind-noise suppression"),
            )
            .await
            .expect("confirm the wind-noise suppression"),
        );
        let modes = state.extended_sound_modes.expect("extended fields");
        assert_eq!(modes.wind_noise_suppression, Some(false));
        assert_eq!(
            modes.multi_scene_noise_canceling,
            Some(MultiSceneNoiseCanceling::Outdoor)
        );
        assert_eq!(modes.adaptive_sensitivity_level, Some(0xff));
        handle.close().await.expect("close virtual link");
    }

    /// A read-back that keeps the old value does not confirm a single-step
    /// sub-mode write: the session reports the typed extended sound-mode
    /// mismatch at the reply deadline instead of `Applied`.
    #[tokio::test(start_paused = true)]
    async fn a_single_step_submode_read_back_that_keeps_the_old_value_is_a_typed_mismatch() {
        let cases: [(Vec<u8>, SessionCommand, [u8; 7], ExtendedSoundModeSetting); 4] = [
            (
                with_byte(
                    &fixture_body(A3947_STATE),
                    A3947_SOUND_MODE_FIELDS.start + 3,
                    0x02,
                ),
                SessionCommand::SetTransportationMode(TransportationMode::Bus),
                [0x00, 0x50, 0x01, 0x02, 0x01, 0x01, 0x02],
                ExtendedSoundModeSetting::Transportation(TransportationMode::Bus),
            ),
            (
                with_byte(
                    &fixture_body(A3947_STATE),
                    A3947_SOUND_MODE_FIELDS.start + 3,
                    0x01,
                ),
                SessionCommand::SetEnvironmentDetection(false),
                [0x00, 0x50, 0x01, 0x01, 0x01, 0x00, 0x03],
                ExtendedSoundModeSetting::EnvironmentDetection(false),
            ),
            (
                fixture_body(A3947_STATE),
                SessionCommand::SetExtendedWindNoiseSuppression(false),
                [0x00, 0x50, 0x01, 0x00, 0x00, 0x01, 0x03],
                ExtendedSoundModeSetting::WindNoiseSuppression(false),
            ),
            (
                fixture_body(A3955_STATE),
                SessionCommand::SetExtendedWindNoiseSuppression(false),
                [0x00, 0x51, 0x01, 0x02, 0x00, 0xff, 0x01],
                ExtendedSoundModeSetting::WindNoiseSuppression(false),
            ),
        ];
        for (initial, command, write, requested) in cases {
            let mut exchanges = VecDeque::from([
                (request(IDENTITY_COMMAND, &[]), None),
                (
                    request(STATE_COMMAND, &[]),
                    Some(inbound(STATE_COMMAND, &initial)),
                ),
                (
                    request(STATE_COMMAND, &[]),
                    Some(inbound(STATE_COMMAND, &initial)),
                ),
                (
                    request(SOUND_MODE_COMMAND, &write),
                    Some(ack(SOUND_MODE_COMMAND)),
                ),
            ]);
            // Every read-back up to the deadline still reports the old value.
            for _ in 0..15 {
                exchanges.push_back((
                    request(STATE_COMMAND, &[]),
                    Some(inbound(STATE_COMMAND, &initial)),
                ));
            }
            let handle = SessionRunner::start(Replay(exchanges), target());
            ready(&handle).await;
            let result = wait(handle.dispatch(command).expect("queue the sub-mode")).await;
            handle.close().await.expect("close virtual link");
            let Err(CommandError::ExtendedSoundModeMismatch {
                requested: observed_request,
                observed,
            }) = result
            else {
                panic!("an unchanged read-back must not confirm {requested:?}: {result:?}");
            };
            assert_eq!(observed_request, requested);
            assert!(observed.is_some(), "{requested:?}");
        }
    }

    // -- Gestures in the disconnected TWS half -------------------------------

    /// The legacy per-button builder chooses the TWS half from the reported
    /// status: with the earbuds disconnected the action goes into the high
    /// nibble of the documented action byte and the connected half is kept.
    #[tokio::test(start_paused = true)]
    async fn a_liberty_button_action_is_written_to_the_disconnected_tws_half() {
        // The measured TWS status is the second state byte; zero reports a
        // disconnected link.
        let initial = with_byte(&fixture_body(A3947_STATE), 1, 0x00);
        let changed = with_byte(&initial, A3947_BUTTONS.start + 1, 0x16);
        let replay = Replay(VecDeque::from([
            (request(IDENTITY_COMMAND, &[]), None),
            (
                request(STATE_COMMAND, &[]),
                Some(inbound(STATE_COMMAND, &initial)),
            ),
            (
                request(STATE_COMMAND, &[]),
                Some(inbound(STATE_COMMAND, &initial)),
            ),
            (
                request(BUTTON_COMMAND, &[0x00, 0x02, 0x16]),
                Some(ack(BUTTON_COMMAND)),
            ),
            (
                request(STATE_COMMAND, &[]),
                Some(inbound(STATE_COMMAND, &changed)),
            ),
        ]));
        let handle = SessionRunner::start(replay, target());
        let baseline = ready(&handle).await;
        assert_eq!(baseline.tws_connected, Some(false));
        // The measured disconnected half reports action id 6 and stays intact
        // when the write changes the connected half.
        assert_eq!(
            baseline.button_action(FamilyButton::LeftSinglePress),
            Some(6)
        );

        let state = applied(
            wait(
                handle
                    .dispatch(SessionCommand::SetFamilyButtonAction {
                        button: FamilyButton::LeftSinglePress,
                        action: Some(1),
                    })
                    .expect("queue the disconnected button action"),
            )
            .await
            .expect("confirm the disconnected button action"),
        );
        assert_eq!(state.button_action(FamilyButton::LeftSinglePress), Some(1));
        assert_eq!(
            state.button_enabled(FamilyButton::LeftSinglePress),
            Some(true)
        );
        handle.close().await.expect("close virtual link");
    }

    /// The P40i reports one action byte per button and no enabled flag: with the
    /// earbuds disconnected the written action occupies the high nibble of the
    /// documented action byte.
    #[tokio::test(start_paused = true)]
    async fn a_p40i_button_action_is_written_to_the_disconnected_tws_half() {
        let initial = with_byte(&fixture_body(A3955_STATE), 1, 0x00);
        let changed = with_byte(&initial, A3955_BUTTONS.start + 2, 0x13);
        let replay = Replay(VecDeque::from([
            (request(IDENTITY_COMMAND, &[]), None),
            (
                request(STATE_COMMAND, &[]),
                Some(inbound(STATE_COMMAND, &initial)),
            ),
            (
                request(STATE_COMMAND, &[]),
                Some(inbound(STATE_COMMAND, &initial)),
            ),
            (
                request(BUTTON_COMMAND, &[0x00, 0x00, 0x13]),
                Some(ack(BUTTON_COMMAND)),
            ),
            (
                request(STATE_COMMAND, &[]),
                Some(inbound(STATE_COMMAND, &changed)),
            ),
        ]));
        let handle = SessionRunner::start(replay, target());
        let baseline = ready(&handle).await;
        assert_eq!(baseline.tws_connected, Some(false));
        assert_eq!(
            baseline.button_action(FamilyButton::LeftDoublePress),
            Some(6)
        );

        let state = applied(
            wait(
                handle
                    .dispatch(SessionCommand::SetFamilyButtonAction {
                        button: FamilyButton::LeftDoublePress,
                        action: Some(1),
                    })
                    .expect("queue the disconnected button action"),
            )
            .await
            .expect("confirm the disconnected button action"),
        );
        assert_eq!(state.button_action(FamilyButton::LeftDoublePress), Some(1));
        handle.close().await.expect("close virtual link");
    }

    /// An unrecognized TWS status byte leaves the written half unknown: the
    /// gesture write is refused before any frame instead of guessing a half.
    #[tokio::test(start_paused = true)]
    async fn an_unrecognized_tws_status_refuses_a_button_action_before_the_frame() {
        let initial = with_byte(&fixture_body(A3947_STATE), 1, 0x02);
        // No button frame is queued: a refused write must not transmit.
        let replay = Replay(VecDeque::from([
            (request(IDENTITY_COMMAND, &[]), None),
            (
                request(STATE_COMMAND, &[]),
                Some(inbound(STATE_COMMAND, &initial)),
            ),
        ]));
        let handle = SessionRunner::start(replay, target());
        let baseline = ready(&handle).await;
        assert_eq!(baseline.tws_connected, None);
        assert_eq!(baseline.button_action(FamilyButton::LeftSinglePress), None);

        let result = wait(
            handle
                .dispatch(SessionCommand::SetFamilyButtonAction {
                    button: FamilyButton::LeftSinglePress,
                    action: Some(1),
                })
                .expect("queue the refused button action"),
        )
        .await;
        assert_eq!(
            result,
            Err(CommandError::Model(ModelError::InvalidButtonWrite))
        );
        handle.close().await.expect("close virtual link");
    }

    #[tokio::test(start_paused = true)]
    async fn a3947_residual_flag_writes_are_confirmed_from_a_fresh_state() {
        let handle = SessionRunner::start(VirtualA3947, target());
        ready(&handle).await;
        for command in [
            SessionCommand::SetTouchTone(false),
            SessionCommand::SetAutoPlayPause(true),
            SessionCommand::SetWearingTone(true),
            SessionCommand::SetSoundLeakCompensation(false),
            SessionCommand::SetTouchLock(false),
            SessionCommand::SetLowBatteryPrompt(false),
            SessionCommand::SetSurroundSound(true),
        ] {
            let outcome = wait(handle.dispatch(command).expect("queue the flag write")).await;
            applied(outcome.expect("flag write applied"));
        }
        let view = handle.confirmed_view().await.expect("confirmed view");
        let ConnectionState::Ready(state) = view.connection else {
            panic!("expected a confirmed state");
        };
        assert_eq!(state.touch_tone, Some(false));
        assert_eq!(state.settings.auto_play_pause, Some(true));
        assert_eq!(state.settings.wearing_tone, Some(true));
        assert_eq!(state.sound_leak_compensation, Some(false));
        assert_eq!(state.touch_lock, Some(false));
        assert_eq!(state.settings.low_battery_prompt, Some(false));
        assert_eq!(state.surround_sound, Some(true));
        handle.close().await.expect("close virtual link");
    }

    #[tokio::test(start_paused = true)]
    async fn a3947_limiter_commands_are_confirmed_from_a_fresh_state() {
        let handle = SessionRunner::start(VirtualA3947, target());
        ready(&handle).await;
        for command in [
            SessionCommand::SetLimitHighVolume {
                enabled: false,
                db_limit: 85,
            },
            SessionCommand::SetLimitHighVolumeRefreshRate(VolumeLimitRefreshRate::OneMinute),
        ] {
            let outcome = wait(handle.dispatch(command).expect("queue the limiter write")).await;
            applied(outcome.expect("limiter write applied"));
        }
        let view = handle.confirmed_view().await.expect("confirmed view");
        let ConnectionState::Ready(state) = view.connection else {
            panic!("expected a confirmed state");
        };
        assert_eq!(
            state.settings.limit_high_volume,
            Some(LimitHighVolume {
                enabled: false,
                db_limit: 85,
                refresh_rate: VolumeLimitRefreshRate::OneMinute,
            })
        );
        handle.close().await.expect("close virtual link");
    }

    #[tokio::test(start_paused = true)]
    async fn a3955_touch_tone_low_battery_and_limiter_are_confirmed_from_the_state() {
        let handle = SessionRunner::start(VirtualA3955, target());
        ready(&handle).await;
        for command in [
            SessionCommand::SetTouchTone(true),
            SessionCommand::SetLowBatteryPrompt(false),
            SessionCommand::SetLimitHighVolume {
                enabled: true,
                db_limit: 80,
            },
            SessionCommand::SetLimitHighVolumeRefreshRate(VolumeLimitRefreshRate::OneMinute),
        ] {
            let outcome = wait(handle.dispatch(command).expect("queue the flag write")).await;
            applied(outcome.expect("flag write applied"));
        }
        let view = handle.confirmed_view().await.expect("confirmed view");
        let ConnectionState::Ready(state) = view.connection else {
            panic!("expected a confirmed state");
        };
        assert_eq!(state.touch_tone, Some(true));
        assert_eq!(state.settings.low_battery_prompt, Some(false));
        assert_eq!(
            state.settings.limit_high_volume,
            Some(LimitHighVolume {
                enabled: true,
                db_limit: 80,
                refresh_rate: VolumeLimitRefreshRate::OneMinute,
            })
        );
        handle.close().await.expect("close virtual link");
    }

    #[tokio::test(start_paused = true)]
    async fn a3947_only_flags_its_driver_registers_are_writable() {
        let handle = SessionRunner::start(VirtualA3955, target());
        ready(&handle).await;
        for (command, error) in [
            (
                SessionCommand::SetSurroundSound(true),
                ModelError::InvalidSurroundSoundWrite,
            ),
            (
                SessionCommand::SetTouchLock(true),
                ModelError::InvalidTouchLockWrite,
            ),
        ] {
            let result = wait(handle.dispatch(command).expect("queue the refused write")).await;
            assert_eq!(result, Err(CommandError::Model(error)));
        }
        handle.close().await.expect("close virtual link");
    }

    #[tokio::test(start_paused = true)]
    async fn a3955_multipoint_actions_are_confirmed_by_a_fresh_complete_list() {
        let handle = SessionRunner::start(VirtualA3955, target());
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
    #[tokio::test(start_paused = true)]
    async fn a3955_connect_is_limited_by_the_two_active_sources() {
        let handle = SessionRunner::start(VirtualA3955, target());
        ready(&handle).await;
        let view = handle.confirmed_view().await.expect("confirmed view");
        let peers = view.peers.clone().expect("the enabled multipoint list");
        assert_eq!(
            peers.iter().filter(|peer| peer.connected).count(),
            2,
            "the measured virtual list starts with two active sources"
        );
        let disconnected = peers
            .iter()
            .find(|peer| !peer.connected)
            .expect("a remembered disconnected peer");
        let result = wait(
            handle
                .dispatch(SessionCommand::ConnectPeer {
                    id: disconnected.id,
                })
                .expect("queue the limited connect"),
        )
        .await;
        assert_eq!(result, Err(CommandError::TooManyConnectedPeers));
        handle.close().await.expect("close virtual link");
    }
    fn applied(outcome: CommandOutcome) -> DeviceState {
        match outcome {
            CommandOutcome::Applied(state) => state,
            CommandOutcome::Accepted(_) => panic!("expected a read-back confirmation"),
            other => panic!("expected an applied state write, got {other:?}"),
        }
    }

    async fn ready(handle: &SessionHandle) -> DeviceState {
        let view = tokio::time::timeout(std::time::Duration::from_secs(3), handle.confirmed_view())
            .await
            .expect("sync deadline")
            .expect("confirmed state");
        let ConnectionState::Ready(state) = view.connection else {
            panic!("expected a confirmed state");
        };
        state
    }

    async fn wait(
        pending: openscl4_session::PendingCommand,
    ) -> Result<CommandOutcome, CommandError> {
        tokio::time::timeout(std::time::Duration::from_secs(10), pending.wait())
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

    fn ack(command: [u8; 2]) -> Bytes {
        inbound(command, &[])
    }

    fn fixture_body(frame: &[u8]) -> Vec<u8> {
        let mut decoder = FrameDecoder::default();
        decoder.push(frame);
        let frame = decoder
            .next_frame()
            .expect("valid fixture frame")
            .expect("complete fixture frame");
        frame.body.to_vec()
    }

    /// The measured A3947 state with its seven-byte sound-mode block replaced.
    fn with_block(initial: &[u8], block: [u8; 7]) -> Vec<u8> {
        let mut body = initial.to_vec();
        body[126..133].copy_from_slice(&block);
        body
    }

    fn with_byte(initial: &[u8], offset: usize, value: u8) -> Vec<u8> {
        let mut body = initial.to_vec();
        body[offset] = value;
        body
    }

    /// Applies the documented auto power off write effect to the confirmed
    /// state: the enabled flag at `offset` and the duration index one byte later.
    fn with_auto_power_off(initial: &[u8], offset: usize, enabled: u8, duration: u8) -> Vec<u8> {
        let mut body = initial.to_vec();
        body[offset] = enabled;
        body[offset + 1] = duration;
        body
    }

    /// Applies the documented equalizer write effect to the first channel only.
    fn with_first_channel(initial: &[u8], write: &[u8]) -> Vec<u8> {
        let mut body = initial.to_vec();
        let bands = A3947_EQUALIZER_BANDS.start;
        body[bands..bands + 10].copy_from_slice(&write[4..14]);
        body
    }

    /// Applies the documented P40i equalizer write effect to the first channel
    /// only; the measured second channel block stays absent.
    fn with_p40i_first_channel(initial: &[u8], write: &[u8]) -> Vec<u8> {
        let mut body = initial.to_vec();
        let bands = A3955_EQUALIZER_BANDS.start;
        body[bands..bands + 10].copy_from_slice(&write[4..14]);
        body
    }

    /// Applies the documented equalizer write effect to a confirmed state.
    fn with_equalizer(
        initial: &[u8],
        write: &[u8],
        preset: std::ops::Range<usize>,
        bands: std::ops::Range<usize>,
    ) -> Vec<u8> {
        let mut body = initial.to_vec();
        body[preset].copy_from_slice(&write[0..2]);
        body[bands].copy_from_slice(&write[4..24]);
        body
    }
}

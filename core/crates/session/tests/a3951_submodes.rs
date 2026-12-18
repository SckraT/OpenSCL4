#![forbid(unsafe_code)]

//! A3951 sub-mode session evidence.
//!
//! The request/response bodies are fixed legacy-derived fixtures. No physical
//! capture exists: the state bytes are the derived 84-byte A3951 layout and
//! the `06 81` bodies are reconstructed from the shared legacy
//! `SoundModesStateModifier` ordering and the A3951 `AvailableSoundModes`
//! registration.

#[cfg(test)]
#[path = "support/capture_replay.rs"]
mod capture_replay;

#[cfg(test)]
mod tests {
    use std::collections::VecDeque;
    use std::time::Duration;

    use async_trait::async_trait;
    use bytes::Bytes;
    use openscl4_models::{AmbientNoiseCancelingMode, ModelError, TransparencyMode};
    use openscl4_protocol::{Direction, FrameDecoder, encode_frame};
    use openscl4_session::{
        CommandError, CommandOutcome, CommandResult, ConnectionState, DeviceState, DispatchError,
        IoStage, ModelDriver, PendingCommand, SessionCommand, SessionError, SessionHandle,
        SessionRunner, SoundMode, UnidentifiedReason, UnidentifiedState,
    };
    use openscl4_transport::{
        ConnectTarget, LinkRx, LinkTx, RedactedMac, TransportError, TransportLink,
        TransportProvider,
    };
    use tokio::sync::mpsc;

    use super::capture_replay::{Exchange, Replay};

    const IDENTITY_COMMAND: [u8; 2] = [0x01, 0x05];
    const STATE_COMMAND: [u8; 2] = [0x01, 0x01];
    const LDAC_STATE_COMMAND: [u8; 2] = [0x01, 0x7F];
    const SOUND_MODE_COMMAND: [u8; 2] = [0x06, 0x81];

    const A3951_IDENTITY: &[u8] = include_bytes!("../../../data/a3951-identity.bin");
    const A3951_STATE: &[u8] = include_bytes!("../../../data/a3951-state.bin");
    const A3951_LDAC: &[u8] = include_bytes!("../../../data/a3951-ldac.bin");

    fn fixture_frame(fixture: &[u8]) -> openscl4_protocol::Frame {
        let mut decoder = FrameDecoder::default();
        decoder.push(fixture);
        decoder
            .next_frame()
            .expect("valid fixture")
            .expect("complete fixture")
    }

    fn state_body(fixture: &[u8]) -> Vec<u8> {
        let frame = fixture_frame(fixture);
        assert_eq!(frame.direction, Direction::Inbound);
        assert_eq!(frame.command, STATE_COMMAND);
        frame.body.to_vec()
    }

    fn state_with(base: &[u8], block: [u8; 4]) -> Vec<u8> {
        let mut body = base.to_vec();
        body[77..81].copy_from_slice(&block);
        body
    }

    fn request(command: [u8; 2], body: &[u8]) -> Bytes {
        encode_frame(Direction::Outbound, command, body).expect("outbound frame")
    }

    fn inbound(command: [u8; 2], body: &[u8]) -> Bytes {
        encode_frame(Direction::Inbound, command, body).expect("inbound frame")
    }

    fn state_reply(body: &[u8]) -> Exchange {
        (
            request(STATE_COMMAND, &[]),
            Some(inbound(STATE_COMMAND, body)),
        )
    }

    fn state_silence() -> Exchange {
        (request(STATE_COMMAND, &[]), None)
    }

    fn ack(body: &[u8]) -> Exchange {
        (
            request(SOUND_MODE_COMMAND, body),
            Some(inbound(SOUND_MODE_COMMAND, &[])),
        )
    }

    fn startup(state: &[u8]) -> Vec<Exchange> {
        vec![
            (
                request(IDENTITY_COMMAND, &[]),
                Some(inbound(
                    IDENTITY_COMMAND,
                    fixture_frame(A3951_IDENTITY).body.as_ref(),
                )),
            ),
            (
                request(LDAC_STATE_COMMAND, &[]),
                Some(inbound(
                    LDAC_STATE_COMMAND,
                    fixture_frame(A3951_LDAC).body.as_ref(),
                )),
            ),
            state_reply(state),
        ]
    }

    fn target() -> ConnectTarget {
        ConnectTarget {
            service: None,
            mac: RedactedMac::from_octets([0; 6]),
        }
    }

    async fn ready(handle: &SessionHandle) -> DeviceState {
        let view = tokio::time::timeout(Duration::from_secs(5), handle.confirmed_view())
            .await
            .expect("sync deadline")
            .expect("confirmed state");
        let ConnectionState::Ready(state) = view.connection else {
            panic!("expected a confirmed state, got {:?}", view.connection);
        };
        state
    }

    async fn wait(pending: PendingCommand) -> CommandResult {
        tokio::time::timeout(Duration::from_secs(10), pending.wait())
            .await
            .expect("command deadline")
    }

    #[tokio::test(start_paused = true)]
    async fn a3951_noise_canceling_supports_all_four_modes_and_confirms_each_read_back() {
        let base = state_body(A3951_STATE);
        let transport = state_with(&base, [0, 0, 1, 0]);
        let outdoor = state_with(&base, [0, 1, 1, 0]);
        let indoor = state_with(&base, [0, 2, 1, 0]);
        let custom = state_with(&base, [0, 3, 1, 0]);
        let steps = [
            (AmbientNoiseCancelingMode::Outdoor, &outdoor, [0, 1, 1, 0]),
            (AmbientNoiseCancelingMode::Indoor, &indoor, [0, 2, 1, 0]),
            (AmbientNoiseCancelingMode::Custom, &custom, [0, 3, 1, 0]),
            (
                AmbientNoiseCancelingMode::Transport,
                &transport,
                [0, 0, 1, 0],
            ),
        ];
        // Build the exact expected exchange list without deriving it from the codec.
        let mut exchanges = startup(&transport);
        let mut current = transport.clone();
        for (_, after, body) in steps {
            exchanges.push(state_reply(&current));
            exchanges.push(ack(&body));
            exchanges.push(state_reply(after));
            current = after.to_vec();
        }
        let handle = SessionRunner::start(Replay(VecDeque::from(exchanges)), target());
        let initial = ready(&handle).await;
        let initial_equalizer = initial.equalizer;
        let mut previous = initial;
        for (mode, after, _) in steps {
            let CommandOutcome::Applied(applied) = wait(
                handle
                    .dispatch(SessionCommand::SetAmbientNoiseCancelingMode(mode))
                    .expect("queue the sub-mode change"),
            )
            .await
            .expect("confirm the sub-mode change") else {
                panic!("expected an applied state");
            };
            assert_eq!(applied.sound_mode, Some(SoundMode::NoiseCanceling));
            assert_eq!(applied.ambient_noise_canceling_mode(), Some(mode));
            assert_eq!(
                applied.ambient_transparency_mode(),
                Some(TransparencyMode::VocalMode)
            );
            assert_eq!(applied.ambient_custom_noise_canceling(), Some(0));
            assert_eq!(applied.equalizer, initial_equalizer);
            assert_eq!(
                ModelDriver::A3951
                    .decode_confirmed_state(after)
                    .map(|state| state.a3951_sound_modes()),
                Some(applied.a3951_sound_modes())
            );
            previous = applied;
        }
        assert_eq!(previous.equalizer, initial_equalizer);
        handle.close().await.expect("close virtual link");
    }

    #[tokio::test(start_paused = true)]
    async fn a3951_noise_canceling_from_normal_uses_three_frames_and_restores_the_original_state() {
        let initial = state_body(A3951_STATE);
        let indoor = state_with(&initial, [2, 2, 1, 0]);
        let exchanges = [
            startup(&initial),
            vec![
                state_reply(&initial),
                ack(&[0, 0, 1, 0]),
                ack(&[0, 2, 1, 0]),
                ack(&[2, 2, 1, 0]),
                state_reply(&indoor),
                state_reply(&indoor),
                ack(&[0, 2, 1, 0]),
                ack(&[0, 0, 1, 0]),
                ack(&[2, 0, 1, 0]),
                state_reply(&initial),
            ],
        ]
        .into_iter()
        .flatten()
        .collect::<VecDeque<Exchange>>();
        let handle = SessionRunner::start(Replay(exchanges), target());
        let original = ready(&handle).await;

        let CommandOutcome::Applied(changed) = wait(
            handle
                .dispatch(SessionCommand::SetAmbientNoiseCancelingMode(
                    AmbientNoiseCancelingMode::Indoor,
                ))
                .expect("queue the sub-mode change"),
        )
        .await
        .expect("confirm the sub-mode change") else {
            panic!("expected an applied state");
        };
        assert_eq!(changed.sound_mode, Some(SoundMode::Normal));
        assert_eq!(
            changed.ambient_noise_canceling_mode(),
            Some(AmbientNoiseCancelingMode::Indoor)
        );
        assert_eq!(changed.equalizer, original.equalizer);

        let CommandOutcome::Applied(restored) = wait(
            handle
                .dispatch(SessionCommand::SetAmbientNoiseCancelingMode(
                    AmbientNoiseCancelingMode::Transport,
                ))
                .expect("queue the restoring sub-mode"),
        )
        .await
        .expect("confirm the restoring sub-mode") else {
            panic!("expected an applied state");
        };
        assert_eq!(restored, original);
        handle.close().await.expect("close virtual link");
    }

    #[tokio::test(start_paused = true)]
    async fn a3951_transparency_confirms_both_modes_and_preserves_the_absent_custom_marker() {
        let base = state_body(A3951_STATE);
        let vocal_absent = state_with(&base, [1, 0, 1, u8::MAX]);
        let fully_transparent_absent = state_with(&base, [1, 0, 0, u8::MAX]);
        let exchanges = [
            startup(&vocal_absent),
            vec![
                state_reply(&vocal_absent),
                ack(&[1, 0, 0, u8::MAX]),
                state_reply(&fully_transparent_absent),
                state_reply(&fully_transparent_absent),
                ack(&[1, 0, 1, u8::MAX]),
                state_reply(&vocal_absent),
            ],
        ]
        .into_iter()
        .flatten()
        .collect::<VecDeque<Exchange>>();
        let handle = SessionRunner::start(Replay(exchanges), target());
        let original = ready(&handle).await;
        assert_eq!(
            original.ambient_transparency_mode(),
            Some(TransparencyMode::VocalMode)
        );
        assert_eq!(original.ambient_custom_noise_canceling(), None);

        let CommandOutcome::Applied(changed) = wait(
            handle
                .dispatch(SessionCommand::SetTransparencyMode(
                    TransparencyMode::FullyTransparent,
                ))
                .expect("queue transparency"),
        )
        .await
        .expect("confirm transparency") else {
            panic!("expected an applied state");
        };
        assert_eq!(changed.sound_mode, Some(SoundMode::Transparency));
        assert_eq!(
            changed.ambient_transparency_mode(),
            Some(TransparencyMode::FullyTransparent)
        );
        assert_eq!(changed.ambient_custom_noise_canceling(), None);
        assert_eq!(changed.equalizer, original.equalizer);

        let CommandOutcome::Applied(restored) = wait(
            handle
                .dispatch(SessionCommand::SetTransparencyMode(
                    TransparencyMode::VocalMode,
                ))
                .expect("queue vocal mode"),
        )
        .await
        .expect("confirm vocal mode") else {
            panic!("expected an applied state");
        };
        assert_eq!(restored, original);
        handle.close().await.expect("close virtual link");
    }

    #[tokio::test(start_paused = true)]
    async fn a3951_custom_level_confirms_zero_and_ten_from_a_fresh_read_back() {
        let base = state_body(A3951_STATE);
        let absent = state_with(&base, [0, 3, 1, u8::MAX]);
        let zero = state_with(&base, [0, 3, 1, 0]);
        let ten = state_with(&base, [0, 3, 1, 10]);
        let exchanges = [
            startup(&absent),
            vec![
                state_reply(&absent),
                ack(&[0, 3, 1, 0]),
                state_reply(&zero),
                state_reply(&zero),
                ack(&[0, 3, 1, 10]),
                state_reply(&ten),
            ],
        ]
        .into_iter()
        .flatten()
        .collect::<VecDeque<Exchange>>();
        let handle = SessionRunner::start(Replay(exchanges), target());
        let original = ready(&handle).await;
        assert_eq!(original.ambient_custom_noise_canceling(), None);

        let CommandOutcome::Applied(changed_to_zero) = wait(
            handle
                .dispatch(SessionCommand::SetAmbientCustomNoiseCanceling(0))
                .expect("queue zero"),
        )
        .await
        .expect("confirm zero") else {
            panic!("expected an applied zero level");
        };
        assert_eq!(changed_to_zero.ambient_custom_noise_canceling(), Some(0));
        assert_eq!(
            changed_to_zero.ambient_noise_canceling_mode(),
            Some(AmbientNoiseCancelingMode::Custom)
        );
        assert_eq!(
            changed_to_zero.ambient_transparency_mode(),
            Some(TransparencyMode::VocalMode)
        );
        assert_eq!(changed_to_zero.equalizer, original.equalizer);

        let CommandOutcome::Applied(changed_to_ten) = wait(
            handle
                .dispatch(SessionCommand::SetAmbientCustomNoiseCanceling(10))
                .expect("queue ten"),
        )
        .await
        .expect("confirm ten") else {
            panic!("expected an applied ten level");
        };
        assert_eq!(changed_to_ten.ambient_custom_noise_canceling(), Some(10));
        assert_eq!(changed_to_ten.equalizer, original.equalizer);

        assert_eq!(
            wait(
                handle
                    .dispatch(SessionCommand::SetAmbientCustomNoiseCanceling(11))
                    .expect("queue the invalid level"),
            )
            .await,
            Err(CommandError::Model(ModelError::InvalidSoundModeWrite))
        );
        handle.close().await.expect("close virtual link");
    }

    #[tokio::test(start_paused = true)]
    async fn a3951_ack_with_an_old_noise_mode_read_back_is_not_applied() {
        let base = state_body(A3951_STATE);
        let current = state_with(&base, [0, 0, 1, 0]);
        let handle = SessionRunner::start(StillA3951 { state: current }, target());
        ready(&handle).await;
        assert_eq!(
            wait(
                handle
                    .dispatch(SessionCommand::SetAmbientNoiseCancelingMode(
                        AmbientNoiseCancelingMode::Outdoor,
                    ))
                    .expect("queue the sub-mode change"),
            )
            .await,
            Err(CommandError::AmbientNoiseCancelingMismatch {
                requested: AmbientNoiseCancelingMode::Outdoor,
                observed: Some(AmbientNoiseCancelingMode::Transport),
                ambient: SoundMode::NoiseCanceling,
                observed_ambient: Some(SoundMode::NoiseCanceling),
            })
        );
        let _ = handle.close().await;
    }

    #[tokio::test(start_paused = true)]
    async fn a3951_ack_with_an_old_transparency_read_back_is_not_applied() {
        let base = state_body(A3951_STATE);
        let current = state_with(&base, [1, 0, 1, 0]);
        let handle = SessionRunner::start(StillA3951 { state: current }, target());
        ready(&handle).await;
        assert_eq!(
            wait(
                handle
                    .dispatch(SessionCommand::SetTransparencyMode(
                        TransparencyMode::FullyTransparent,
                    ))
                    .expect("queue transparency"),
            )
            .await,
            Err(CommandError::TransparencyModeMismatch {
                requested: TransparencyMode::FullyTransparent,
                observed: Some(TransparencyMode::VocalMode),
            })
        );
        let _ = handle.close().await;
    }

    #[tokio::test(start_paused = true)]
    async fn a3951_ack_with_an_old_custom_level_read_back_is_not_applied() {
        let base = state_body(A3951_STATE);
        let current = state_with(&base, [0, 3, 1, 0]);
        let handle = SessionRunner::start(StillA3951 { state: current }, target());
        ready(&handle).await;
        assert_eq!(
            wait(
                handle
                    .dispatch(SessionCommand::SetAmbientCustomNoiseCanceling(10))
                    .expect("queue the custom level"),
            )
            .await,
            Err(CommandError::AmbientCustomNoiseCancelingMismatch {
                requested: 10,
                observed: Some(0),
            })
        );
        let _ = handle.close().await;
    }

    #[tokio::test(start_paused = true)]
    async fn a3951_state_read_timeout_after_ack_is_unconfirmed() {
        let base = state_body(A3951_STATE);
        let current = state_with(&base, [0, 0, 1, 0]);
        let exchanges = [
            startup(&current),
            vec![state_reply(&current), ack(&[0, 1, 1, 0]), state_silence()],
        ]
        .into_iter()
        .flatten()
        .collect::<VecDeque<Exchange>>();
        let handle = SessionRunner::start(Replay(exchanges), target());
        ready(&handle).await;
        assert_eq!(
            wait(
                handle
                    .dispatch(SessionCommand::SetAmbientNoiseCancelingMode(
                        AmbientNoiseCancelingMode::Outdoor,
                    ))
                    .expect("queue the sub-mode change"),
            )
            .await,
            Err(CommandError::Unconfirmed(SessionError::Timeout(
                IoStage::Receive
            )))
        );
        let _ = handle.close().await;
    }

    #[tokio::test(start_paused = true)]
    async fn a3951_link_loss_before_the_fresh_read_back_is_unconfirmed_disconnected() {
        let base = state_body(A3951_STATE);
        let current = state_with(&base, [0, 0, 1, 0]);
        let exchanges = [
            startup(&current),
            vec![
                state_reply(&current),
                ack(&[0, 1, 1, 0]),
                (request(STATE_COMMAND, &[]), None),
            ],
        ]
        .into_iter()
        .flatten()
        .collect::<VecDeque<Exchange>>();
        let handle = SessionRunner::start(
            FailingReplay {
                exchanges,
                failure: TransportError::Disconnected,
            },
            target(),
        );
        ready(&handle).await;
        assert_eq!(
            wait(
                handle
                    .dispatch(SessionCommand::SetAmbientNoiseCancelingMode(
                        AmbientNoiseCancelingMode::Outdoor,
                    ))
                    .expect("queue the sub-mode change"),
            )
            .await,
            Err(CommandError::Unconfirmed(SessionError::Transport {
                stage: IoStage::Receive,
                error: TransportError::Disconnected,
            })),
            "the write was transmitted and acknowledged; a link loss during its read-back leaves it unconfirmed with the exact cause"
        );
        let _ = handle.close().await;
    }

    #[tokio::test(start_paused = true)]
    async fn a3951_fresh_pre_read_selects_the_transition_and_unknown_readback_is_unconfirmed() {
        let base = state_body(A3951_STATE);
        let initial = state_with(&base, [2, 0, 1, 0]);
        let fresh_noise_canceling = state_with(&base, [0, 0, 1, 0]);
        let outdoor = state_with(&base, [0, 1, 1, 0]);
        let exchanges = [
            startup(&initial),
            vec![
                state_reply(&fresh_noise_canceling),
                ack(&[0, 1, 1, 0]),
                state_reply(&outdoor),
            ],
        ]
        .into_iter()
        .flatten()
        .collect::<VecDeque<Exchange>>();
        let handle = SessionRunner::start(Replay(exchanges), target());
        ready(&handle).await;
        let CommandOutcome::Applied(applied) = wait(
            handle
                .dispatch(SessionCommand::SetAmbientNoiseCancelingMode(
                    AmbientNoiseCancelingMode::Outdoor,
                ))
                .expect("queue the sub-mode change"),
        )
        .await
        .expect("confirm the fresh-state transition") else {
            panic!("expected an applied state");
        };
        assert_eq!(applied.sound_mode, Some(SoundMode::NoiseCanceling));
        assert_eq!(
            applied.ambient_noise_canceling_mode(),
            Some(AmbientNoiseCancelingMode::Outdoor)
        );
        handle.close().await.expect("close virtual link");

        let mut unknown = fresh_noise_canceling.clone();
        unknown[78] = 4;
        let exchanges = [
            startup(&fresh_noise_canceling),
            vec![
                state_reply(&fresh_noise_canceling),
                ack(&[0, 1, 1, 0]),
                state_reply(&unknown),
            ],
        ]
        .into_iter()
        .flatten()
        .collect::<VecDeque<Exchange>>();
        let handle = SessionRunner::start(Replay(exchanges), target());
        ready(&handle).await;
        assert_eq!(
            wait(
                handle
                    .dispatch(SessionCommand::SetAmbientNoiseCancelingMode(
                        AmbientNoiseCancelingMode::Outdoor,
                    ))
                    .expect("queue the sub-mode change"),
            )
            .await,
            Err(CommandError::Unconfirmed(SessionError::Timeout(
                IoStage::Receive
            )))
        );
        let _ = handle.close().await;
    }

    #[tokio::test(start_paused = true)]
    async fn a3951_unknown_custom_byte_is_not_a_confirmed_ready_state() {
        let base = state_body(A3951_STATE);
        let unknown = state_with(&base, [2, 0, 1, 0x0B]);
        let exchanges = VecDeque::from(startup(&unknown));
        let handle = SessionRunner::start(Replay(exchanges), target());
        let view = tokio::time::timeout(Duration::from_secs(10), handle.confirmed_view())
            .await
            .expect("identity and state deadline")
            .expect("read-only view");
        assert_eq!(
            view.connection,
            ConnectionState::Unidentified(UnidentifiedState {
                model: Some(ModelDriver::A3951),
                reason: UnidentifiedReason::IncompatibleState,
            }),
            "raw 0x0B must not be decoded and published as custom level 10"
        );
        assert_eq!(
            handle
                .dispatch(SessionCommand::SetAmbientCustomNoiseCanceling(10))
                .err(),
            Some(DispatchError::ReadOnly)
        );
        handle.close().await.expect("close read-only link");
    }

    #[tokio::test(start_paused = true)]
    async fn a3951_unknown_custom_pre_read_does_not_confirm_ten_without_a_frame() {
        let base = state_body(A3951_STATE);
        let initial = state_with(&base, [2, 0, 1, 0]);
        let unknown = state_with(&base, [2, 0, 1, 0x0B]);
        let exchanges = [startup(&initial), vec![state_reply(&unknown)]]
            .into_iter()
            .flatten()
            .collect::<VecDeque<Exchange>>();
        let handle = SessionRunner::start(Replay(exchanges), target());
        ready(&handle).await;
        let result = tokio::time::timeout(
            Duration::from_secs(10),
            handle
                .dispatch(SessionCommand::SetAmbientCustomNoiseCanceling(10))
                .expect("queue the custom level")
                .wait(),
        )
        .await
        .expect("command deadline");
        assert_eq!(
            result,
            Err(CommandError::Session(SessionError::Timeout(
                IoStage::Receive
            ))),
            "0x0B pre-read must expire without confirming level 10 or sending a frame"
        );
        let _ = handle.close().await;
    }

    #[tokio::test(start_paused = true)]
    async fn a3951_ack_with_unknown_custom_read_back_does_not_confirm_ten() {
        let base = state_body(A3951_STATE);
        let initial = state_with(&base, [2, 0, 1, 0]);
        let unknown = state_with(&base, [2, 0, 1, 0x0B]);
        let exchanges = [
            startup(&initial),
            vec![
                state_reply(&initial),
                ack(&[2, 0, 1, 10]),
                state_reply(&unknown),
            ],
        ]
        .into_iter()
        .flatten()
        .collect::<VecDeque<Exchange>>();
        let handle = SessionRunner::start(Replay(exchanges), target());
        ready(&handle).await;
        let result = tokio::time::timeout(
            Duration::from_secs(10),
            handle
                .dispatch(SessionCommand::SetAmbientCustomNoiseCanceling(10))
                .expect("queue the custom level")
                .wait(),
        )
        .await
        .expect("command deadline");
        assert_eq!(
            result,
            Err(CommandError::Unconfirmed(SessionError::Timeout(
                IoStage::Receive
            ))),
            "ACK plus raw 0x0B read-back must not confirm level 10"
        );
        let _ = handle.close().await;
    }

    /// A fixed A3951 that acknowledges `06 81` but keeps reporting `state`.
    ///
    /// The session re-reads a read-back that does not match its expectation at
    /// `READ_BACK_INTERVAL` until the confirmation deadline. A fixed state
    /// models the device that acknowledges a stale/contradictory write forever.
    struct StillA3951 {
        state: Vec<u8>,
    }

    struct StillLink(StillTx, StillRx);

    struct StillTx {
        decoder: FrameDecoder,
        replies: mpsc::UnboundedSender<Bytes>,
        identity: Vec<u8>,
        ldac: Vec<u8>,
        state: Vec<u8>,
    }

    struct StillRx(mpsc::UnboundedReceiver<Bytes>);

    #[async_trait]
    impl TransportProvider for StillA3951 {
        async fn connect(
            &self,
            _target: &ConnectTarget,
        ) -> Result<Box<dyn TransportLink>, TransportError> {
            let (replies, incoming) = mpsc::unbounded_channel();
            Ok(Box::new(StillLink(
                StillTx {
                    decoder: FrameDecoder::default(),
                    replies,
                    identity: fixture_frame(A3951_IDENTITY).body.to_vec(),
                    ldac: fixture_frame(A3951_LDAC).body.to_vec(),
                    state: self.state.clone(),
                },
                StillRx(incoming),
            )))
        }
    }

    impl TransportLink for StillLink {
        fn split(self: Box<Self>) -> (Box<dyn LinkTx>, Box<dyn LinkRx>) {
            (Box::new(self.0), Box::new(self.1))
        }
    }

    #[async_trait]
    impl LinkTx for StillTx {
        async fn send(&mut self, request: Bytes) -> Result<(), TransportError> {
            self.decoder.push(&request);
            while let Some(frame) = self.decoder.next_frame().map_err(|_| TransportError::Io)? {
                if frame.direction != Direction::Outbound {
                    continue;
                }
                let reply = match frame.command {
                    IDENTITY_COMMAND if frame.body.is_empty() => {
                        Some(inbound(IDENTITY_COMMAND, &self.identity))
                    }
                    LDAC_STATE_COMMAND if frame.body.is_empty() => {
                        Some(inbound(LDAC_STATE_COMMAND, &self.ldac))
                    }
                    STATE_COMMAND if frame.body.is_empty() => {
                        Some(inbound(STATE_COMMAND, &self.state))
                    }
                    SOUND_MODE_COMMAND => Some(inbound(SOUND_MODE_COMMAND, &[])),
                    _ => None,
                };
                if let Some(reply) = reply {
                    self.replies
                        .send(reply)
                        .map_err(|_| TransportError::Closed)?;
                }
            }
            Ok(())
        }

        async fn close(&mut self) {}
    }

    #[async_trait]
    impl LinkRx for StillRx {
        async fn recv(&mut self) -> Result<Bytes, TransportError> {
            self.0.recv().await.ok_or(TransportError::Closed)
        }
    }

    struct FailingReplay {
        exchanges: VecDeque<Exchange>,
        failure: TransportError,
    }

    struct FailingLink(FailingTx, FailingRx);

    struct FailingTx {
        exchanges: VecDeque<Exchange>,
        failure: TransportError,
        replies: mpsc::UnboundedSender<Result<Bytes, TransportError>>,
    }

    struct FailingRx(mpsc::UnboundedReceiver<Result<Bytes, TransportError>>);

    #[async_trait]
    impl TransportProvider for FailingReplay {
        async fn connect(
            &self,
            _target: &ConnectTarget,
        ) -> Result<Box<dyn TransportLink>, TransportError> {
            let (replies, incoming) = mpsc::unbounded_channel();
            Ok(Box::new(FailingLink(
                FailingTx {
                    exchanges: self.exchanges.clone(),
                    failure: self.failure,
                    replies,
                },
                FailingRx(incoming),
            )))
        }
    }

    impl TransportLink for FailingLink {
        fn split(self: Box<Self>) -> (Box<dyn LinkTx>, Box<dyn LinkRx>) {
            (Box::new(self.0), Box::new(self.1))
        }
    }

    #[async_trait]
    impl LinkTx for FailingTx {
        async fn send(&mut self, request: Bytes) -> Result<(), TransportError> {
            let (expected, reply) = self.exchanges.pop_front().expect("next request");
            assert_eq!(request, expected);
            if let Some(reply) = reply {
                self.replies
                    .send(Ok(reply))
                    .map_err(|_| TransportError::Closed)?;
            }
            if self.exchanges.is_empty() {
                self.replies
                    .send(Err(self.failure))
                    .map_err(|_| TransportError::Closed)?;
            }
            Ok(())
        }

        async fn close(&mut self) {}
    }

    #[async_trait]
    impl LinkRx for FailingRx {
        async fn recv(&mut self) -> Result<Bytes, TransportError> {
            match self.0.recv().await {
                Some(result) => result,
                None => Err(TransportError::Closed),
            }
        }
    }
}

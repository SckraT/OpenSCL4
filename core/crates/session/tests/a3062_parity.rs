//! Exercises the A3062 parity operations of the modular session.
//!
//! Every write is checked against the frame the legacy driver builds and a
//! read-back derived from the measured `core/data/a3062-state.bin`
//! capture. The peer list replay is the masked `0B 01` capture.

#![forbid(unsafe_code)]

#[cfg(test)]
#[path = "support/capture_replay.rs"]
mod capture_replay;

#[cfg(test)]
mod tests {
    use std::time::Duration;
    use std::{
        collections::VecDeque,
        sync::{Arc, Mutex},
    };

    use async_trait::async_trait;
    use bytes::Bytes;
    use openscl4_models::{
        A3062_BUTTON_CONFIGURATION, A3062_LDAC, AmbientSoundModeCycle, AutoPowerOff,
        AutoPowerOffSetting, ButtonAction, DUAL_CONNECTIONS_CONNECT_COMMAND,
        DUAL_CONNECTIONS_DISCONNECT_COMMAND, DUAL_CONNECTIONS_PEERS_COMMAND,
        DoublePressConfiguration, IDENTITY_COMMAND, LimitHighVolume, ModelDriver, STATE_COMMAND,
        VolumeLimitRefreshRate,
    };
    use openscl4_protocol::{Direction, encode_frame};
    use openscl4_session::{
        CommandError, CommandOutcome, ConnectionState, DeviceState, DispatchError, IoStage, PeerId,
        ReconnectPolicy, SessionCommand, SessionError, SessionEvent, SessionHandle, SessionRunner,
    };
    use openscl4_transport::{
        ConnectTarget, LinkRx, LinkTx, RedactedMac, TransportError, TransportLink,
        TransportProvider,
    };
    use openscl4_transport_mock::VirtualA3062;
    use tokio::sync::{broadcast::error::RecvError, mpsc, watch};

    use super::capture_replay::{Exchange, Replay};

    const STATE_FRAME: &[u8] = include_bytes!("../../../data/a3062-state.bin");
    const PEERS_FRAME: &[u8] = include_bytes!("../../../data/a3062-dual-connections.bin");
    /// The captured list with its first record only: the page a device reports
    /// after the second remembered peer was forgotten. Derived from
    /// `PEERS_FRAME` by keeping the first 40-byte record at its documented
    /// offsets and recalculating the frame checksum; the identifiers are the
    /// same synthetic placeholders as in the capture.
    const PEERS_AFTER_FORGET: &[u8] =
        include_bytes!("../../../data/a3062-dual-connections-after-forget.bin");

    const BUTTON_CONFIGURATION_COMMAND: [u8; 2] = [0x04, 0x81];
    const SOUND_MODE_CYCLE_COMMAND: [u8; 2] = [0x06, 0x82];
    const LIMIT_HIGH_VOLUME_COMMAND: [u8; 2] = [0x20, 0x82];
    const LIMIT_HIGH_VOLUME_REFRESH_RATE_COMMAND: [u8; 2] = [0x20, 0x81];
    const AUTO_POWER_OFF_COMMAND: [u8; 2] = [0x01, 0x86];
    const DUAL_CONNECTIONS_COMMAND: [u8; 2] = [0x0b, 0x84];
    const FORGET_COMMAND: [u8; 2] = [0x0b, 0x83];
    const LDAC_COMMAND: [u8; 2] = [0x01, 0xff];
    const LDAC_STATE_COMMAND: [u8; 2] = [0x01, 0x7f];
    const LOW_BATTERY_PROMPT_COMMAND: [u8; 2] = [0x10, 0x82];
    const DOLBY_AUDIO_COMMAND: [u8; 2] = [0x02, 0x86];
    const SIDE_TONE_COMMAND: [u8; 2] = [0x01, 0x84];
    const VOICE_PROMPT_COMMAND: [u8; 2] = [0x01, 0xae];

    /// The neutral addresses the capture carries in its two peer records. The
    /// outbound `0B 83` body for a position is the recorded address of that
    /// position, so the expected frames are fixed literals.
    const PEER_ADDRESSES: [[u8; 6]; 2] = [
        [0x02, 0x00, 0x00, 0x00, 0x00, 0x01],
        [0x02, 0x00, 0x00, 0x00, 0x00, 0x02],
    ];
    /// The captured names behind the two records; neither may be published.
    const PEER_NAMES: [&str; 2] = ["Desktop", "Phone model"];

    fn request(command: [u8; 2], body: &[u8]) -> Bytes {
        encode_frame(Direction::Outbound, command, body).expect("outbound frame")
    }

    fn reply(command: [u8; 2], body: &[u8]) -> Bytes {
        encode_frame(Direction::Inbound, command, body).expect("inbound frame")
    }

    fn frame_body(fixture: &[u8]) -> Bytes {
        let mut decoder = openscl4_protocol::FrameDecoder::default();
        decoder.push(fixture);
        let frame = decoder
            .next_frame()
            .expect("valid fixture")
            .expect("complete fixture");
        assert_eq!(frame.command, STATE_COMMAND);
        frame.body
    }

    /// The measured state with the double-press action byte replaced at its
    /// documented offset. `0x0F` is the explicit disabled marker; any other
    /// unrecognized byte is not a confirmed configuration.
    fn state_with_button_action(action: u8) -> Vec<u8> {
        let mut body = frame_body(STATE_FRAME).to_vec();
        body[A3062_BUTTON_CONFIGURATION] = action;
        body
    }

    fn start(exchanges: VecDeque<Exchange>) -> SessionHandle {
        SessionRunner::start(
            Replay(exchanges),
            ConnectTarget {
                service: None,
                mac: RedactedMac::from_octets([0; 6]),
            },
        )
    }

    /// Starts a session whose fixed requests are replayed and whose link then
    /// fails on the receive path with a terminal transport error.
    fn start_failing(exchanges: VecDeque<Exchange>, failure: TransportError) -> SessionHandle {
        SessionRunner::start(
            FailingReplay { exchanges, failure },
            ConnectTarget {
                service: None,
                mac: RedactedMac::from_octets([0; 6]),
            },
        )
    }

    async fn ready(handle: &SessionHandle) -> DeviceState {
        let view = handle
            .confirmed_view()
            .await
            .expect("confirmed A3062 state");
        let ConnectionState::Ready(state) = view.connection else {
            panic!("expected a confirmed A3062 state");
        };
        state
    }

    /// The published connection flags of the current peer list.
    fn peer_flags(handle: &SessionHandle) -> Option<Vec<bool>> {
        handle
            .dual_connections_peers()
            .map(|peers| peers.iter().map(|peer| peer.connected).collect())
    }

    /// The opaque identity of the peer at `slot` of the confirmed list.
    fn peer_id(handle: &SessionHandle, slot: usize) -> PeerId {
        handle
            .dual_connections_peers()
            .expect("the confirmed peer list")
            .get(slot)
            .expect("the requested position")
            .id
    }

    /// Builds the replay of the measured operations in one session.
    struct ReplayPlan {
        exchanges: VecDeque<Exchange>,
        body: Vec<u8>,
    }

    impl ReplayPlan {
        fn new() -> Self {
            Self::with_body(frame_body(STATE_FRAME).to_vec())
        }

        /// A replay whose initial state carries the given measured body.
        fn with_body(body: Vec<u8>) -> Self {
            let exchanges = VecDeque::from([
                (request(IDENTITY_COMMAND, &[]), None),
                (
                    request(STATE_COMMAND, &[]),
                    Some(reply(STATE_COMMAND, &body)),
                ),
                (
                    request(DUAL_CONNECTIONS_PEERS_COMMAND, &[]),
                    Some(Bytes::from_static(PEERS_FRAME)),
                ),
            ]);
            Self { exchanges, body }
        }

        fn state(&self) -> Exchange {
            (
                request(STATE_COMMAND, &[]),
                Some(reply(STATE_COMMAND, &self.body)),
            )
        }

        /// A write the legacy driver sends with an acknowledgement: a fresh
        /// state read, the write, its empty ack and the read-back.
        fn acknowledged(
            &mut self,
            command: [u8; 2],
            wire: &[u8],
            read_back: impl FnOnce(&mut [u8]),
        ) {
            self.exchanges.push_back(self.state());
            self.exchanges
                .push_back((request(command, wire), Some(reply(command, &[]))));
            read_back(&mut self.body);
            self.exchanges.push_back(self.state());
        }

        /// A flag the legacy driver sends without an acknowledgement: a fresh
        /// state read, the write and the read-back of the next state response.
        fn state_read(&mut self, command: [u8; 2], wire: &[u8], read_back: impl FnOnce(&mut [u8])) {
            self.exchanges.push_back(self.state());
            self.exchanges.push_back((request(command, wire), None));
            read_back(&mut self.body);
            self.exchanges.push_back(self.state());
        }

        /// The LDAC write, its dedicated `01 7F` confirmation and the snapshot.
        fn targeted(&mut self, wire: &[u8], read_back: impl FnOnce(&mut [u8])) {
            self.exchanges.push_back(self.state());
            self.exchanges
                .push_back((request(LDAC_COMMAND, wire), None));
            self.exchanges.push_back((
                request(LDAC_STATE_COMMAND, &[]),
                Some(reply(LDAC_STATE_COMMAND, &[1])),
            ));
            read_back(&mut self.body);
            self.exchanges.push_back(self.state());
        }

        /// The `0B 83` forget of the address at `position` and the fixed page a
        /// device reports after the removal. The shared capture stores the
        /// synthetic address of each position, so the request body is the
        /// recorded literal at that offset.
        fn forget(&mut self, position: usize) {
            self.exchanges.push_back((
                request(FORGET_COMMAND, &PEER_ADDRESSES[position]),
                Some(reply(FORGET_COMMAND, &[])),
            ));
            self.exchanges.push_back((
                request(DUAL_CONNECTIONS_PEERS_COMMAND, &[]),
                Some(Bytes::from_static(PEERS_AFTER_FORGET)),
            ));
        }
    }

    /// A replay whose receive path reports a terminal transport failure once
    /// every fixed request was accepted.
    ///
    /// The failure arrives like a real transport losing the link under an
    /// active operation: the last expected frame is handed over, then the next
    /// receive ends the connection.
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
            self.0.recv().await.unwrap_or(Err(TransportError::Closed))
        }
    }

    /// A replay that delays the answer to its last request by a fixed span.
    ///
    /// A delayed answer reproduces a stale confirmation read that settles
    /// just before the action's confirmation deadline: the session must clamp
    /// the next poll pause to the deadline instead of letting the deadline
    /// slip by another poll interval.
    struct DelayedReplay {
        exchanges: VecDeque<Exchange>,
        delay: Duration,
    }

    struct DelayedLink(DelayedTx, DelayedRx);

    struct DelayedTx {
        exchanges: VecDeque<Exchange>,
        delay: Duration,
        replies: mpsc::UnboundedSender<Bytes>,
    }

    struct DelayedRx(mpsc::UnboundedReceiver<Bytes>);

    #[async_trait]
    impl TransportProvider for DelayedReplay {
        async fn connect(
            &self,
            _target: &ConnectTarget,
        ) -> Result<Box<dyn TransportLink>, TransportError> {
            let (replies, incoming) = mpsc::unbounded_channel();
            Ok(Box::new(DelayedLink(
                DelayedTx {
                    exchanges: self.exchanges.clone(),
                    delay: self.delay,
                    replies,
                },
                DelayedRx(incoming),
            )))
        }
    }

    impl TransportLink for DelayedLink {
        fn split(self: Box<Self>) -> (Box<dyn LinkTx>, Box<dyn LinkRx>) {
            (Box::new(self.0), Box::new(self.1))
        }
    }

    #[async_trait]
    impl LinkTx for DelayedTx {
        async fn send(&mut self, request: Bytes) -> Result<(), TransportError> {
            let (expected, reply) = self.exchanges.pop_front().expect("next request");
            assert_eq!(request, expected);
            if self.exchanges.is_empty() {
                tokio::time::sleep(self.delay).await;
            }
            if let Some(reply) = reply {
                self.replies
                    .send(reply)
                    .map_err(|_| TransportError::Closed)?;
            }
            Ok(())
        }

        async fn close(&mut self) {
            assert!(self.exchanges.is_empty(), "every captured exchange ran");
        }
    }

    #[async_trait]
    impl LinkRx for DelayedRx {
        async fn recv(&mut self) -> Result<Bytes, TransportError> {
            self.0.recv().await.ok_or(TransportError::Closed)
        }
    }

    #[tokio::test(start_paused = true)]
    async fn reads_the_masked_multipoint_peer_capture() {
        let plan = ReplayPlan::new();
        let handle = start(plan.exchanges);
        let view = handle.confirmed_view().await.expect("confirmed state");
        let ConnectionState::Ready(state) = view.connection else {
            panic!("expected the confirmed A3062 state");
        };
        assert_eq!(state.model, ModelDriver::A3062);
        assert_eq!(
            view.peers
                .as_ref()
                .map(|peers| peers.iter().map(|peer| peer.connected).collect::<Vec<_>>()),
            Some(vec![true, false])
        );
        handle.close().await.expect("release the link");
    }

    #[tokio::test(start_paused = true)]
    async fn does_not_expose_peer_addresses_or_names_on_the_session_boundary() {
        let plan = ReplayPlan::new();
        let handle = start(plan.exchanges);
        let view = handle.confirmed_view().await.expect("confirmed state");

        // The capture lists the connected desktop first and the remembered
        // phone second. The published entry carries the connection flag and an
        // opaque identity, not the captured address or name.
        assert_eq!(
            view.peers
                .as_ref()
                .map(|peers| peers.iter().map(|peer| peer.connected).collect::<Vec<_>>()),
            Some(vec![true, false])
        );
        let peers = view.peers.as_deref().expect("peer list");
        assert!(peers[0].connected);
        assert!(!peers[1].connected);
        assert_ne!(peers[0].id, peers[1].id);

        // The identity prints no address bytes and cannot be read as one.
        assert_eq!(format!("{:?}", peers[0].id), "<redacted-peer-id>");

        // The Debug form is the only representation of the snapshot outside
        // the typed accessors. It carries the connection flags and the redacted
        // identities and nothing else: the captured names and the six address
        // bytes never reach it.
        let debug = format!("{:?}", view.peers);
        assert_eq!(
            debug,
            "Some([DualConnectionsPeer { id: <redacted-peer-id>, connected: true }, DualConnectionsPeer { id: <redacted-peer-id>, connected: false }])"
        );
        assert!(!debug.contains("Desktop"));
        assert!(!debug.contains("Phone model"));
        assert!(!debug.to_ascii_lowercase().contains("mac"));
        let whole_view = format!("{view:?}");
        assert!(!whole_view.contains("Desktop"));
        assert!(!whole_view.contains("Phone model"));
        assert!(!whole_view.to_ascii_lowercase().contains("mac"));

        handle.close().await.expect("release the link");
    }

    #[tokio::test(start_paused = true)]
    async fn does_not_confirm_disabling_the_button_from_an_unknown_read_back() {
        let mut plan = ReplayPlan::with_body(state_with_button_action(7));
        plan.exchanges.push_back(plan.state());
        plan.exchanges.push_back((
            request(BUTTON_CONFIGURATION_COMMAND, &[0, 0, 0x0f]),
            Some(reply(BUTTON_CONFIGURATION_COMMAND, &[])),
        ));
        // The unknown action byte never confirms the disable. The session keeps
        // reading back until its deadline, so replay the same fixed snapshot.
        let unknown = state_with_button_action(0xfe);
        for _ in 0..15 {
            plan.exchanges.push_back((
                request(STATE_COMMAND, &[]),
                Some(reply(STATE_COMMAND, &unknown)),
            ));
        }

        let handle = start(plan.exchanges);
        ready(&handle).await;
        let completion = handle
            .dispatch(SessionCommand::SetButtonDoublePress(None))
            .expect("queue the button disable")
            .wait()
            .await;
        assert_eq!(
            completion,
            Err(CommandError::ButtonConfigurationMismatch {
                requested: None,
                observed: None,
            })
        );
        handle.close().await.expect("release the link");
    }

    #[tokio::test(start_paused = true)]
    async fn disables_and_re_enables_the_button_from_the_explicit_markers() {
        let mut plan = ReplayPlan::with_body(state_with_button_action(7));
        plan.acknowledged(BUTTON_CONFIGURATION_COMMAND, &[0, 0, 0x0f], |body| {
            body[A3062_BUTTON_CONFIGURATION] = 0x0f;
        });
        plan.acknowledged(BUTTON_CONFIGURATION_COMMAND, &[0, 0, 7], |body| {
            body[A3062_BUTTON_CONFIGURATION] = 7;
        });
        let handle = start(plan.exchanges);
        ready(&handle).await;

        let disabled = apply(&handle, SessionCommand::SetButtonDoublePress(None)).await;
        assert_eq!(
            disabled.settings.button_double_press,
            Some(DoublePressConfiguration::Disabled)
        );

        // The explicit disabled marker is a confirmed setting, so the button
        // can be configured again after it was disabled.
        let enabled = apply(
            &handle,
            SessionCommand::SetButtonDoublePress(Some(ButtonAction::BassUp)),
        )
        .await;
        assert_eq!(
            enabled.settings.button_double_press,
            Some(DoublePressConfiguration::Action(ButtonAction::BassUp))
        );
        handle.close().await.expect("release the link");
    }

    #[tokio::test(start_paused = true)]
    async fn rejects_a_button_write_when_the_current_action_is_unknown() {
        let mut plan = ReplayPlan::with_body(state_with_button_action(0xfe));
        // The fresh state read before the write is the only exchange: an
        // unknown current configuration is rejected before transmission.
        plan.exchanges.push_back(plan.state());
        let handle = start(plan.exchanges);
        ready(&handle).await;

        let rejected = handle
            .dispatch(SessionCommand::SetButtonDoublePress(None))
            .expect("queue the button disable")
            .wait()
            .await;
        assert_eq!(
            rejected,
            Err(CommandError::Model(
                openscl4_models::ModelError::InvalidButtonConfigurationWrite
            ))
        );
        handle.close().await.expect("release the link");
    }

    #[tokio::test(start_paused = true)]
    async fn confirms_ldac_after_a_contradicting_snapshot_is_reread() {
        let mut plan = ReplayPlan::new();
        plan.exchanges.push_back(plan.state());
        plan.exchanges
            .push_back((request(LDAC_COMMAND, &[1]), None));
        plan.exchanges.push_back((
            request(LDAC_STATE_COMMAND, &[]),
            Some(reply(LDAC_STATE_COMMAND, &[1])),
        ));
        // The first snapshot after the dedicated `01 7F` confirmation still
        // reports LDAC off, so it must not become an `Applied` snapshot.
        let mut contradictory = plan.body.clone();
        contradictory[A3062_LDAC] = 0;
        plan.exchanges.push_back((
            request(STATE_COMMAND, &[]),
            Some(reply(STATE_COMMAND, &contradictory)),
        ));
        // A fresh read of the same offset reports the confirmed flag.
        let mut confirmed = plan.body.clone();
        confirmed[A3062_LDAC] = 1;
        plan.exchanges.push_back((
            request(STATE_COMMAND, &[]),
            Some(reply(STATE_COMMAND, &confirmed)),
        ));

        let handle = start(plan.exchanges);
        ready(&handle).await;
        let state = apply(&handle, SessionCommand::SetLdac(true)).await;
        assert_eq!(state.settings.ldac, Some(true));
        handle.close().await.expect("release the link");
    }

    #[tokio::test(start_paused = true)]
    async fn confirms_every_legacy_a3062_setting_from_capture_derived_read_back() {
        let mut plan = ReplayPlan::new();
        plan.acknowledged(BUTTON_CONFIGURATION_COMMAND, &[0, 0, 7], |body| {
            body[67] = 7;
        });
        plan.acknowledged(SOUND_MODE_CYCLE_COMMAND, &[0x05], |body| body[68] = 0x05);
        plan.acknowledged(LIMIT_HIGH_VOLUME_COMMAND, &[1, 80], |body| {
            body[82..84].copy_from_slice(&[1, 80]);
        });
        plan.acknowledged(LIMIT_HIGH_VOLUME_REFRESH_RATE_COMMAND, &[2], |body| {
            body[84] = 2;
        });
        plan.acknowledged(AUTO_POWER_OFF_COMMAND, &[1, 2], |body| {
            body[80..82].copy_from_slice(&[1, 2]);
        });
        plan.acknowledged(AUTO_POWER_OFF_COMMAND, &[0, 2], |body| {
            body[80..82].copy_from_slice(&[0, 2]);
        });
        plan.acknowledged(DUAL_CONNECTIONS_COMMAND, &[0], |body| body[79] = 0);
        plan.targeted(&[1], |body| body[78] = 1);
        plan.state_read(LOW_BATTERY_PROMPT_COMMAND, &[0], |body| body[76] = 0);
        plan.state_read(DOLBY_AUDIO_COMMAND, &[1], |body| body[77] = 1);
        plan.state_read(SIDE_TONE_COMMAND, &[0], |body| body[85] = 0);
        plan.state_read(VOICE_PROMPT_COMMAND, &[0], |body| body[86] = 0);

        let handle = start(plan.exchanges);
        ready(&handle).await;

        let state = apply(
            &handle,
            SessionCommand::SetButtonDoublePress(Some(ButtonAction::BassUp)),
        )
        .await;
        assert_eq!(
            state.settings.button_double_press,
            Some(DoublePressConfiguration::Action(ButtonAction::BassUp))
        );

        let state = apply(
            &handle,
            SessionCommand::SetAmbientSoundModeCycle(AmbientSoundModeCycle {
                noise_canceling: true,
                transparency: false,
                normal: true,
            }),
        )
        .await;
        assert_eq!(
            state.settings.ambient_sound_mode_cycle,
            Some(AmbientSoundModeCycle {
                noise_canceling: true,
                transparency: false,
                normal: true,
            })
        );

        let state = apply(
            &handle,
            SessionCommand::SetLimitHighVolume {
                enabled: true,
                db_limit: 80,
            },
        )
        .await;
        assert_eq!(
            state.settings.limit_high_volume,
            Some(LimitHighVolume {
                enabled: true,
                db_limit: 80,
                refresh_rate: VolumeLimitRefreshRate::RealTime,
            })
        );

        let state = apply(
            &handle,
            SessionCommand::SetLimitHighVolumeRefreshRate(VolumeLimitRefreshRate::OneMinute),
        )
        .await;
        assert_eq!(
            state.settings.limit_high_volume,
            Some(LimitHighVolume {
                enabled: true,
                db_limit: 80,
                refresh_rate: VolumeLimitRefreshRate::OneMinute,
            })
        );

        let state = apply(
            &handle,
            SessionCommand::SetAutoPowerOff(AutoPowerOffSetting::Enabled(2)),
        )
        .await;
        assert_eq!(
            state.auto_power_off,
            Some(AutoPowerOff {
                enabled: true,
                duration: 2,
            })
        );

        let state = apply(
            &handle,
            SessionCommand::SetAutoPowerOff(AutoPowerOffSetting::Disabled),
        )
        .await;
        assert_eq!(
            state.auto_power_off,
            Some(AutoPowerOff {
                enabled: false,
                duration: 2,
            })
        );

        let state = apply(&handle, SessionCommand::SetDualConnections(false)).await;
        assert_eq!(state.settings.dual_connections, Some(false));

        let state = apply(&handle, SessionCommand::SetLdac(true)).await;
        assert_eq!(state.settings.ldac, Some(true));

        let state = apply(&handle, SessionCommand::SetLowBatteryPrompt(false)).await;
        assert_eq!(state.settings.low_battery_prompt, Some(false));

        let state = apply(&handle, SessionCommand::SetDolbyAudio(true)).await;
        assert_eq!(state.settings.dolby_audio, Some(true));

        let state = apply(&handle, SessionCommand::SetSideTone(false)).await;
        assert_eq!(state.side_tone, Some(false));

        let state = apply(&handle, SessionCommand::SetVoicePrompt(false)).await;
        assert_eq!(state.settings.voice_prompt, Some(false));

        handle.close().await.expect("release the link");
    }

    #[tokio::test(start_paused = true)]
    async fn rejects_unrepresentable_values_without_a_write() {
        let mut plan = ReplayPlan::new();
        // A rejected value is checked against a fresh state read before the
        // write, so only that read is replayed.
        plan.exchanges.push_back(plan.state());
        let handle = start(plan.exchanges);
        ready(&handle).await;

        let rejected = handle
            .dispatch(SessionCommand::SetLimitHighVolume {
                enabled: true,
                db_limit: 76,
            })
            .expect("queue the limiter write")
            .wait()
            .await;
        assert_eq!(
            rejected,
            Err(CommandError::Model(
                openscl4_models::ModelError::InvalidLimitHighVolumeWrite
            ))
        );
        handle.close().await.expect("release the link");
    }

    /// An opaque identity of a peer this session never confirmed.
    fn unlisted_peer_id() -> PeerId {
        let page = openscl4_models::decode_dual_connections_page(&[
            1, 1, 0x28, 1, 0x02, 0x00, 0x00, 0x00, 0x00, 0x09,
        ])
        .expect("a synthetic page with an unlisted peer");
        page.peers()[0].id
    }

    /// Builds an inbound `0B 01` page serving the documented placeholder
    /// records in the given order: `(slot, connected)` pairs.
    ///
    /// The record layout and the synthetic addresses come from the masked
    /// `a3062-dual-connections` capture: one `0x28`-length record per peer,
    /// a flag byte, the six recorded address bytes of that peer and a 32-byte
    /// name field. The first two slots keep the captured names and addresses;
    /// the third slot, which the capture does not hold, uses the same
    /// documented placeholder pattern. The value is a fixed literal of the
    /// test, built independently of any frame the session sends, so the tests
    /// can serve the same identities at different positions.
    fn single_peer_page(records: &[(usize, bool)]) -> Bytes {
        const NAMES: [&str; 3] = ["Desktop", "Phone model", "Tablet"];
        const ADDRESSES: [[u8; 6]; 3] = [
            PEER_ADDRESSES[0],
            PEER_ADDRESSES[1],
            [0x02, 0x00, 0x00, 0x00, 0x00, 0x03],
        ];
        let mut body = vec![1, 1];
        for (slot, flag) in records {
            let start = body.len();
            body.push(0x28);
            body.push(u8::from(*flag));
            body.extend_from_slice(&ADDRESSES[*slot]);
            body.extend(NAMES[*slot].as_bytes());
            body.resize(start + 40, 0);
        }
        reply(DUAL_CONNECTIONS_PEERS_COMMAND, &body)
    }

    /// Builds an inbound `0B 01` page reporting the given connection flags in
    /// the captured record order.
    fn peers_reply(connected: &[bool]) -> Bytes {
        let records = connected.iter().copied().enumerate().collect::<Vec<_>>();
        single_peer_page(&records)
    }

    #[tokio::test(start_paused = true)]
    async fn forgets_the_peer_with_the_confirmed_identity_after_rereading_the_list() {
        let mut plan = ReplayPlan::new();
        plan.forget(1);
        let handle = start(plan.exchanges);
        ready(&handle).await;
        let second = peer_id(&handle, 1);

        let applied = apply(&handle, SessionCommand::ForgetPeer { id: second }).await;
        assert_eq!(applied.settings.dual_connections, Some(true));
        assert_eq!(
            peer_flags(&handle),
            Some(vec![true]),
            "the fresh list, not the acknowledgement, confirms the removal"
        );
        let view = handle.confirmed_view().await.expect("confirmed state");
        assert_peer_identifiers_absent(&format!("{view:?}"));
        handle.close().await.expect("release the link");
    }

    #[tokio::test(start_paused = true)]
    async fn forget_keeps_the_expected_neighbour_even_when_a_new_source_appears() {
        let mut plan = ReplayPlan::new();
        plan.exchanges.push_back((
            request(FORGET_COMMAND, &PEER_ADDRESSES[1]),
            Some(reply(FORGET_COMMAND, &[])),
        ));
        plan.exchanges.push_back((
            request(DUAL_CONNECTIONS_PEERS_COMMAND, &[]),
            Some(single_peer_page(&[(2, true), (0, false)])),
        ));
        let handle = start(plan.exchanges);
        ready(&handle).await;
        let neighbour = peer_id(&handle, 0);
        let removed = peer_id(&handle, 1);
        apply(&handle, SessionCommand::ForgetPeer { id: removed }).await;
        assert_eq!(peer_flags(&handle), Some(vec![true, false]));
        assert_eq!(peer_id(&handle, 1), neighbour);
        assert_ne!(peer_id(&handle, 0), removed);
        handle.close().await.expect("release the link");
    }

    #[tokio::test(start_paused = true)]
    async fn forget_is_confirmed_from_the_list_when_the_device_does_not_acknowledge() {
        let mut plan = ReplayPlan::new();
        // The legacy wait matches the command, so a missing response only waits
        // out the deadline. The list re-read still confirms the removal.
        plan.exchanges
            .push_back((request(FORGET_COMMAND, &PEER_ADDRESSES[1]), None));
        plan.exchanges.push_back((
            request(DUAL_CONNECTIONS_PEERS_COMMAND, &[]),
            Some(Bytes::from_static(PEERS_AFTER_FORGET)),
        ));
        let handle = start(plan.exchanges);
        ready(&handle).await;
        let second = peer_id(&handle, 1);

        let applied = apply(&handle, SessionCommand::ForgetPeer { id: second }).await;
        assert_eq!(applied.settings.dual_connections, Some(true));
        assert_eq!(peer_flags(&handle), Some(vec![true]));
        handle.close().await.expect("release the link");
    }

    #[tokio::test(start_paused = true)]
    async fn forget_reports_a_mismatch_when_the_peer_is_still_listed() {
        let mut plan = ReplayPlan::new();
        plan.exchanges.push_back((
            request(FORGET_COMMAND, &PEER_ADDRESSES[1]),
            Some(reply(FORGET_COMMAND, &[])),
        ));
        // The device acknowledges but keeps both remembered peers.
        plan.exchanges.push_back((
            request(DUAL_CONNECTIONS_PEERS_COMMAND, &[]),
            Some(Bytes::from_static(PEERS_FRAME)),
        ));
        let handle = start(plan.exchanges);
        ready(&handle).await;
        let second = peer_id(&handle, 1);

        let result = handle
            .dispatch(SessionCommand::ForgetPeer { id: second })
            .expect("queue the forget")
            .wait()
            .await;
        assert_eq!(
            result,
            Err(CommandError::PeerListMismatch {
                position: 1,
                expected: 1,
                observed: 2,
            })
        );
        assert_eq!(
            peer_flags(&handle),
            Some(vec![true, false]),
            "the device's own re-read list stays the source of truth"
        );
        handle.close().await.expect("release the link");
    }

    #[tokio::test(start_paused = true)]
    async fn forget_is_unconfirmed_when_the_list_cannot_be_reread() {
        let mut plan = ReplayPlan::new();
        plan.exchanges
            .push_back((request(FORGET_COMMAND, &PEER_ADDRESSES[1]), None));
        // The re-read gets no page at all; the shared deadline expires.
        plan.exchanges
            .push_back((request(DUAL_CONNECTIONS_PEERS_COMMAND, &[]), None));
        let handle = start(plan.exchanges);
        ready(&handle).await;
        let second = peer_id(&handle, 1);

        let result = handle
            .dispatch(SessionCommand::ForgetPeer { id: second })
            .expect("queue the forget")
            .wait()
            .await;
        assert_eq!(
            result,
            Err(CommandError::Unconfirmed(
                openscl4_session::SessionError::Timeout(openscl4_session::IoStage::Receive)
            ))
        );
        let view = handle.confirmed_view().await.expect("confirmed state");
        assert_eq!(view.peers, None, "no partial list is published");
        handle.close().await.expect("release the link");
    }

    #[tokio::test(start_paused = true)]
    async fn a_sent_forget_stays_unconfirmed_when_the_transport_fails_terminally() {
        let body = frame_body(STATE_FRAME).to_vec();
        let transport = TransportError::Io;
        let failure = SessionError::Transport {
            stage: IoStage::Receive,
            error: transport,
        };
        let handle = start_failing(
            VecDeque::from([
                (request(IDENTITY_COMMAND, &[]), None),
                (
                    request(STATE_COMMAND, &[]),
                    Some(reply(STATE_COMMAND, &body)),
                ),
                (
                    request(DUAL_CONNECTIONS_PEERS_COMMAND, &[]),
                    Some(Bytes::from_static(PEERS_FRAME)),
                ),
                // The forget frame reaches the transport, then the link fails
                // before the device acknowledges it.
                (request(FORGET_COMMAND, &PEER_ADDRESSES[1]), None),
            ]),
            transport,
        );
        ready(&handle).await;
        let second = peer_id(&handle, 1);

        let result = handle
            .dispatch(SessionCommand::ForgetPeer { id: second })
            .expect("queue the forget")
            .wait()
            .await;
        // The removal may have applied before the link died, so the terminal
        // failure keeps that uncertainty instead of replacing it with the plain
        // session error.
        assert_eq!(result, Err(CommandError::Unconfirmed(failure)));
        assert_eq!(handle.confirmed_view().await, Err(failure));
    }

    #[tokio::test(start_paused = true)]
    async fn a_forget_that_never_reached_the_transport_is_not_unconfirmed_on_terminal_failure() {
        let body = frame_body(STATE_FRAME).to_vec();
        let transport = TransportError::Io;
        let failure = SessionError::Transport {
            stage: IoStage::Receive,
            error: transport,
        };
        let handle = start_failing(
            VecDeque::from([
                (request(IDENTITY_COMMAND, &[]), None),
                (
                    request(STATE_COMMAND, &[]),
                    Some(reply(STATE_COMMAND, &body)),
                ),
                (
                    request(DUAL_CONNECTIONS_PEERS_COMMAND, &[]),
                    Some(Bytes::from_static(PEERS_FRAME)),
                ),
                // The write's fresh state read and the write itself; the link
                // fails before the write is acknowledged, so the queued forget
                // never runs.
                (
                    request(STATE_COMMAND, &[]),
                    Some(reply(STATE_COMMAND, &body)),
                ),
                (request(AUTO_POWER_OFF_COMMAND, &[1, 2]), None),
            ]),
            transport,
        );
        ready(&handle).await;
        let second = peer_id(&handle, 1);

        // Both commands are accepted before the session runs them: the write
        // starts and the forget stays queued behind it.
        let write = handle
            .dispatch(SessionCommand::SetAutoPowerOff(
                AutoPowerOffSetting::Enabled(2),
            ))
            .expect("queue the auto power off write");
        let forget = handle
            .dispatch(SessionCommand::ForgetPeer { id: second })
            .expect("queue the forget");

        // The write reached the transport, so its result carries the same
        // uncertainty.
        assert_eq!(write.wait().await, Err(CommandError::Unconfirmed(failure)));
        assert_eq!(
            forget.wait().await,
            Err(CommandError::Session(failure)),
            "a forget that never reached the transport is an ordinary error"
        );
        assert_eq!(handle.confirmed_view().await, Err(failure));
    }

    #[tokio::test(start_paused = true)]
    async fn a_peer_action_interrupted_before_its_frame_is_disconnected() {
        let InterruptedPeerSession {
            handle,
            attempted,
            forwarded,
        } = start_interrupted_peer(
            PeerFaultStage::BeforeTransmission,
            ReconnectPolicy::External,
        );
        ready(&handle).await;
        let second = peer_id(&handle, 1);

        let result = handle
            .dispatch(SessionCommand::ForgetPeer { id: second })
            .expect("queue the forget")
            .wait()
            .await;
        assert_eq!(result, Err(CommandError::Disconnected));
        assert_eq!(
            *attempted.lock().expect("attempted frames"),
            vec![FORGET_COMMAND],
            "the peer frame was attempted once"
        );
        assert!(
            forwarded.lock().expect("forwarded frames").is_empty(),
            "the peer frame never reached the device"
        );
        assert_eq!(
            handle.confirmed_view().await,
            Err(SessionError::Transport {
                stage: IoStage::Send,
                error: TransportError::Disconnected,
            })
        );
        tokio::time::sleep(Duration::from_secs(2)).await;
        assert_eq!(attempted.lock().expect("attempted frames").len(), 1);
    }

    #[tokio::test(start_paused = true)]
    async fn a_peer_action_eof_after_its_frame_is_disconnected() {
        let InterruptedPeerSession {
            handle,
            attempted,
            forwarded,
        } = start_interrupted_peer(PeerFaultStage::AfterTransmission, ReconnectPolicy::External);
        ready(&handle).await;
        let second = peer_id(&handle, 1);

        let result = handle
            .dispatch(SessionCommand::ForgetPeer { id: second })
            .expect("queue the forget")
            .wait()
            .await;
        assert_eq!(result, Err(CommandError::Disconnected));
        assert_eq!(
            *attempted.lock().expect("attempted frames"),
            vec![FORGET_COMMAND]
        );
        assert_eq!(
            *forwarded.lock().expect("forwarded frames"),
            vec![FORGET_COMMAND],
            "the peer frame reached the device once, then EOF arrived before its acknowledgement"
        );
        assert_eq!(
            handle.confirmed_view().await,
            Err(SessionError::Transport {
                stage: IoStage::Receive,
                error: TransportError::Disconnected,
            })
        );
        tokio::time::sleep(Duration::from_secs(2)).await;
        assert_eq!(attempted.lock().expect("attempted frames").len(), 1);
    }

    #[tokio::test(start_paused = true)]
    async fn recovery_after_a_sent_forget_accepts_new_reads_without_resending_the_write() {
        let InterruptedPeerSession {
            handle,
            attempted,
            forwarded,
        } = start_interrupted_peer(PeerFaultStage::AfterTransmission, ReconnectPolicy::Internal);
        let old = handle
            .confirmed_view()
            .await
            .expect("first link")
            .generation;
        let mut events = handle.events();
        let pending = handle
            .dispatch_in_generation(
                SessionCommand::ForgetPeer {
                    id: peer_id(&handle, 1),
                },
                old,
            )
            .expect("queue the forget");
        let forget_id = pending.id();
        assert_eq!(pending.wait().await, Err(CommandError::Disconnected));

        let current = handle
            .confirmed_view()
            .await
            .expect("recovered link")
            .generation;
        assert!(current > old);
        assert_eq!(
            handle
                .dispatch_in_generation(SessionCommand::RefreshPeers, old)
                .err(),
            Some(DispatchError::NotReady)
        );
        apply(&handle, SessionCommand::RefreshPeers).await;
        assert_eq!(peer_flags(&handle), Some(vec![true, false]));
        assert_eq!(
            *attempted.lock().expect("attempted frames"),
            vec![FORGET_COMMAND]
        );
        assert_eq!(
            *forwarded.lock().expect("forwarded frames"),
            vec![FORGET_COMMAND]
        );
        handle.close().await.expect("release the link");

        // A subscriber must see exactly one completion, even across recovery and shutdown.
        let mut completions = Vec::new();
        loop {
            match events.recv().await {
                Ok(SessionEvent::CommandCompleted { id, result }) if id == forget_id => {
                    completions.push(result);
                }
                Ok(_) => {}
                Err(RecvError::Closed) => break,
                Err(RecvError::Lagged(count)) => panic!("missed {count} session events"),
            }
        }
        assert_eq!(completions, [Err(CommandError::Disconnected)]);
    }

    #[derive(Clone, Copy)]
    enum PeerFaultStage {
        BeforeTransmission,
        AfterTransmission,
    }

    struct InterruptedPeerSession {
        handle: SessionHandle,
        attempted: Arc<Mutex<Vec<[u8; 2]>>>,
        forwarded: Arc<Mutex<Vec<[u8; 2]>>>,
    }

    fn start_interrupted_peer(
        stage: PeerFaultStage,
        policy: ReconnectPolicy,
    ) -> InterruptedPeerSession {
        let attempted = Arc::new(Mutex::new(Vec::new()));
        let forwarded = Arc::new(Mutex::new(Vec::new()));
        let handle = SessionRunner::start_with_policy(
            InterruptedPeerProvider {
                command: FORGET_COMMAND,
                stage,
                attempted: Arc::clone(&attempted),
                forwarded: Arc::clone(&forwarded),
            },
            ConnectTarget {
                service: None,
                mac: RedactedMac::from_octets([0; 6]),
            },
            policy,
        );
        InterruptedPeerSession {
            handle,
            attempted,
            forwarded,
        }
    }

    struct InterruptedPeerProvider {
        command: [u8; 2],
        stage: PeerFaultStage,
        attempted: Arc<Mutex<Vec<[u8; 2]>>>,
        forwarded: Arc<Mutex<Vec<[u8; 2]>>>,
    }

    #[async_trait]
    impl TransportProvider for InterruptedPeerProvider {
        async fn connect(
            &self,
            target: &ConnectTarget,
        ) -> Result<Box<dyn TransportLink>, TransportError> {
            let (tx, rx) = VirtualA3062.connect(target).await?.split();
            let (tripped, trip) = watch::channel(false);
            Ok(Box::new(InterruptedPeerLink {
                tx: InterruptedPeerTx {
                    inner: tx,
                    command: self.command,
                    stage: self.stage,
                    attempted: Arc::clone(&self.attempted),
                    forwarded: Arc::clone(&self.forwarded),
                    tripped,
                },
                rx: InterruptedPeerRx { inner: rx, trip },
            }))
        }
    }

    struct InterruptedPeerLink {
        tx: InterruptedPeerTx,
        rx: InterruptedPeerRx,
    }

    impl TransportLink for InterruptedPeerLink {
        fn split(self: Box<Self>) -> (Box<dyn LinkTx>, Box<dyn LinkRx>) {
            (Box::new(self.tx), Box::new(self.rx))
        }
    }

    struct InterruptedPeerTx {
        inner: Box<dyn LinkTx>,
        command: [u8; 2],
        stage: PeerFaultStage,
        attempted: Arc<Mutex<Vec<[u8; 2]>>>,
        forwarded: Arc<Mutex<Vec<[u8; 2]>>>,
        tripped: watch::Sender<bool>,
    }

    #[async_trait]
    impl LinkTx for InterruptedPeerTx {
        async fn send(&mut self, data: Bytes) -> Result<(), TransportError> {
            let command: [u8; 2] = data
                .get(5..7)
                .and_then(|bytes| bytes.try_into().ok())
                .expect("outbound command");
            if command != self.command {
                return self.inner.send(data).await;
            }
            self.attempted
                .lock()
                .expect("attempted frames")
                .push(command);
            if matches!(self.stage, PeerFaultStage::BeforeTransmission) {
                self.tripped.send_replace(true);
                return Err(TransportError::Disconnected);
            }
            let result = self.inner.send(data).await;
            result?;
            self.forwarded
                .lock()
                .expect("forwarded frames")
                .push(command);
            self.tripped.send_replace(true);
            Ok(())
        }

        async fn close(&mut self) {
            self.inner.close().await;
        }
    }

    struct InterruptedPeerRx {
        inner: Box<dyn LinkRx>,
        trip: watch::Receiver<bool>,
    }

    #[async_trait]
    impl LinkRx for InterruptedPeerRx {
        async fn recv(&mut self) -> Result<Bytes, TransportError> {
            tokio::select! {
                biased;
                _ = self.trip.wait_for(|tripped| *tripped) => Err(TransportError::Disconnected),
                result = self.inner.recv() => result,
            }
        }
    }

    #[tokio::test(start_paused = true)]
    async fn forget_with_an_unlisted_peer_id_is_rejected_before_a_frame() {
        let plan = ReplayPlan::new();
        let handle = start(plan.exchanges);
        ready(&handle).await;

        let rejected = handle
            .dispatch(SessionCommand::ForgetPeer {
                id: unlisted_peer_id(),
            })
            .err();
        assert_eq!(rejected, Some(DispatchError::PeerNotFound));
        handle.close().await.expect("release the link");
    }

    #[tokio::test(start_paused = true)]
    async fn connect_sends_the_legacy_frame_and_confirms_from_a_fresh_list() {
        let mut plan = ReplayPlan::new();
        // The action settles its decision on a fresh list, not on the snapshot
        // from the session start: the pre-read shows the second peer still
        // disconnected, so the frame goes out.
        plan.exchanges.push_back((
            request(DUAL_CONNECTIONS_PEERS_COMMAND, &[]),
            Some(peers_reply(&[true, false])),
        ));
        plan.exchanges.push_back((
            request(DUAL_CONNECTIONS_CONNECT_COMMAND, &PEER_ADDRESSES[1]),
            None,
        ));
        plan.exchanges.push_back((
            request(DUAL_CONNECTIONS_PEERS_COMMAND, &[]),
            Some(peers_reply(&[true, true])),
        ));
        let handle = start(plan.exchanges);
        ready(&handle).await;
        let second = peer_id(&handle, 1);
        assert_eq!(peer_flags(&handle), Some(vec![true, false]));

        let applied = apply(&handle, SessionCommand::ConnectPeer { id: second }).await;
        assert_eq!(applied.settings.dual_connections, Some(true));
        assert_eq!(
            peer_flags(&handle),
            Some(vec![true, true]),
            "the fresh list confirms the connection by the same peer identity"
        );
        handle.close().await.expect("release the link");
    }

    #[tokio::test(start_paused = true)]
    async fn disconnect_sends_the_legacy_frame_and_confirms_from_a_fresh_list() {
        let mut plan = ReplayPlan::new();
        plan.exchanges.push_back((
            request(DUAL_CONNECTIONS_PEERS_COMMAND, &[]),
            Some(peers_reply(&[true, false])),
        ));
        plan.exchanges.push_back((
            request(DUAL_CONNECTIONS_DISCONNECT_COMMAND, &PEER_ADDRESSES[0]),
            None,
        ));
        plan.exchanges.push_back((
            request(DUAL_CONNECTIONS_PEERS_COMMAND, &[]),
            Some(peers_reply(&[false, false])),
        ));
        let handle = start(plan.exchanges);
        ready(&handle).await;
        let first = peer_id(&handle, 0);
        assert_eq!(peer_flags(&handle), Some(vec![true, false]));

        let applied = apply(&handle, SessionCommand::DisconnectPeer { id: first }).await;
        assert_eq!(applied.settings.dual_connections, Some(true));
        assert_eq!(
            peer_flags(&handle),
            Some(vec![false, false]),
            "the fresh list confirms the disconnection by the same peer identity"
        );
        handle.close().await.expect("release the link");
    }

    #[tokio::test(start_paused = true)]
    async fn connect_polls_the_list_until_the_flag_settles() {
        let mut plan = ReplayPlan::new();
        plan.exchanges.push_back((
            request(DUAL_CONNECTIONS_PEERS_COMMAND, &[]),
            Some(peers_reply(&[true, false])),
        ));
        plan.exchanges.push_back((
            request(DUAL_CONNECTIONS_CONNECT_COMMAND, &PEER_ADDRESSES[1]),
            None,
        ));
        // The first confirmation read reflects the list before the connection
        // settles; the second read reports the connected peer. Both answers
        // are fixed literals built from the documented record layout,
        // independent of the sent frame.
        plan.exchanges.push_back((
            request(DUAL_CONNECTIONS_PEERS_COMMAND, &[]),
            Some(peers_reply(&[true, false])),
        ));
        plan.exchanges.push_back((
            request(DUAL_CONNECTIONS_PEERS_COMMAND, &[]),
            Some(peers_reply(&[true, true])),
        ));
        let handle = start(plan.exchanges);
        ready(&handle).await;
        let second = peer_id(&handle, 1);

        let applied = apply(&handle, SessionCommand::ConnectPeer { id: second }).await;
        assert_eq!(applied.settings.dual_connections, Some(true));
        assert_eq!(peer_flags(&handle), Some(vec![true, true]));
        handle.close().await.expect("release the link");
    }

    #[tokio::test(start_paused = true)]
    async fn a_neighbour_flag_change_does_not_block_the_connect_confirmation() {
        let mut plan = ReplayPlan::new();
        plan.exchanges.push_back((
            request(DUAL_CONNECTIONS_PEERS_COMMAND, &[]),
            Some(peers_reply(&[true, false])),
        ));
        plan.exchanges.push_back((
            request(DUAL_CONNECTIONS_CONNECT_COMMAND, &PEER_ADDRESSES[1]),
            None,
        ));
        // Between the reads the addressed peer connects while the other
        // source drops: the confirmation checks only the addressed identity.
        plan.exchanges.push_back((
            request(DUAL_CONNECTIONS_PEERS_COMMAND, &[]),
            Some(peers_reply(&[true, false])),
        ));
        plan.exchanges.push_back((
            request(DUAL_CONNECTIONS_PEERS_COMMAND, &[]),
            Some(peers_reply(&[false, true])),
        ));
        let handle = start(plan.exchanges);
        ready(&handle).await;
        let second = peer_id(&handle, 1);

        let applied = apply(&handle, SessionCommand::ConnectPeer { id: second }).await;
        assert_eq!(applied.settings.dual_connections, Some(true));
        assert_eq!(peer_flags(&handle), Some(vec![false, true]));
        handle.close().await.expect("release the link");
    }

    #[tokio::test(start_paused = true)]
    async fn an_unanswered_confirmation_stays_unconfirmed_and_blocks_reads_on_that_link() {
        let mut plan = ReplayPlan::new();
        plan.exchanges.push_back((
            request(DUAL_CONNECTIONS_PEERS_COMMAND, &[]),
            Some(peers_reply(&[true, false])),
        ));
        plan.exchanges.push_back((
            request(DUAL_CONNECTIONS_CONNECT_COMMAND, &PEER_ADDRESSES[1]),
            None,
        ));
        // No other list read may be sent while this response can still arrive.
        plan.exchanges
            .push_back((request(DUAL_CONNECTIONS_PEERS_COMMAND, &[]), None));
        plan.acknowledged(DUAL_CONNECTIONS_COMMAND, &[0], |body| body[79] = 0);
        plan.acknowledged(DUAL_CONNECTIONS_COMMAND, &[1], |body| body[79] = 1);
        let handle = start(plan.exchanges);
        ready(&handle).await;
        let second = peer_id(&handle, 1);

        let result = handle
            .dispatch(SessionCommand::ConnectPeer { id: second })
            .expect("queue the connect")
            .wait()
            .await;
        assert_eq!(
            result,
            Err(CommandError::Unconfirmed(SessionError::Timeout(
                IoStage::Receive
            )))
        );
        assert_eq!(peer_flags(&handle), None);
        apply(&handle, SessionCommand::SetDualConnections(false)).await;
        let enabled = apply(&handle, SessionCommand::SetDualConnections(true)).await;
        assert_eq!(enabled.dual_connections_enabled(), Some(true));
        assert_eq!(peer_flags(&handle), None);
        handle.close().await.expect("release the link");
    }

    #[tokio::test(start_paused = true)]
    async fn a_reordered_list_still_addresses_the_selected_peer_identity() {
        let mut plan = ReplayPlan::new();
        // The hardware run reported three remembered sources as
        // `[true, false, false]`: one connected controller and two remembered
        // test sources. The pilot selects the disconnected source at index 1.
        plan.exchanges.pop_back();
        plan.exchanges.push_back((
            request(DUAL_CONNECTIONS_PEERS_COMMAND, &[]),
            Some(single_peer_page(&[(0, true), (1, false), (2, false)])),
        ));
        // Between the snapshot the index was selected from and the action's
        // pre-read the device reorders its remembered sources: the selected
        // identity moves to position 0 and the previously connected source
        // takes its old position. The action must keep addressing the selected
        // identity, never the record that now occupies the selected position.
        plan.exchanges.push_back((
            request(DUAL_CONNECTIONS_PEERS_COMMAND, &[]),
            Some(single_peer_page(&[(1, false), (0, true), (2, false)])),
        ));
        plan.exchanges.push_back((
            request(DUAL_CONNECTIONS_CONNECT_COMMAND, &PEER_ADDRESSES[1]),
            None,
        ));
        plan.exchanges.push_back((
            request(DUAL_CONNECTIONS_PEERS_COMMAND, &[]),
            Some(single_peer_page(&[(1, true), (0, true), (2, false)])),
        ));
        let handle = start(plan.exchanges);
        ready(&handle).await;
        let selected = peer_id(&handle, 1);
        assert_eq!(peer_flags(&handle), Some(vec![true, false, false]));

        let applied = apply(&handle, SessionCommand::ConnectPeer { id: selected }).await;
        assert_eq!(applied.settings.dual_connections, Some(true));
        assert_eq!(
            peer_flags(&handle),
            Some(vec![true, true, false]),
            "the confirmation list reports the selected identity connected at its new position"
        );
        handle.close().await.expect("release the link");
    }

    #[tokio::test(start_paused = true)]
    async fn disconnect_follows_a_reordered_identity_or_stops_if_it_disappears() {
        for present in [true, false] {
            let mut plan = ReplayPlan::new();
            let replacement = if present { 0 } else { 2 };
            plan.exchanges.push_back((
                request(DUAL_CONNECTIONS_PEERS_COMMAND, &[]),
                Some(single_peer_page(&[(1, true), (replacement, true)])),
            ));
            if present {
                plan.exchanges.push_back((
                    request(DUAL_CONNECTIONS_DISCONNECT_COMMAND, &PEER_ADDRESSES[0]),
                    None,
                ));
                plan.exchanges.push_back((
                    request(DUAL_CONNECTIONS_PEERS_COMMAND, &[]),
                    Some(single_peer_page(&[(1, true), (0, false)])),
                ));
            }
            let handle = start(plan.exchanges);
            ready(&handle).await;
            let selected = peer_id(&handle, 0);
            let neighbour = peer_id(&handle, 1);
            let result = handle
                .dispatch(SessionCommand::DisconnectPeer { id: selected })
                .expect("queue the disconnect")
                .wait()
                .await;
            assert_eq!(peer_id(&handle, 0), neighbour);
            if present {
                assert!(matches!(result, Ok(CommandOutcome::Applied(_))));
                assert_eq!(peer_id(&handle, 1), selected);
                assert_eq!(peer_flags(&handle), Some(vec![true, false]));
            } else {
                assert_eq!(result, Err(CommandError::PeerListChanged));
                assert_eq!(peer_flags(&handle), Some(vec![true, true]));
            }
            handle.close().await.expect("release the link");
        }
    }

    #[tokio::test(start_paused = true)]
    async fn a_connected_peer_moving_position_keeps_the_confirmation_on_the_selected_identity() {
        let mut plan = ReplayPlan::new();
        plan.exchanges.pop_back();
        plan.exchanges.push_back((
            request(DUAL_CONNECTIONS_PEERS_COMMAND, &[]),
            Some(single_peer_page(&[(0, true), (1, false)])),
        ));
        plan.exchanges.push_back((
            request(DUAL_CONNECTIONS_PEERS_COMMAND, &[]),
            Some(single_peer_page(&[(0, true), (1, false)])),
        ));
        plan.exchanges.push_back((
            request(DUAL_CONNECTIONS_CONNECT_COMMAND, &PEER_ADDRESSES[1]),
            None,
        ));
        // The connected controller moves behind the selected source between the
        // pre-read and the confirmation read. Only the selected identity's flag
        // confirms the action, so the new order is not a contradiction.
        plan.exchanges.push_back((
            request(DUAL_CONNECTIONS_PEERS_COMMAND, &[]),
            Some(single_peer_page(&[(1, true), (0, true)])),
        ));
        let handle = start(plan.exchanges);
        ready(&handle).await;
        let selected = peer_id(&handle, 1);

        let applied = apply(&handle, SessionCommand::ConnectPeer { id: selected }).await;
        assert_eq!(applied.settings.dual_connections, Some(true));
        assert_eq!(peer_flags(&handle), Some(vec![true, true]));
        handle.close().await.expect("release the link");
    }

    #[tokio::test(start_paused = true)]
    async fn an_inserted_record_does_not_shift_the_addressed_peer() {
        let mut plan = ReplayPlan::new();
        plan.exchanges.pop_back();
        plan.exchanges.push_back((
            request(DUAL_CONNECTIONS_PEERS_COMMAND, &[]),
            Some(single_peer_page(&[(0, true), (1, false)])),
        ));
        // A third remembered source is inserted at the front after the index
        // was selected, shifting every position by one.
        plan.exchanges.push_back((
            request(DUAL_CONNECTIONS_PEERS_COMMAND, &[]),
            Some(single_peer_page(&[(2, false), (0, true), (1, false)])),
        ));
        plan.exchanges.push_back((
            request(DUAL_CONNECTIONS_CONNECT_COMMAND, &PEER_ADDRESSES[1]),
            None,
        ));
        plan.exchanges.push_back((
            request(DUAL_CONNECTIONS_PEERS_COMMAND, &[]),
            Some(single_peer_page(&[(2, false), (0, true), (1, true)])),
        ));
        let handle = start(plan.exchanges);
        ready(&handle).await;
        let selected = peer_id(&handle, 1);

        let applied = apply(&handle, SessionCommand::ConnectPeer { id: selected }).await;
        assert_eq!(applied.settings.dual_connections, Some(true));
        assert_eq!(peer_flags(&handle), Some(vec![false, true, true]));
        handle.close().await.expect("release the link");
    }

    #[tokio::test(start_paused = true)]
    async fn a_selected_identity_replaced_at_its_position_is_a_list_change_before_any_frame() {
        let mut plan = ReplayPlan::new();
        plan.exchanges.pop_back();
        plan.exchanges.push_back((
            request(DUAL_CONNECTIONS_PEERS_COMMAND, &[]),
            Some(single_peer_page(&[(0, true), (1, false)])),
        ));
        // The selected identity is gone from the fresh list and another peer
        // occupies its old position. A positional lookup would address that
        // different peer; the identity contract rejects the action instead.
        // The strict plan records no peer frame, so one would panic the link.
        plan.exchanges.push_back((
            request(DUAL_CONNECTIONS_PEERS_COMMAND, &[]),
            Some(single_peer_page(&[(0, true), (2, false)])),
        ));
        let handle = start(plan.exchanges);
        ready(&handle).await;
        let selected = peer_id(&handle, 1);

        let result = handle
            .dispatch(SessionCommand::ConnectPeer { id: selected })
            .expect("queue the connect")
            .wait()
            .await;
        assert_eq!(
            result,
            Err(CommandError::PeerListChanged),
            "a vanished identity is a typed list change, not another peer's action"
        );
        assert_eq!(
            peer_flags(&handle),
            Some(vec![true, false]),
            "the fresh list is published even though it no longer holds the selected identity"
        );
        // The restore cannot fall back to the record now at the selected
        // position: the identity is rejected before any frame as well.
        assert_eq!(
            handle
                .dispatch(SessionCommand::DisconnectPeer { id: selected })
                .err(),
            Some(DispatchError::PeerNotFound)
        );
        handle.close().await.expect("release the link");
    }

    #[tokio::test(start_paused = true)]
    async fn an_unconfirmed_confirmation_leaves_the_list_unavailable_and_refuses_the_restore() {
        let mut plan = ReplayPlan::new();
        plan.exchanges.pop_back();
        plan.exchanges.push_back((
            request(DUAL_CONNECTIONS_PEERS_COMMAND, &[]),
            Some(single_peer_page(&[(0, true), (1, false), (2, false)])),
        ));
        // The pre-read is answered, so the action frame goes out. The device
        // then never delivers a complete list again: the confirmation read
        // times out. This is the observed hardware report shape: the connect is
        // unconfirmed and the list stays unavailable for the rest of the link.
        plan.exchanges.push_back((
            request(DUAL_CONNECTIONS_PEERS_COMMAND, &[]),
            Some(single_peer_page(&[(0, true), (1, false), (2, false)])),
        ));
        plan.exchanges.push_back((
            request(DUAL_CONNECTIONS_CONNECT_COMMAND, &PEER_ADDRESSES[1]),
            None,
        ));
        plan.exchanges
            .push_back((request(DUAL_CONNECTIONS_PEERS_COMMAND, &[]), None));
        let handle = start(plan.exchanges);
        ready(&handle).await;
        let selected = peer_id(&handle, 1);

        let submitted = tokio::time::Instant::now();
        let result = handle
            .dispatch(SessionCommand::ConnectPeer { id: selected })
            .expect("queue the connect")
            .wait()
            .await;
        let elapsed = submitted.elapsed();
        assert_eq!(
            result,
            Err(CommandError::Unconfirmed(SessionError::Timeout(
                IoStage::Receive
            ))),
            "an incomplete confirmation list never confirms a peer action"
        );
        assert!(
            elapsed >= Duration::from_secs(4) && elapsed < Duration::from_millis(4100),
            "the action ends at its shared deadline, got {elapsed:?}"
        );
        assert_eq!(
            peer_flags(&handle),
            None,
            "an incomplete confirmation list is never published"
        );
        // The hardware report's restore step: the list is unavailable, so the
        // restore is rejected before any frame (the strict plan records none).
        assert_eq!(
            handle
                .dispatch(SessionCommand::DisconnectPeer { id: selected })
                .err(),
            Some(DispatchError::PeerListUnavailable),
            "the restore never guesses the identity of an unavailable list"
        );
        handle.close().await.expect("release the link");
    }

    #[tokio::test(start_paused = true)]
    async fn a_pre_read_timeout_is_a_read_error_before_any_peer_write() {
        let mut plan = ReplayPlan::new();
        // The connect pre-read remains unanswered. No connect frame may follow.
        plan.exchanges
            .push_back((request(DUAL_CONNECTIONS_PEERS_COMMAND, &[]), None));
        let handle = start(plan.exchanges);
        ready(&handle).await;
        let second = peer_id(&handle, 1);

        let result = handle
            .dispatch(SessionCommand::ConnectPeer { id: second })
            .expect("queue the connect")
            .wait()
            .await;
        assert_eq!(
            result,
            Err(CommandError::ReadTimeout(SessionError::Timeout(
                IoStage::Receive
            ))),
            "nothing was written, so this is a read failure, not an unconfirmed write"
        );
        // Nothing reached the device, so the last complete list stays
        // confirmed: its flags and identities must survive the failed pre-read.
        assert_eq!(
            peer_flags(&handle),
            Some(vec![true, false]),
            "a failed pre-read keeps the last confirmed peer list"
        );
        // The surviving list still resolves the identity, but the unanswered
        // read prevents sending another read or a connect on this generation.
        assert!(handle.subscribe().borrow().peer_read_requires_reconnect);
        assert_eq!(
            handle
                .dispatch(SessionCommand::ConnectPeer { id: second })
                .expect("the retained list still resolves the peer identity")
                .wait()
                .await,
            Err(CommandError::PeerListUnavailable)
        );
        assert_eq!(peer_flags(&handle), Some(vec![true, false]));
        handle.close().await.expect("release the link");
    }

    #[tokio::test(start_paused = true)]
    async fn a_connect_the_list_never_reflects_is_unconfirmed_at_the_deadline() {
        let mut plan = ReplayPlan::new();
        plan.exchanges.push_back((
            request(DUAL_CONNECTIONS_PEERS_COMMAND, &[]),
            Some(peers_reply(&[true, false])),
        ));
        plan.exchanges.push_back((
            request(DUAL_CONNECTIONS_CONNECT_COMMAND, &PEER_ADDRESSES[1]),
            None,
        ));
        // The confirmation polls the list every `PEER_ACTION_POLL_INTERVAL`
        // until `PEER_ACTION_CONFIRM_TIMEOUT`; with the fixed session
        // constants that is eight stale reads before the deadline expires.
        // The strict plan also rejects a ninth read: the poll pause after the
        // last one is clamped by the shared deadline, which ends the action
        // instead of sending another request.
        for _ in 0..8 {
            plan.exchanges.push_back((
                request(DUAL_CONNECTIONS_PEERS_COMMAND, &[]),
                Some(peers_reply(&[true, false])),
            ));
        }
        let handle = start(plan.exchanges);
        ready(&handle).await;
        let second = peer_id(&handle, 1);

        let result = handle
            .dispatch(SessionCommand::ConnectPeer { id: second })
            .expect("queue the connect")
            .wait()
            .await;
        assert_eq!(
            result,
            Err(CommandError::Unconfirmed(SessionError::Timeout(
                IoStage::Receive
            ))),
            "a flag that never settles stays unconfirmed instead of applied"
        );
        assert_eq!(
            peer_flags(&handle),
            Some(vec![true, false]),
            "the last observed list stays published"
        );
        handle.close().await.expect("release the link");
    }

    #[tokio::test(start_paused = true)]
    async fn a_stale_answer_just_before_the_deadline_ends_the_action_at_the_deadline() {
        let mut plan = ReplayPlan::new();
        plan.exchanges.push_back((
            request(DUAL_CONNECTIONS_PEERS_COMMAND, &[]),
            Some(peers_reply(&[true, false])),
        ));
        plan.exchanges.push_back((
            request(DUAL_CONNECTIONS_CONNECT_COMMAND, &PEER_ADDRESSES[1]),
            None,
        ));
        // Seven immediate stale reads run at 0.0 s .. 3.0 s of the action's
        // budget. The eighth, sent at 3.5 s, answers 400 ms late: the stale
        // list settles at 3.9 s, one poll interval before the 4 s deadline.
        for _ in 0..8 {
            plan.exchanges.push_back((
                request(DUAL_CONNECTIONS_PEERS_COMMAND, &[]),
                Some(peers_reply(&[true, false])),
            ));
        }
        let handle = SessionRunner::start(
            DelayedReplay {
                exchanges: plan.exchanges,
                delay: Duration::from_millis(400),
            },
            ConnectTarget {
                service: None,
                mac: RedactedMac::from_octets([0; 6]),
            },
        );
        ready(&handle).await;
        let second = peer_id(&handle, 1);

        let submitted = tokio::time::Instant::now();
        let result = handle
            .dispatch(SessionCommand::ConnectPeer { id: second })
            .expect("queue the connect")
            .wait()
            .await;
        let elapsed = submitted.elapsed();
        assert_eq!(
            result,
            Err(CommandError::Unconfirmed(SessionError::Timeout(
                IoStage::Receive
            )))
        );
        // Without the clamp the 3.9 s answer would schedule another 500 ms
        // pause and the action would end at 4.4 s, past its own deadline.
        assert!(
            elapsed >= Duration::from_secs(4) && elapsed < Duration::from_millis(4100),
            "the poll pause is clamped to the shared deadline, got {elapsed:?}"
        );
        handle.close().await.expect("release the link");
    }

    /// Builds one inbound `0B 01` page of a multi-page list. Each record is
    /// the captured synthetic identity of its slot with the given flag.
    fn peers_page(total: u8, index: u8, entries: &[(usize, bool)]) -> Bytes {
        const NAMES: [&str; 2] = ["Desktop", "Phone model"];
        let mut body = vec![total, index];
        for (slot, flag) in entries {
            let start = body.len();
            body.push(0x28);
            body.push(u8::from(*flag));
            body.extend_from_slice(&PEER_ADDRESSES[*slot]);
            body.extend(NAMES[*slot].as_bytes());
            body.resize(start + 40, 0);
        }
        reply(DUAL_CONNECTIONS_PEERS_COMMAND, &body)
    }

    /// Concatenates two inbound pages into one transport chunk, the way the
    /// device pushes consecutive pages of one list.
    fn two_pages(first: Bytes, second: Bytes) -> Bytes {
        let mut chunk = first.to_vec();
        chunk.extend_from_slice(&second);
        Bytes::from(chunk)
    }

    #[tokio::test(start_paused = true)]
    async fn an_incomplete_multi_page_read_never_confirms_an_action() {
        // The captured records split one per page. Both sources start
        // connected; the disconnect of the second source is not a no-op.
        let first = peers_page(2, 1, &[(0, true)]);
        let mut plan = ReplayPlan::new();
        plan.exchanges.pop_back();
        plan.exchanges.push_back((
            request(DUAL_CONNECTIONS_PEERS_COMMAND, &[]),
            Some(two_pages(first.clone(), peers_page(2, 2, &[(1, true)]))),
        ));
        plan.exchanges.push_back((
            request(DUAL_CONNECTIONS_PEERS_COMMAND, &[]),
            Some(two_pages(first.clone(), peers_page(2, 2, &[(1, true)]))),
        ));
        plan.exchanges.push_back((
            request(DUAL_CONNECTIONS_DISCONNECT_COMMAND, &PEER_ADDRESSES[1]),
            None,
        ));
        // The target flag is already correct but the other page never arrives.
        plan.exchanges.push_back((
            request(DUAL_CONNECTIONS_PEERS_COMMAND, &[]),
            Some(peers_page(2, 2, &[(1, false)])),
        ));
        let handle = start(plan.exchanges);
        ready(&handle).await;
        let second = peer_id(&handle, 1);

        let result = handle
            .dispatch(SessionCommand::DisconnectPeer { id: second })
            .expect("queue the disconnect")
            .wait()
            .await;
        assert_eq!(
            result,
            Err(CommandError::Unconfirmed(SessionError::Timeout(
                IoStage::Receive
            ))),
            "an incomplete list never confirms an action"
        );
        assert_eq!(
            peer_flags(&handle),
            None,
            "the incomplete list stays unavailable"
        );
        handle.close().await.expect("release the link");
    }

    #[tokio::test(start_paused = true)]
    async fn a_complete_multi_page_poll_can_confirm_after_another_complete_poll() {
        let first = peers_page(2, 1, &[(0, true)]);
        let stale = || two_pages(first.clone(), peers_page(2, 2, &[(1, true)]));
        let mut plan = ReplayPlan::new();
        plan.exchanges.pop_back();
        plan.exchanges
            .push_back((request(DUAL_CONNECTIONS_PEERS_COMMAND, &[]), Some(stale())));
        plan.exchanges
            .push_back((request(DUAL_CONNECTIONS_PEERS_COMMAND, &[]), Some(stale())));
        plan.exchanges.push_back((
            request(DUAL_CONNECTIONS_DISCONNECT_COMMAND, &PEER_ADDRESSES[1]),
            None,
        ));
        // This complete response still shows the old flag. It leaves no page
        // outstanding, so the next poll can check the flag again.
        plan.exchanges
            .push_back((request(DUAL_CONNECTIONS_PEERS_COMMAND, &[]), Some(stale())));
        plan.exchanges.push_back((
            request(DUAL_CONNECTIONS_PEERS_COMMAND, &[]),
            Some(two_pages(first, peers_page(2, 2, &[(1, false)]))),
        ));
        let handle = start(plan.exchanges);
        ready(&handle).await;
        let second = peer_id(&handle, 1);

        let result = handle
            .dispatch(SessionCommand::DisconnectPeer { id: second })
            .expect("queue the disconnect")
            .wait()
            .await;
        assert!(matches!(result, Ok(CommandOutcome::Applied(_))));
        assert_eq!(peer_flags(&handle), Some(vec![true, false]));
        handle.close().await.expect("release the link");
    }

    #[tokio::test(start_paused = true)]
    async fn a_peer_vanishing_during_the_connect_confirmation_reports_the_change() {
        let mut plan = ReplayPlan::new();
        plan.exchanges.push_back((
            request(DUAL_CONNECTIONS_PEERS_COMMAND, &[]),
            Some(peers_reply(&[true, false])),
        ));
        plan.exchanges.push_back((
            request(DUAL_CONNECTIONS_CONNECT_COMMAND, &PEER_ADDRESSES[1]),
            None,
        ));
        // A foreign controller forgets the addressed peer while the action
        // confirms: the vanished identity is a typed change, not a success.
        plan.exchanges.push_back((
            request(DUAL_CONNECTIONS_PEERS_COMMAND, &[]),
            Some(Bytes::from_static(PEERS_AFTER_FORGET)),
        ));
        let handle = start(plan.exchanges);
        ready(&handle).await;
        let second = peer_id(&handle, 1);

        let result = handle
            .dispatch(SessionCommand::ConnectPeer { id: second })
            .expect("queue the connect")
            .wait()
            .await;
        assert_eq!(result, Err(CommandError::PeerListChanged));
        assert_eq!(peer_flags(&handle), Some(vec![true]));
        handle.close().await.expect("release the link");
    }

    #[tokio::test(start_paused = true)]
    async fn connect_on_an_already_connected_peer_sends_no_frame() {
        let mut plan = ReplayPlan::new();
        // The pre-read still shows the addressed peer connected: the fresh
        // list, not the startup snapshot, settles the no-op decision.
        plan.exchanges.push_back((
            request(DUAL_CONNECTIONS_PEERS_COMMAND, &[]),
            Some(peers_reply(&[true, false])),
        ));
        let handle = start(plan.exchanges);
        ready(&handle).await;
        let first = peer_id(&handle, 0);

        let result = handle
            .dispatch(SessionCommand::ConnectPeer { id: first })
            .expect("queue connect")
            .wait()
            .await;
        assert!(matches!(result, Ok(CommandOutcome::AlreadyInState(_))));
        assert_eq!(
            peer_flags(&handle),
            Some(vec![true, false]),
            "an already held connection changes nothing"
        );
        handle.close().await.expect("release the link");
    }

    #[tokio::test(start_paused = true)]
    async fn disconnect_on_an_already_disconnected_peer_sends_no_frame() {
        let mut plan = ReplayPlan::new();
        plan.exchanges.push_back((
            request(DUAL_CONNECTIONS_PEERS_COMMAND, &[]),
            Some(peers_reply(&[true, false])),
        ));
        let handle = start(plan.exchanges);
        ready(&handle).await;
        let second = peer_id(&handle, 1);

        let result = handle
            .dispatch(SessionCommand::DisconnectPeer { id: second })
            .expect("queue disconnect")
            .wait()
            .await;
        assert!(matches!(result, Ok(CommandOutcome::AlreadyInState(_))));
        assert_eq!(peer_flags(&handle), Some(vec![true, false]));
        handle.close().await.expect("release the link");
    }

    #[tokio::test(start_paused = true)]
    async fn disconnect_sends_the_frame_when_only_the_fresh_list_shows_the_connection() {
        let mut plan = ReplayPlan::new();
        // The phone connected after the last read, so the published snapshot
        // still reports the addressed peer disconnected. Only the fresh
        // pre-read sees the connection: a disconnect decided by the snapshot
        // would be a false no-op, so the frame must go out.
        plan.exchanges.pop_back();
        plan.exchanges.push_back((
            request(DUAL_CONNECTIONS_PEERS_COMMAND, &[]),
            Some(peers_reply(&[false, false])),
        ));
        plan.exchanges.push_back((
            request(DUAL_CONNECTIONS_PEERS_COMMAND, &[]),
            Some(peers_reply(&[true, false])),
        ));
        plan.exchanges.push_back((
            request(DUAL_CONNECTIONS_DISCONNECT_COMMAND, &PEER_ADDRESSES[0]),
            None,
        ));
        plan.exchanges.push_back((
            request(DUAL_CONNECTIONS_PEERS_COMMAND, &[]),
            Some(peers_reply(&[false, false])),
        ));
        let handle = start(plan.exchanges);
        ready(&handle).await;
        let first = peer_id(&handle, 0);
        assert_eq!(peer_flags(&handle), Some(vec![false, false]));

        let applied = apply(&handle, SessionCommand::DisconnectPeer { id: first }).await;
        assert_eq!(applied.settings.dual_connections, Some(true));
        assert_eq!(peer_flags(&handle), Some(vec![false, false]));
        handle.close().await.expect("release the link");
    }

    #[tokio::test(start_paused = true)]
    async fn connect_is_rejected_after_the_pre_read_when_two_devices_are_connected() {
        let mut plan = ReplayPlan::new();
        // Replace the startup list with three remembered peers, two of them
        // connected; the record layout and the synthetic addresses come from
        // the masked capture. The pre-read repeats the same list, so the
        // rejection happens before any frame.
        plan.exchanges.pop_back();
        plan.exchanges.push_back((
            request(DUAL_CONNECTIONS_PEERS_COMMAND, &[]),
            Some(peers_reply(&[true, true, false])),
        ));
        plan.exchanges.push_back((
            request(DUAL_CONNECTIONS_PEERS_COMMAND, &[]),
            Some(peers_reply(&[true, true, false])),
        ));
        let handle = start(plan.exchanges);
        ready(&handle).await;
        let third = peer_id(&handle, 2);

        let result = handle
            .dispatch(SessionCommand::ConnectPeer { id: third })
            .expect("queue the connect")
            .wait()
            .await;
        assert_eq!(result, Err(CommandError::TooManyConnectedPeers));
        assert_eq!(
            peer_flags(&handle),
            Some(vec![true, true, false]),
            "the fresh pre-read is published; the strict plan admits no frame"
        );
        handle.close().await.expect("release the link");
    }

    #[tokio::test(start_paused = true)]
    async fn connect_is_rejected_when_only_the_fresh_list_shows_the_second_connection() {
        let mut plan = ReplayPlan::new();
        // The second source connected after the session start, so the
        // published snapshot shows one connected peer and the limit would not
        // fire. The fresh pre-read shows two: the connect of the third is
        // rejected before any frame.
        plan.exchanges.pop_back();
        plan.exchanges.push_back((
            request(DUAL_CONNECTIONS_PEERS_COMMAND, &[]),
            Some(peers_reply(&[true, false, false])),
        ));
        plan.exchanges.push_back((
            request(DUAL_CONNECTIONS_PEERS_COMMAND, &[]),
            Some(peers_reply(&[true, true, false])),
        ));
        let handle = start(plan.exchanges);
        ready(&handle).await;
        let third = peer_id(&handle, 2);

        let result = handle
            .dispatch(SessionCommand::ConnectPeer { id: third })
            .expect("queue the connect")
            .wait()
            .await;
        assert_eq!(result, Err(CommandError::TooManyConnectedPeers));
        assert_eq!(peer_flags(&handle), Some(vec![true, true, false]));
        handle.close().await.expect("release the link");
    }

    #[tokio::test(start_paused = true)]
    async fn the_two_connected_limit_gates_only_the_connect_action() {
        let mut plan = ReplayPlan::new();
        plan.exchanges.pop_back();
        plan.exchanges.push_back((
            request(DUAL_CONNECTIONS_PEERS_COMMAND, &[]),
            Some(peers_reply(&[true, true, false])),
        ));
        // A disconnect runs its full cycle under the two-connected list: the
        // limit never gates the disconnect action.
        plan.exchanges.push_back((
            request(DUAL_CONNECTIONS_PEERS_COMMAND, &[]),
            Some(peers_reply(&[true, true, false])),
        ));
        plan.exchanges.push_back((
            request(DUAL_CONNECTIONS_DISCONNECT_COMMAND, &PEER_ADDRESSES[1]),
            None,
        ));
        plan.exchanges.push_back((
            request(DUAL_CONNECTIONS_PEERS_COMMAND, &[]),
            Some(peers_reply(&[true, false, false])),
        ));
        let handle = start(plan.exchanges);
        ready(&handle).await;
        let second = peer_id(&handle, 1);

        let applied = apply(&handle, SessionCommand::DisconnectPeer { id: second }).await;
        assert_eq!(applied.settings.dual_connections, Some(true));
        assert_eq!(peer_flags(&handle), Some(vec![true, false, false]));
        handle.close().await.expect("release the link");
    }

    #[tokio::test(start_paused = true)]
    async fn connect_with_an_unlisted_peer_id_is_rejected_before_a_frame() {
        let plan = ReplayPlan::new();
        let handle = start(plan.exchanges);
        ready(&handle).await;

        assert_eq!(
            handle
                .dispatch(SessionCommand::ConnectPeer {
                    id: unlisted_peer_id(),
                })
                .err(),
            Some(DispatchError::PeerNotFound)
        );
        assert_eq!(
            handle
                .dispatch(SessionCommand::DisconnectPeer {
                    id: unlisted_peer_id(),
                })
                .err(),
            Some(DispatchError::PeerNotFound)
        );
        handle.close().await.expect("release the link");
    }

    #[tokio::test(start_paused = true)]
    async fn a_command_queued_behind_a_polling_peer_action_keeps_its_deadline() {
        let mut plan = ReplayPlan::new();
        plan.exchanges.push_back((
            request(DUAL_CONNECTIONS_PEERS_COMMAND, &[]),
            Some(peers_reply(&[true, false])),
        ));
        plan.exchanges.push_back((
            request(DUAL_CONNECTIONS_CONNECT_COMMAND, &PEER_ADDRESSES[1]),
            None,
        ));
        plan.exchanges.push_back((
            request(DUAL_CONNECTIONS_PEERS_COMMAND, &[]),
            Some(peers_reply(&[true, false])),
        ));
        plan.exchanges.push_back((
            request(DUAL_CONNECTIONS_PEERS_COMMAND, &[]),
            Some(peers_reply(&[true, true])),
        ));
        // The queued multipoint disable runs after the confirmed connect and
        // drops the list of the ended multipoint session.
        plan.acknowledged(DUAL_CONNECTIONS_COMMAND, &[0], |body| body[79] = 0);
        let handle = start(plan.exchanges);
        ready(&handle).await;
        let second = peer_id(&handle, 1);

        let connect = handle
            .dispatch(SessionCommand::ConnectPeer { id: second })
            .expect("queue the connect");
        let disable = handle
            .dispatch(SessionCommand::SetDualConnections(false))
            .expect("queue the disable behind the polling action");
        let connected = match connect.wait().await {
            Ok(CommandOutcome::Applied(state)) => state,
            other => panic!("expected an applied connect, got {other:?}"),
        };
        assert_eq!(connected.settings.dual_connections, Some(true));
        // The strict replay plan already orders the frames: both confirmation
        // reads of the connect precede the queued disable. By the time the
        // connect reports, the machine may already have applied the disable,
        // so the intermediate list flags are not observable here.
        let disabled = match disable.wait().await {
            Ok(CommandOutcome::Applied(state)) => state,
            other => panic!("expected an applied disable, got {other:?}"),
        };
        assert_eq!(disabled.settings.dual_connections, Some(false));
        let view = handle.confirmed_view().await.expect("confirmed state");
        assert_eq!(
            view.peers, None,
            "the ended multipoint session drops the list"
        );
        handle.close().await.expect("release the link");
    }

    #[tokio::test(start_paused = true)]
    async fn a_connect_after_a_confirmed_disable_finds_no_list() {
        let mut plan = ReplayPlan::new();
        plan.acknowledged(DUAL_CONNECTIONS_COMMAND, &[0], |body| body[79] = 0);
        let handle = start(plan.exchanges);
        ready(&handle).await;
        let second = peer_id(&handle, 1);

        apply(&handle, SessionCommand::SetDualConnections(false)).await;
        assert_eq!(
            handle
                .dispatch(SessionCommand::ConnectPeer { id: second })
                .err(),
            Some(DispatchError::PeerListUnavailable),
            "the ended multipoint session drops the list the identity came from"
        );
        handle.close().await.expect("release the link");
    }

    #[tokio::test(start_paused = true)]
    async fn forget_without_a_confirmed_list_is_rejected_before_a_frame() {
        // A state whose multipoint flag is disabled never reads a list.
        let mut body = frame_body(STATE_FRAME).to_vec();
        body[79] = 0;
        let mut plan = ReplayPlan::with_body(body);
        // The disabled state is followed by no peer read at all.
        plan.exchanges.pop_back();
        let handle = start(plan.exchanges);
        ready(&handle).await;

        assert_eq!(
            handle
                .dispatch(SessionCommand::ForgetPeer {
                    id: unlisted_peer_id(),
                })
                .err(),
            Some(DispatchError::PeerListUnavailable)
        );
        handle.close().await.expect("release the link");
    }

    #[tokio::test(start_paused = true)]
    async fn a_confirmed_multipoint_disable_drops_the_peer_list() {
        let mut plan = ReplayPlan::new();
        plan.acknowledged(DUAL_CONNECTIONS_COMMAND, &[0], |body| body[79] = 0);
        let handle = start(plan.exchanges);
        ready(&handle).await;
        let view = handle.confirmed_view().await.expect("confirmed state");
        assert!(view.peers.is_some());

        apply(&handle, SessionCommand::SetDualConnections(false)).await;
        let view = handle.confirmed_view().await.expect("confirmed state");
        assert_eq!(
            view.peers, None,
            "the list of the ended multipoint session is dropped"
        );
        // No peer read follows a confirmed disable; the replay would fail on an
        // unexpected request otherwise.
        handle.close().await.expect("release the link");
    }

    #[tokio::test(start_paused = true)]
    async fn a_confirmed_multipoint_enable_reads_the_peer_list_again() {
        let mut plan = ReplayPlan::new();
        // The starting state reports multipoint enabled; disable it first.
        plan.acknowledged(DUAL_CONNECTIONS_COMMAND, &[0], |body| body[79] = 0);
        // A confirmed enable reads the fresh state, writes the flag, reads it
        // back, and only then re-reads the peer list before reporting.
        plan.exchanges.push_back(plan.state());
        plan.exchanges.push_back((
            request(DUAL_CONNECTIONS_COMMAND, &[1]),
            Some(reply(DUAL_CONNECTIONS_COMMAND, &[])),
        ));
        plan.body[79] = 1;
        plan.exchanges.push_back(plan.state());
        plan.exchanges.push_back((
            request(DUAL_CONNECTIONS_PEERS_COMMAND, &[]),
            Some(Bytes::from_static(PEERS_FRAME)),
        ));
        let handle = start(plan.exchanges);
        ready(&handle).await;

        apply(&handle, SessionCommand::SetDualConnections(false)).await;
        let applied = apply(&handle, SessionCommand::SetDualConnections(true)).await;
        assert_eq!(applied.settings.dual_connections, Some(true));
        let view = handle.confirmed_view().await.expect("confirmed state");
        assert_eq!(
            view.peers
                .as_ref()
                .map(|peers| peers.iter().map(|peer| peer.connected).collect::<Vec<_>>()),
            Some(vec![true, false]),
            "the refreshed list is published with the enabled snapshot"
        );
        handle.close().await.expect("release the link");
    }

    #[tokio::test(start_paused = true)]
    async fn exports_the_forget_frame_with_the_peer_address_masked() {
        use std::fs;

        let directory = tempfile::tempdir().expect("local export directory");
        let path = directory.path().join("a3062-forget.zip");
        let mut plan = ReplayPlan::new();
        plan.forget(1);
        let handle = start(plan.exchanges);
        handle.set_frame_capture_enabled(true);
        ready(&handle).await;
        let second = peer_id(&handle, 1);
        apply(&handle, SessionCommand::ForgetPeer { id: second }).await;
        handle.set_frame_capture_enabled(false);
        handle.close().await.expect("release the link");
        handle
            .export_diagnostics(&path)
            .await
            .expect("export the captured session");

        let archive = fs::read(&path).expect("read generated archive");
        let text = String::from_utf8_lossy(&archive);
        for address in PEER_ADDRESSES {
            let hex = address
                .iter()
                .map(|byte| format!("{byte:02x}"))
                .collect::<String>();
            let decimal = address
                .iter()
                .map(u8::to_string)
                .collect::<Vec<_>>()
                .join(",");
            assert!(
                !text.to_ascii_lowercase().contains(&hex),
                "peer address leaked: {hex}"
            );
            assert!(!text.contains(&decimal), "peer address leaked: {decimal}");
        }
        for name in PEER_NAMES {
            assert!(
                !text
                    .to_ascii_lowercase()
                    .contains(&name.to_ascii_lowercase()),
                "peer name leaked: {name}"
            );
        }

        let records = capture_records(&archive);
        let forget = records
            .iter()
            .find(|record| record.contains("\"command\":[11,131]"))
            .expect("the forget request was captured");
        assert!(forget.contains("\"sanitized\""));
        let frame = decode_hex_frame(forget);
        assert_eq!(frame[5..7], FORGET_COMMAND);
        assert_eq!(
            &frame[9..15],
            &[0; 6],
            "the diagnostic frame keeps no peer address"
        );
    }

    #[tokio::test(start_paused = true)]
    async fn exports_the_connect_frame_with_the_peer_address_masked() {
        use std::fs;

        let directory = tempfile::tempdir().expect("local export directory");
        let path = directory.path().join("a3062-connect.zip");
        let mut plan = ReplayPlan::new();
        plan.exchanges.push_back((
            request(DUAL_CONNECTIONS_PEERS_COMMAND, &[]),
            Some(peers_reply(&[true, false])),
        ));
        plan.exchanges.push_back((
            request(DUAL_CONNECTIONS_CONNECT_COMMAND, &PEER_ADDRESSES[1]),
            None,
        ));
        plan.exchanges.push_back((
            request(DUAL_CONNECTIONS_PEERS_COMMAND, &[]),
            Some(peers_reply(&[true, true])),
        ));
        let handle = start(plan.exchanges);
        handle.set_frame_capture_enabled(true);
        ready(&handle).await;
        let second = peer_id(&handle, 1);
        apply(&handle, SessionCommand::ConnectPeer { id: second }).await;
        handle.set_frame_capture_enabled(false);
        handle.close().await.expect("release the link");
        handle
            .export_diagnostics(&path)
            .await
            .expect("export the captured session");

        let archive = fs::read(&path).expect("read generated archive");
        let text = String::from_utf8_lossy(&archive);
        assert_peer_identifiers_absent(&text);

        let records = capture_records(&archive);
        let connect = records
            .iter()
            .find(|record| record.contains("\"command\":[11,130]"))
            .expect("the connect request was captured");
        assert!(connect.contains("\"sanitized\""));
        let frame = decode_hex_frame(connect);
        assert_eq!(frame[5..7], DUAL_CONNECTIONS_CONNECT_COMMAND);
        assert_eq!(
            &frame[9..15],
            &[0; 6],
            "the diagnostic frame keeps no peer address"
        );
    }

    fn hex(bytes: [u8; 6]) -> String {
        bytes.iter().map(|byte| format!("{byte:02x}")).collect()
    }

    fn assert_peer_identifiers_absent(text: &str) {
        let lower = text.to_ascii_lowercase();
        for address in PEER_ADDRESSES {
            assert!(
                !lower.contains(&hex(address)),
                "peer address leaked: {text}"
            );
        }
        for name in PEER_NAMES {
            assert!(
                !lower.contains(&name.to_ascii_lowercase()),
                "peer name leaked: {text}"
            );
        }
    }

    /// Extracts compact JSONL records from the stored ZIP entry.
    fn capture_records(archive: &[u8]) -> Vec<String> {
        let text = String::from_utf8_lossy(archive);
        let mut records = Vec::new();
        let mut rest = text.as_ref();
        while let Some(start) = rest.find("{\"elapsed_millis\":") {
            let after = &rest[start..];
            let Some(end) = after.find('}') else {
                break;
            };
            records.push(after[..=end].to_owned());
            rest = &after[end + 1..];
        }
        records
    }

    fn decode_hex_frame(record: &str) -> Vec<u8> {
        let marker = "\"frame_hex\":\"";
        let start = record.find(marker).expect("sanitized frame hex") + marker.len();
        let rest = &record[start..];
        let end = rest.find('"').expect("frame hex terminator");
        rest.as_bytes()[..end]
            .chunks(2)
            .map(|pair| {
                let text = std::str::from_utf8(pair).expect("ASCII hex");
                u8::from_str_radix(text, 16).expect("hex byte")
            })
            .collect()
    }

    async fn apply(handle: &SessionHandle, command: SessionCommand) -> DeviceState {
        match handle
            .dispatch(command)
            .expect("queue the operation")
            .wait()
            .await
            .expect("confirm the operation")
        {
            CommandOutcome::Applied(state) => state,
            other => panic!("expected an applied outcome, got {other:?}"),
        }
    }
}

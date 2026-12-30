#![forbid(unsafe_code)]

#[cfg(test)]
#[path = "support/capture_replay.rs"]
mod capture_replay;

#[cfg(test)]
mod tests {
    use std::{
        collections::VecDeque,
        sync::{Arc, Mutex},
    };

    use async_trait::async_trait;
    use bytes::Bytes;
    use openscl4_protocol::{Direction, encode_frame};
    use openscl4_session::{
        AutoStopTimerSetting, ConnectionState, DispatchError, EqualizerSetting, ModelDriver,
        QuickPresetValues, SessionCommand, SessionHandle, SessionRunner, SoundMode,
        SoundModeSetting, UnidentifiedReason, UnidentifiedState,
    };
    use openscl4_transport::{
        ConnectTarget, LinkRx, LinkTx, RedactedMac, TransportError, TransportLink,
        TransportProvider,
    };
    use openscl4_transport_mock::{VirtualIncompatibleA3954, VirtualUnknownIdentity};

    use super::capture_replay::Replay;

    /// The verified reads sent before a read-only view is published.
    const IDENTITY_READ: [[u8; 2]; 1] = [[0x01, 0x05]];
    const IDENTITY_AND_STATE_READS: [[u8; 2]; 2] = [[0x01, 0x05], [0x01, 0x01]];
    const IDENTITY_COMMAND: [u8; 2] = [0x01, 0x05];
    const STATE_COMMAND: [u8; 2] = [0x01, 0x01];

    #[tokio::test(start_paused = true)]
    async fn unknown_identity_exposes_safe_metadata_and_rejects_every_write() {
        let (handle, commands) = start(VirtualUnknownIdentity);
        let view = handle.confirmed_view().await.expect("read-only view");
        assert_eq!(
            view.connection,
            ConnectionState::Unidentified(UnidentifiedState {
                model: None,
                reason: UnidentifiedReason::UnknownIdentity,
            })
        );
        let debug = format!("{view:?}");
        assert!(!debug.contains("UNKNOWN"), "raw identity serial leaked");
        assert!(!debug.contains("9999"), "raw identity serial leaked");

        assert_eq!(
            handle
                .dispatch(SessionCommand::SetSoundMode(SoundModeSetting::NORMAL))
                .err(),
            Some(DispatchError::ReadOnly)
        );
        assert_eq!(
            handle
                .dispatch(SessionCommand::SetAmbientSoundMode(SoundMode::Normal))
                .err(),
            Some(DispatchError::ReadOnly)
        );
        assert_eq!(
            handle.dispatch(SessionCommand::SetGamingMode(true)).err(),
            Some(DispatchError::ReadOnly)
        );
        // The targeted D1301 reads and writes are writes to the session's
        // operation pipeline and must not run without a confirmed state.
        assert_eq!(
            handle.dispatch(SessionCommand::ReadAutoStopTimer).err(),
            Some(DispatchError::ReadOnly)
        );
        assert_eq!(
            handle.dispatch(SessionCommand::ReadAlarms).err(),
            Some(DispatchError::ReadOnly)
        );
        assert_eq!(
            handle
                .dispatch(SessionCommand::SetAutoStopTimer(AutoStopTimerSetting {
                    enabled: true,
                    duration_minutes: 30,
                }))
                .err(),
            Some(DispatchError::ReadOnly)
        );
        assert_eq!(
            handle
                .dispatch(SessionCommand::ApplyQuickPreset(QuickPresetValues {
                    equalizer: Some(curve()),
                    ..QuickPresetValues::default()
                }))
                .err(),
            Some(DispatchError::ReadOnly)
        );
        assert_eq!(
            handle.set_live_equalizer(curve()),
            Err(DispatchError::ReadOnly)
        );

        handle.close().await.expect("close the read-only link");
        assert_eq!(
            *commands.lock().expect("request trace"),
            IDENTITY_READ,
            "an explicit unknown identity must not probe state, and writes must not reach the transport"
        );
    }

    #[tokio::test(start_paused = true)]
    async fn incompatible_known_state_exposes_its_model_and_rejects_writes() {
        let (handle, commands) = start(VirtualIncompatibleA3954);
        let view = handle.confirmed_view().await.expect("read-only view");
        assert_eq!(
            view.connection,
            ConnectionState::Unidentified(UnidentifiedState {
                model: Some(ModelDriver::A3954),
                reason: UnidentifiedReason::IncompatibleState,
            })
        );
        assert_eq!(
            handle
                .dispatch(SessionCommand::SetSoundMode(SoundModeSetting::NORMAL))
                .err(),
            Some(DispatchError::ReadOnly)
        );
        assert_eq!(
            handle.set_live_equalizer(curve()),
            Err(DispatchError::ReadOnly)
        );

        handle.close().await.expect("close the read-only link");
        assert_eq!(
            *commands.lock().expect("request trace"),
            IDENTITY_AND_STATE_READS
        );
    }

    /// Regression: the review reproduced A3944 admitting a state with an added
    /// synthetic tail and the session writing to it. An unverified layout must
    /// stay read-only and must not send any outbound write.
    #[tokio::test(start_paused = true)]
    async fn an_extended_a3944_state_stays_read_only() {
        const A3944_STATE: &[u8] = include_bytes!("../../../data/a3944-state.bin");
        let mut body = A3944_STATE[9..A3944_STATE.len() - 1].to_vec();
        body.extend_from_slice(b"SYNTHETIC-TAIL");
        let state = encode_frame(Direction::Inbound, STATE_COMMAND, &body).expect("state frame");
        // The replay lists exactly the frames the session may send, so an
        // unexpected write panics and the recorded reads prove the rest.
        let replay = Replay(VecDeque::from([
            (
                encode_frame(Direction::Outbound, IDENTITY_COMMAND, &[]).expect("identity read"),
                None,
            ),
            (
                encode_frame(Direction::Outbound, STATE_COMMAND, &[]).expect("state read"),
                Some(state),
            ),
        ]));
        let handle = SessionRunner::start(
            replay,
            ConnectTarget {
                service: None,
                mac: RedactedMac::from_octets([0; 6]),
            },
        );
        let view = handle.confirmed_view().await.expect("read-only view");
        // An unverified layout is not a confirmed state: the session publishes a
        // read-only view instead of a ready device.
        assert!(
            matches!(view.connection, ConnectionState::Unidentified(_)),
            "an unverified layout must not become a ready device: {:?}",
            view.connection
        );
        assert_eq!(
            handle.set_live_equalizer(curve()),
            Err(DispatchError::ReadOnly)
        );
        assert_eq!(
            handle
                .dispatch(SessionCommand::ApplyQuickPreset(QuickPresetValues {
                    equalizer: Some(curve()),
                    ..QuickPresetValues::default()
                }))
                .err(),
            Some(DispatchError::ReadOnly)
        );

        handle.close().await.expect("close the read-only link");
    }

    fn curve() -> EqualizerSetting {
        EqualizerSetting {
            preset_id: 0xfefe,
            volume_adjustments: [0; 10],
        }
    }

    fn start<P>(provider: P) -> (SessionHandle, Arc<Mutex<Vec<[u8; 2]>>>)
    where
        P: TransportProvider,
    {
        let commands = Arc::new(Mutex::new(Vec::new()));
        let handle = SessionRunner::start(
            Recording {
                inner: provider,
                commands: Arc::clone(&commands),
            },
            ConnectTarget {
                mac: RedactedMac::from_octets([0; 6]),
                service: None,
            },
        );
        (handle, commands)
    }

    struct Recording<P> {
        inner: P,
        commands: Arc<Mutex<Vec<[u8; 2]>>>,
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
                    commands: Arc::clone(&self.commands),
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
        commands: Arc<Mutex<Vec<[u8; 2]>>>,
    }

    #[async_trait]
    impl LinkTx for RecordingTx {
        async fn send(&mut self, request: Bytes) -> Result<(), TransportError> {
            if let Some(command) = request.get(5..7) {
                self.commands
                    .lock()
                    .expect("request trace")
                    .push([command[0], command[1]]);
            }
            self.inner.send(request).await
        }

        async fn close(&mut self) {
            self.inner.close().await;
        }
    }
}

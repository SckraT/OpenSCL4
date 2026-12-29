#![forbid(unsafe_code)]

#[cfg(test)]
mod tests {
    use std::{
        sync::{Arc, Mutex},
        time::Duration,
    };

    use async_trait::async_trait;
    use bytes::Bytes;
    use openscl4_models::{
        A3116_AUTO_POWER_OFF_FIELD, A3116_EQUALIZER_BANDS, A3116_EQUALIZER_BANDS_COMMAND,
        A3116_EQUALIZER_PRESET, A3116_EQUALIZER_PRESET_COMMAND, A3116_POWER_OFF_COMMAND,
        A3116_VOICE_PROMPT_COMMAND, A3116_VOICE_PROMPT_READ_COMMAND, A3116_VOLUME_COMMAND,
        A3116_VOLUME_FIELD, AutoPowerOff, AutoPowerOffSetting, ModelError,
    };
    use openscl4_session::{
        CommandError, CommandOutcome, CommandResult, ConnectionState, DeviceState,
        EqualizerSetting, IoStage, ModelDriver, PendingCommand, ReconnectPolicy, SessionCommand,
        SessionError, SessionHandle, SessionRunner,
    };
    use openscl4_transport::{
        ConnectTarget, LinkRx, LinkTx, RedactedMac, TransportError, TransportLink,
        TransportProvider,
    };
    use openscl4_transport_mock::{MockDisconnect, VirtualA3116};
    use tokio::sync::mpsc;

    // Golden outbound frames from the legacy A3116 builders. The speaker's
    // frames carry no checksum: the length field counts the nine header bytes
    // and the body only.
    const CHECKSUMMED_IDENTITY_PROBE: &[u8] = b"\x08\xee\0\0\0\x01\x05\x0a\0\x06";
    const CHECKSUMMED_STATE_READ: &[u8] = b"\x08\xee\0\0\0\x01\x01\x0a\0\x02";
    const STATE_READ: &[u8] = b"\x08\xee\0\0\0\x01\x01\x09\0";
    const VOICE_PROMPT_READ: &[u8] = b"\x08\xee\0\0\0\x01\x10\x09\0";
    const VOLUME_WRITE: &[u8] = b"\x08\xee\0\0\0\x01\x81\x0a\0\x0c";
    const VOLUME_THREE_WRITE: &[u8] = b"\x08\xee\0\0\0\x01\x81\x0a\0\x03";
    const EQ_PRESET_WRITE: &[u8] = b"\x08\xee\0\0\0\x02\x81\x0a\0\x0f";
    const EQ_BANDS_WRITE: &[u8] = b"\x08\xee\0\0\0\x02\x83\x12\0\0\x01\x02\x03\x04\x05\x06\x07\x08";
    const VOICE_PROMPT_WRITE: &[u8] = b"\x08\xee\0\0\0\x01\x90\x0a\0\0";
    const AUTO_POWER_OFF_WRITE: &[u8] = b"\x08\xee\0\0\0\x01\x83\x0a\0\x04";
    const POWER_OFF: &[u8] = b"\x08\xee\0\0\0\x01\x85\x09\0";

    // The empty acknowledgement of each legacy write command, fixed in the
    // speaker's checksum-less framing.
    const VOLUME_ACK: &[u8] = b"\x09\xff\0\0\x01\x01\x81\x09\0";
    const EQ_PRESET_ACK: &[u8] = b"\x09\xff\0\0\x01\x02\x81\x09\0";
    const EQ_BANDS_ACK: &[u8] = b"\x09\xff\0\0\x01\x02\x83\x09\0";
    const VOICE_PROMPT_ACK: &[u8] = b"\x09\xff\0\0\x01\x01\x90\x09\0";
    const AUTO_POWER_OFF_ACK: &[u8] = b"\x09\xff\0\0\x01\x01\x83\x09\0";
    const POWER_OFF_ACK: &[u8] = b"\x09\xff\0\0\x01\x01\x85\x09\0";

    // Measured inbound frames from `core/data`: the state capture and both
    // targeted voice prompt replies.
    const CAPTURED_STATE: &[u8] = include_bytes!("../../../data/a3116-state.bin");
    const VOICE_PROMPT_ON_REPLY: &[u8] = include_bytes!("../../../data/a3116-voice-prompt-on.bin");
    const VOICE_PROMPT_OFF_REPLY: &[u8] =
        include_bytes!("../../../data/a3116-voice-prompt-off.bin");

    #[tokio::test(start_paused = true)]
    async fn reads_the_virtual_a3116_state_from_the_checksum_less_framing() {
        let frames = Arc::new(Mutex::new(Vec::new()));
        let handle = start(VirtualA3116, Arc::clone(&frames));
        let state = ready(&handle).await;
        assert_eq!(state.model, ModelDriver::A3116);
        assert_eq!(state.battery.device, Some(100));
        assert_eq!(state.battery_charging, Some(false));
        assert_eq!(state.volume, Some(7));
        assert_eq!(
            state.firmware_device.map(|firmware| firmware.to_string()),
            Some("38.39".to_owned())
        );
        assert_eq!(
            state.equalizer,
            Some(EqualizerSetting {
                preset_id: 255,
                volume_adjustments: [0, 10, 20, 30, 40, 0, -10, -20, -30, 0],
            })
        );
        assert_eq!(
            state.auto_power_off,
            Some(AutoPowerOff {
                enabled: true,
                duration: 1,
            })
        );
        assert_eq!(state.voice_prompt, Some(true));
        handle.close().await.expect("close the virtual link");

        assert_eq!(
            *frames.lock().expect("request trace"),
            vec![
                CHECKSUMMED_IDENTITY_PROBE.to_vec(),
                CHECKSUMMED_STATE_READ.to_vec(),
                STATE_READ.to_vec(),
                VOICE_PROMPT_READ.to_vec(),
            ]
        );
    }

    #[tokio::test(start_paused = true)]
    async fn writes_volume_and_confirms_it_from_a_fresh_state() {
        // The confirmation state is the captured body edited at the documented
        // volume offset; the responder never derives it from the request.
        let state_after = state_body_with(|body| body[A3116_VOLUME_FIELD] = 12);
        let (provider, frames) = FixedA3116::new(state_after, vec![(VOLUME_WRITE, VOLUME_ACK)]);
        let handle = SessionRunner::start(provider, target());
        ready(&handle).await;

        let outcome = wait(
            handle
                .dispatch(SessionCommand::SetVolume(12))
                .expect("queue the volume write"),
        )
        .await
        .expect("confirm the volume write");
        let CommandOutcome::Applied(state) = outcome else {
            panic!("the volume write was not applied");
        };
        assert_eq!(state.volume, Some(12));
        handle.close().await.expect("close the fixed link");

        assert_eq!(
            count(&frames, VOLUME_WRITE),
            1,
            "the write body is the legacy volume byte"
        );
        assert_eq!(
            count(&frames, STATE_READ),
            3,
            "initial read, write read-current and read-back"
        );
    }

    #[tokio::test(start_paused = true)]
    async fn writes_the_two_frame_equalizer_and_confirms_the_curve() {
        let requested = EqualizerSetting {
            preset_id: 15,
            volume_adjustments: [-60, -50, -40, -30, -20, -10, 0, 10, 20, 0],
        };
        // The captured state with the preset id and the nine band bytes of the
        // requested curve written at their documented offsets.
        let state_after = state_body_with(|body| {
            body[A3116_EQUALIZER_PRESET] = 15;
            body[A3116_EQUALIZER_BANDS].copy_from_slice(&[0, 1, 2, 3, 4, 5, 6, 7, 8]);
        });
        let (provider, frames) = FixedA3116::new(
            state_after,
            vec![
                (EQ_PRESET_WRITE, EQ_PRESET_ACK),
                (EQ_BANDS_WRITE, EQ_BANDS_ACK),
            ],
        );
        let handle = SessionRunner::start(provider, target());
        ready(&handle).await;

        let outcome = wait(
            handle
                .dispatch(SessionCommand::ApplyQuickPreset(
                    openscl4_session::QuickPresetValues {
                        equalizer: Some(requested),
                        ..openscl4_session::QuickPresetValues::default()
                    },
                ))
                .expect("queue the equalizer write"),
        )
        .await
        .expect("confirm the equalizer write");
        let CommandOutcome::Applied(state) = outcome else {
            panic!("the equalizer write was not applied");
        };
        assert_eq!(state.equalizer, Some(requested));
        handle.close().await.expect("close the fixed link");

        // The legacy state modifier sends the preset before the band block.
        let trace = frames.lock().expect("request trace").clone();
        let equalizer_frames: Vec<&[u8]> = trace
            .iter()
            .map(Vec::as_slice)
            .filter(|frame| {
                frame.get(5..7) == Some(A3116_EQUALIZER_PRESET_COMMAND.as_slice())
                    || frame.get(5..7) == Some(A3116_EQUALIZER_BANDS_COMMAND.as_slice())
            })
            .collect();
        assert_eq!(
            equalizer_frames,
            vec![EQ_PRESET_WRITE, EQ_BANDS_WRITE],
            "preset and band frames in the legacy order"
        );
    }

    #[tokio::test(start_paused = true)]
    async fn writes_the_voice_prompt_and_confirms_it_with_the_targeted_read() {
        // The flag is outside the bulk state: the targeted read answers with the
        // captured "on" frame during sync and the captured "off" frame after
        // the write.
        let state_after = state_body();
        let (provider, frames) =
            FixedA3116::new(state_after, vec![(VOICE_PROMPT_WRITE, VOICE_PROMPT_ACK)]);
        let handle = SessionRunner::start(provider, target());
        ready(&handle).await;

        let outcome = wait(
            handle
                .dispatch(SessionCommand::SetVoicePrompt(false))
                .expect("queue the voice prompt write"),
        )
        .await
        .expect("confirm the voice prompt write");
        let CommandOutcome::Applied(state) = outcome else {
            panic!("the voice prompt write was not applied");
        };
        assert_eq!(state.voice_prompt, Some(false));
        handle.close().await.expect("close the fixed link");

        assert_eq!(count(&frames, VOICE_PROMPT_WRITE), 1);
        // The initial sync read and the write read-back use the targeted read.
        let trace = frames.lock().expect("request trace").clone();
        let targeted_reads = trace
            .iter()
            .filter(|frame| frame.as_slice() == VOICE_PROMPT_READ)
            .count();
        assert_eq!(targeted_reads, 2, "the targeted flag is read back once");
    }

    #[tokio::test(start_paused = true)]
    async fn writes_the_auto_power_off_duration_and_confirms_it() {
        // The captured duration byte stays index zero-based on the wire: the
        // requested 60-minute entry is four.
        let state_after = state_body_with(|body| body[A3116_AUTO_POWER_OFF_FIELD] = 4);
        let (provider, frames) = FixedA3116::new(
            state_after,
            vec![(AUTO_POWER_OFF_WRITE, AUTO_POWER_OFF_ACK)],
        );
        let handle = SessionRunner::start(provider, target());
        ready(&handle).await;

        let outcome = wait(
            handle
                .dispatch(SessionCommand::SetAutoPowerOff(
                    AutoPowerOffSetting::Enabled(3),
                ))
                .expect("queue the auto power off write"),
        )
        .await
        .expect("confirm the auto power off write");
        let CommandOutcome::Applied(state) = outcome else {
            panic!("the auto power off write was not applied");
        };
        assert_eq!(
            state.auto_power_off,
            Some(AutoPowerOff {
                enabled: true,
                duration: 3,
            })
        );
        handle.close().await.expect("close the fixed link");
        assert_eq!(count(&frames, AUTO_POWER_OFF_WRITE), 1);
    }

    #[tokio::test(start_paused = true)]
    async fn power_off_is_accepted_on_the_acknowledgement_and_the_link_ends() {
        let (handle, frames, disconnect, connects) = start_disconnecting(ReconnectPolicy::External);
        let confirmed = ready(&handle).await;
        let attempts = connection_count(&connects);

        let outcome = wait(
            handle
                .dispatch(SessionCommand::PowerOff)
                .expect("queue the power off action"),
        )
        .await
        .expect("accept the power off action");
        assert_eq!(outcome, CommandOutcome::Accepted(confirmed));
        assert_eq!(count(&frames, POWER_OFF), 1);

        // The speaker loses its link after powering off; the session reports
        // the expected typed termination instead of a failure or a reconnect.
        trigger_disconnect(&disconnect);
        assert_eq!(
            terminal_connection(&handle).await,
            ConnectionState::PoweredOff
        );
        assert_eq!(
            connection_count(&connects),
            attempts,
            "the expected termination does not reconnect"
        );
        handle.close().await.expect("close the powered-off session");
    }

    #[tokio::test(start_paused = true)]
    async fn internal_policy_does_not_recover_after_the_confirmed_power_off() {
        let (handle, frames, disconnect, connects) = start_disconnecting(ReconnectPolicy::Internal);
        let confirmed = ready(&handle).await;
        let attempts = connection_count(&connects);

        let outcome = wait(
            handle
                .dispatch(SessionCommand::PowerOff)
                .expect("queue the power off action"),
        )
        .await
        .expect("accept the power off action");
        assert_eq!(outcome, CommandOutcome::Accepted(confirmed));
        assert_eq!(count(&frames, POWER_OFF), 1);
        // A confirmed power off no longer leaves the session ready for writes.
        let view = handle.subscribe();
        let connection = view.borrow().connection;
        assert_eq!(connection, ConnectionState::PoweringOff);

        trigger_disconnect(&disconnect);
        assert_eq!(
            terminal_connection(&handle).await,
            ConnectionState::PoweredOff
        );
        assert_eq!(
            connection_count(&connects),
            attempts,
            "the confirmed power off must not start the internal recovery"
        );
        handle.close().await.expect("close the powered-off session");
    }

    #[tokio::test(start_paused = true)]
    async fn a_lost_power_off_acknowledgement_is_not_reported_as_accepted() {
        let frames = Arc::new(Mutex::new(Vec::new()));
        let handle = SessionRunner::start(
            WithoutPowerOffAck {
                frames: Arc::clone(&frames),
            },
            target(),
        );
        ready(&handle).await;

        let result = wait(
            handle
                .dispatch(SessionCommand::PowerOff)
                .expect("queue the power off action"),
        )
        .await;
        assert_eq!(result, Err(CommandError::PowerOffUnconfirmed));
        // The state read proves the connection, but it cannot confirm the
        // action: the session stays ready instead of reporting a success.
        let view = handle.subscribe();
        let connection = view.borrow().connection;
        assert!(matches!(connection, ConnectionState::Ready(_)));
        assert_eq!(count(&frames, POWER_OFF), 1);
        handle.close().await.expect("close the virtual link");
    }

    #[tokio::test(start_paused = true)]
    async fn a_power_off_eof_after_send_keeps_the_original_disconnected_contract() {
        let frames = Arc::new(Mutex::new(Vec::new()));
        let handle = SessionRunner::start(
            PowerOffDisconnecting {
                frames: Arc::clone(&frames),
            },
            target(),
        );
        let confirmed = ready(&handle).await;

        let result = wait(
            handle
                .dispatch(SessionCommand::PowerOff)
                .expect("queue the power off action"),
        )
        .await;
        assert_eq!(
            result,
            Err(CommandError::Disconnected),
            "an A3116 power-off interrupted by EOF keeps its original Disconnected result"
        );
        assert_eq!(count(&frames, POWER_OFF), 1);
        let mut view = handle.subscribe();
        let failed = tokio::time::timeout(
            Duration::from_secs(2),
            view.wait_for(|view| matches!(view.connection, ConnectionState::Failed(_))),
        )
        .await
        .expect("the EOF is observed")
        .expect("the failed view is published");
        assert_eq!(
            failed.connection,
            ConnectionState::Failed(SessionError::Transport {
                stage: IoStage::Receive,
                error: TransportError::Disconnected,
            })
        );
        assert_eq!(
            failed.last_confirmed,
            Some(confirmed),
            "the power-off action is not recorded as a confirmed state change"
        );
        drop(failed);
        drop(view);
        tokio::time::sleep(Duration::from_secs(2)).await;
        assert_eq!(
            count(&frames, POWER_OFF),
            1,
            "the interrupted power-off frame is never retried automatically"
        );
        let _ = handle.close().await;
    }

    #[tokio::test(start_paused = true)]
    async fn power_off_without_a_link_end_terminates_after_a_bounded_wait() {
        // The fixed responder acknowledges `01 85` with an empty ACK and never
        // ends its link: the confirmed power off cannot wait for that end
        // forever, so its bounded wait must finish the session with a typed
        // outcome instead of leaving it in PoweringOff with no timer.
        let (provider, frames) = FixedA3116::new(state_body(), vec![(POWER_OFF, POWER_OFF_ACK)]);
        let handle = SessionRunner::start(provider, target());
        let confirmed = ready(&handle).await;

        let outcome = wait(
            handle
                .dispatch(SessionCommand::PowerOff)
                .expect("queue the power off action"),
        )
        .await
        .expect("accept the power off action");
        assert_eq!(outcome, CommandOutcome::Accepted(confirmed));
        assert_eq!(count(&frames, POWER_OFF), 1);

        let connection = terminal_connection(&handle).await;
        assert!(connection.is_terminal(), "the powering-off wait is bounded");
        assert_eq!(
            connection,
            ConnectionState::Failed(SessionError::Timeout(IoStage::Receive)),
            "the missing link end is a typed receive deadline, not a silent success"
        );
        assert_eq!(
            handle.close().await,
            Err(SessionError::Timeout(IoStage::Receive)),
            "closing a failed session reports its typed failure"
        );
    }

    #[tokio::test(start_paused = true)]
    async fn an_unexpected_link_loss_keeps_the_internal_recovery_policy() {
        let (handle, _frames, disconnect, _connects) =
            start_disconnecting(ReconnectPolicy::Internal);
        let confirmed = ready(&handle).await;

        // Without a confirmed power off the loss is unexpected and the normal
        // bounded recovery starts from the last confirmed snapshot.
        trigger_disconnect(&disconnect);
        let mut view = handle.subscribe();
        let reconnecting = tokio::time::timeout(
            Duration::from_secs(3),
            view.wait_for(|view| matches!(view.connection, ConnectionState::Reconnecting { .. })),
        )
        .await
        .expect("recovery deadline")
        .expect("recovery publication");
        assert_eq!(
            reconnecting.connection,
            ConnectionState::Reconnecting {
                last_confirmed: confirmed,
                reason: SessionError::Transport {
                    stage: IoStage::Receive,
                    error: TransportError::Disconnected,
                },
            }
        );
    }

    #[tokio::test(start_paused = true)]
    async fn firmware_before_38_39_has_no_voice_prompt_and_no_targeted_read() {
        let frames = Arc::new(Mutex::new(Vec::new()));
        let handle = start(VirtualA3116::with_old_firmware(), Arc::clone(&frames));
        let state = ready(&handle).await;
        assert_eq!(
            state.firmware_device.map(|firmware| firmware.to_string()),
            Some("00.99".to_owned())
        );
        assert_eq!(state.voice_prompt, None);

        let result = wait(
            handle
                .dispatch(SessionCommand::SetVoicePrompt(true))
                .expect("queue the rejected voice prompt write"),
        )
        .await;
        assert_eq!(
            result,
            Err(CommandError::Model(ModelError::InvalidVoicePromptWrite))
        );
        handle.close().await.expect("close the virtual link");

        assert_eq!(
            frames
                .lock()
                .expect("request trace")
                .iter()
                .filter(|frame| frame.get(5..7) == Some(A3116_VOICE_PROMPT_READ_COMMAND.as_slice()))
                .count(),
            0,
            "older firmware is not asked for the targeted flag"
        );
        assert_eq!(
            frames
                .lock()
                .expect("request trace")
                .iter()
                .filter(|frame| frame.get(5..7) == Some(A3116_VOICE_PROMPT_COMMAND.as_slice()))
                .count(),
            0,
            "an unavailable flag is rejected before transmission"
        );
    }

    #[tokio::test(start_paused = true)]
    async fn rejects_out_of_range_values_without_writing_them() {
        let frames = Arc::new(Mutex::new(Vec::new()));
        let handle = start(VirtualA3116, Arc::clone(&frames));
        ready(&handle).await;

        let result = wait(
            handle
                .dispatch(SessionCommand::SetVolume(openscl4_models::VOLUME_MAX + 1))
                .expect("queue the rejected volume"),
        )
        .await;
        assert_eq!(
            result,
            Err(CommandError::Model(ModelError::InvalidVolumeWrite))
        );
        let result = wait(
            handle
                .dispatch(SessionCommand::ApplyQuickPreset(
                    openscl4_session::QuickPresetValues {
                        equalizer: Some(EqualizerSetting {
                            preset_id: 0,
                            volume_adjustments: [5, 0, 0, 0, 0, 0, 0, 0, 0, 0],
                        }),
                        ..openscl4_session::QuickPresetValues::default()
                    },
                ))
                .expect("queue the rejected curve"),
        )
        .await;
        assert_eq!(
            result,
            Err(CommandError::Model(ModelError::InvalidEqualizerWrite))
        );
        handle.close().await.expect("close the virtual link");

        let trace = frames.lock().expect("request trace").clone();
        assert!(
            trace
                .iter()
                .all(|frame| frame.get(5..7) != Some(A3116_VOLUME_COMMAND.as_slice())),
            "the rejected volume was never written"
        );
    }

    #[tokio::test(start_paused = true)]
    async fn the_write_read_back_starts_from_fresh_state() {
        // Any write first reads the current state, then transmits the command,
        // then reads the state again. The trace shows that order for a volume
        // write: read, `01 81`, read.
        let state_after = state_body_with(|body| body[A3116_VOLUME_FIELD] = 3);
        let (provider, frames) =
            FixedA3116::new(state_after, vec![(VOLUME_THREE_WRITE, VOLUME_ACK)]);
        let handle = SessionRunner::start(provider, target());
        ready(&handle).await;
        wait(
            handle
                .dispatch(SessionCommand::SetVolume(3))
                .expect("queue the volume write"),
        )
        .await
        .expect("confirm the volume write");
        handle.close().await.expect("close the fixed link");

        let trace = frames.lock().expect("request trace").clone();
        let commands: Vec<[u8; 2]> = trace
            .iter()
            .filter_map(|frame| frame.get(5..7)?.try_into().ok())
            .collect();
        let volume_index = commands
            .iter()
            .position(|command| *command == A3116_VOLUME_COMMAND)
            .expect("the volume write");
        assert_eq!(commands[volume_index - 1], [0x01, 0x01]);
        assert_eq!(commands[volume_index + 1], [0x01, 0x01]);
    }

    async fn ready(handle: &SessionHandle) -> DeviceState {
        // The unavailable identity probe and the checksummed state probe each
        // take the reply deadline before the checksum-less framing is tried.
        let view = tokio::time::timeout(Duration::from_secs(10), handle.confirmed_view())
            .await
            .expect("sync deadline")
            .expect("confirmed state");
        let ConnectionState::Ready(state) = view.connection else {
            panic!("expected a confirmed A3116 state");
        };
        state
    }

    async fn wait(pending: PendingCommand) -> CommandResult {
        tokio::time::timeout(Duration::from_secs(10), pending.wait())
            .await
            .expect("command deadline")
    }

    async fn terminal_connection(handle: &SessionHandle) -> ConnectionState {
        let mut view = handle.subscribe();
        tokio::time::timeout(
            Duration::from_secs(3),
            view.wait_for(|view| view.connection.is_terminal()),
        )
        .await
        .expect("session termination deadline")
        .expect("session termination")
        .connection
    }

    fn target() -> ConnectTarget {
        ConnectTarget {
            service: None,
            mac: RedactedMac::from_octets([0; 6]),
        }
    }

    fn count(frames: &Arc<Mutex<Vec<Vec<u8>>>>, expected: &[u8]) -> usize {
        frames
            .lock()
            .expect("request trace")
            .iter()
            .filter(|frame| frame.as_slice() == expected)
            .count()
    }

    fn start<P: TransportProvider>(provider: P, frames: Arc<Mutex<Vec<Vec<u8>>>>) -> SessionHandle {
        SessionRunner::start(
            Recording {
                inner: provider,
                frames,
            },
            target(),
        )
    }

    /// A session over a virtual A3116 with its request trace, disconnect handle
    /// and provider connection count.
    type DisconnectingSession = (
        SessionHandle,
        Arc<Mutex<Vec<Vec<u8>>>>,
        Arc<Mutex<Option<MockDisconnect>>>,
        Arc<Mutex<usize>>,
    );

    fn start_disconnecting(policy: ReconnectPolicy) -> DisconnectingSession {
        let frames = Arc::new(Mutex::new(Vec::new()));
        let disconnect = Arc::new(Mutex::new(None));
        let connects = Arc::new(Mutex::new(0));
        let handle = SessionRunner::start_with_policy(
            DisconnectingA3116 {
                frames: Arc::clone(&frames),
                disconnect: Arc::clone(&disconnect),
                connects: Arc::clone(&connects),
            },
            target(),
            policy,
        );
        (handle, frames, disconnect, connects)
    }

    fn trigger_disconnect(disconnect: &Arc<Mutex<Option<MockDisconnect>>>) {
        disconnect
            .lock()
            .expect("disconnect handle")
            .as_ref()
            .expect("the virtual link exists")
            .disconnect();
    }

    fn connection_count(connects: &Arc<Mutex<usize>>) -> usize {
        *connects.lock().expect("connection count")
    }

    /// The 36-byte state body of the captured A3116 pilot frame.
    fn state_body() -> Vec<u8> {
        assert_eq!(CAPTURED_STATE.len(), 45, "the captured A3116 state frame");
        CAPTURED_STATE[9..].to_vec()
    }

    /// Applies one edit to documented offsets of the captured state body.
    fn state_body_with(edit: impl FnOnce(&mut [u8])) -> Vec<u8> {
        let mut body = state_body();
        edit(&mut body);
        body
    }

    /// Wraps a state body in the checksum-less inbound state frame.
    fn state_frame(body: &[u8]) -> Vec<u8> {
        let length = u16::try_from(9 + body.len()).expect("A3116 state frame length");
        let mut frame = vec![0x09, 0xff, 0x00, 0x00, 0x01, 0x01, 0x01];
        frame.extend_from_slice(&length.to_le_bytes());
        frame.extend_from_slice(body);
        frame
    }

    struct Recording<P> {
        inner: P,
        frames: Arc<Mutex<Vec<Vec<u8>>>>,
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
        frames: Arc<Mutex<Vec<Vec<u8>>>>,
    }

    #[async_trait]
    impl LinkTx for RecordingTx {
        async fn send(&mut self, request: Bytes) -> Result<(), TransportError> {
            self.frames
                .lock()
                .expect("request trace")
                .push(request.to_vec());
            self.inner.send(request).await
        }

        async fn close(&mut self) {
            self.inner.close().await;
        }
    }

    /// An A3116 link that answers from fixed captured frames and legacy golden
    /// write frames.
    ///
    /// The responder never derives its state from the request under test: the
    /// "after" state is a captured body edited at its documented offsets, and
    /// each write is confirmed only by the fixed acknowledgement of the exact
    /// golden frame.
    struct FixedA3116 {
        frames: Arc<Mutex<Vec<Vec<u8>>>>,
        script: Arc<Mutex<FixedScript>>,
    }

    impl FixedA3116 {
        fn new(
            state_after: Vec<u8>,
            writes: Vec<(&'static [u8], &'static [u8])>,
        ) -> (Self, Arc<Mutex<Vec<Vec<u8>>>>) {
            let frames = Arc::new(Mutex::new(Vec::new()));
            let script = FixedScript {
                state_before: state_frame(&state_body()),
                state_after: state_frame(&state_after),
                writes: writes
                    .into_iter()
                    .map(|(request, reply)| FixedWrite {
                        request: request.to_vec(),
                        reply: reply.to_vec(),
                    })
                    .collect(),
                next_write: 0,
            };
            (
                Self {
                    frames: Arc::clone(&frames),
                    script: Arc::new(Mutex::new(script)),
                },
                frames,
            )
        }
    }

    struct FixedScript {
        state_before: Vec<u8>,
        state_after: Vec<u8>,
        writes: Vec<FixedWrite>,
        next_write: usize,
    }

    struct FixedWrite {
        request: Vec<u8>,
        reply: Vec<u8>,
    }

    impl FixedScript {
        fn reply(&mut self, request: &[u8]) -> Option<Vec<u8>> {
            if request == STATE_READ {
                return Some(self.state().to_vec());
            }
            if request == VOICE_PROMPT_READ {
                return Some(
                    if self.next_write == self.writes.len() {
                        VOICE_PROMPT_OFF_REPLY
                    } else {
                        VOICE_PROMPT_ON_REPLY
                    }
                    .to_vec(),
                );
            }
            let write = self.writes.get(self.next_write)?;
            if write.request.as_slice() != request {
                return None;
            }
            self.next_write += 1;
            Some(write.reply.clone())
        }

        fn state(&self) -> &[u8] {
            if self.next_write == self.writes.len() {
                &self.state_after
            } else {
                &self.state_before
            }
        }
    }

    #[async_trait]
    impl TransportProvider for FixedA3116 {
        async fn connect(
            &self,
            _target: &ConnectTarget,
        ) -> Result<Box<dyn TransportLink>, TransportError> {
            let (replies, received) = mpsc::unbounded_channel();
            Ok(Box::new(FixedLink {
                tx: FixedTx {
                    replies: Some(replies),
                    script: Arc::clone(&self.script),
                    frames: Arc::clone(&self.frames),
                },
                rx: FixedRx { received },
            }))
        }
    }

    struct FixedLink {
        tx: FixedTx,
        rx: FixedRx,
    }

    impl TransportLink for FixedLink {
        fn split(self: Box<Self>) -> (Box<dyn LinkTx>, Box<dyn LinkRx>) {
            (Box::new(self.tx), Box::new(self.rx))
        }
    }

    struct FixedTx {
        replies: Option<mpsc::UnboundedSender<Bytes>>,
        script: Arc<Mutex<FixedScript>>,
        frames: Arc<Mutex<Vec<Vec<u8>>>>,
    }

    #[async_trait]
    impl LinkTx for FixedTx {
        async fn send(&mut self, request: Bytes) -> Result<(), TransportError> {
            let Some(replies) = self.replies.as_ref() else {
                return Err(TransportError::Closed);
            };
            self.frames
                .lock()
                .expect("request trace")
                .push(request.to_vec());
            let reply = self
                .script
                .lock()
                .expect("fixed reply script")
                .reply(&request);
            if let Some(reply) = reply {
                replies
                    .send(reply.into())
                    .map_err(|_| TransportError::Closed)?;
            }
            Ok(())
        }

        async fn close(&mut self) {
            self.replies = None;
        }
    }

    struct FixedRx {
        received: mpsc::UnboundedReceiver<Bytes>,
    }

    #[async_trait]
    impl LinkRx for FixedRx {
        async fn recv(&mut self) -> Result<Bytes, TransportError> {
            self.received.recv().await.ok_or(TransportError::Closed)
        }
    }

    struct DisconnectingA3116 {
        frames: Arc<Mutex<Vec<Vec<u8>>>>,
        disconnect: Arc<Mutex<Option<MockDisconnect>>>,
        connects: Arc<Mutex<usize>>,
    }

    #[async_trait]
    impl TransportProvider for DisconnectingA3116 {
        async fn connect(
            &self,
            _target: &ConnectTarget,
        ) -> Result<Box<dyn TransportLink>, TransportError> {
            *self.connects.lock().expect("connection count") += 1;
            let (link, disconnect) = VirtualA3116.connect_with_disconnect();
            *self.disconnect.lock().expect("disconnect handle") = Some(disconnect);
            let (tx, rx) = link.split();
            Ok(Box::new(RecordingLink {
                tx: RecordingTx {
                    inner: tx,
                    frames: Arc::clone(&self.frames),
                },
                rx,
            }))
        }
    }

    /// A virtual A3116 that never acknowledges the power-off action.
    struct WithoutPowerOffAck {
        frames: Arc<Mutex<Vec<Vec<u8>>>>,
    }

    #[async_trait]
    impl TransportProvider for WithoutPowerOffAck {
        async fn connect(
            &self,
            target: &ConnectTarget,
        ) -> Result<Box<dyn TransportLink>, TransportError> {
            let link = VirtualA3116.connect(target).await?;
            let (tx, rx) = link.split();
            Ok(Box::new(FilteredLink {
                tx: RecordingTx {
                    inner: tx,
                    frames: Arc::clone(&self.frames),
                },
                rx: WithoutPowerOffAckRx(rx),
            }))
        }
    }

    struct FilteredLink {
        tx: RecordingTx,
        rx: WithoutPowerOffAckRx,
    }

    impl TransportLink for FilteredLink {
        fn split(self: Box<Self>) -> (Box<dyn LinkTx>, Box<dyn LinkRx>) {
            (Box::new(self.tx), Box::new(self.rx))
        }
    }

    struct WithoutPowerOffAckRx(Box<dyn LinkRx>);

    #[async_trait]
    impl LinkRx for WithoutPowerOffAckRx {
        async fn recv(&mut self) -> Result<Bytes, TransportError> {
            loop {
                let chunk = self.0.recv().await?;
                if chunk.get(5..7) == Some(A3116_POWER_OFF_COMMAND.as_slice()) {
                    continue;
                }
                return Ok(chunk);
            }
        }
    }

    struct PowerOffDisconnecting {
        frames: Arc<Mutex<Vec<Vec<u8>>>>,
    }

    #[async_trait]
    impl TransportProvider for PowerOffDisconnecting {
        async fn connect(
            &self,
            _target: &ConnectTarget,
        ) -> Result<Box<dyn TransportLink>, TransportError> {
            let (link, disconnect) = VirtualA3116.connect_with_disconnect();
            let (tx, rx) = link.split();
            Ok(Box::new(PowerOffDisconnectingLink {
                tx: PowerOffDisconnectingTx {
                    inner: tx,
                    frames: Arc::clone(&self.frames),
                    disconnect,
                },
                rx,
            }))
        }
    }

    struct PowerOffDisconnectingLink {
        tx: PowerOffDisconnectingTx,
        rx: Box<dyn LinkRx>,
    }

    impl TransportLink for PowerOffDisconnectingLink {
        fn split(self: Box<Self>) -> (Box<dyn LinkTx>, Box<dyn LinkRx>) {
            (Box::new(self.tx), self.rx)
        }
    }

    struct PowerOffDisconnectingTx {
        inner: Box<dyn LinkTx>,
        frames: Arc<Mutex<Vec<Vec<u8>>>>,
        disconnect: MockDisconnect,
    }

    #[async_trait]
    impl LinkTx for PowerOffDisconnectingTx {
        async fn send(&mut self, request: Bytes) -> Result<(), TransportError> {
            let is_power_off = request.get(5..7) == Some(A3116_POWER_OFF_COMMAND.as_slice());
            if is_power_off {
                self.frames
                    .lock()
                    .expect("request trace")
                    .push(request.to_vec());
            }
            let result = self.inner.send(request).await;
            if is_power_off {
                self.disconnect.disconnect();
            }
            result
        }

        async fn close(&mut self) {
            self.inner.close().await;
        }
    }
}

//! P2 (#470/#478): an A3955 `12 81` write whose confirmation is interrupted by
//! the end of the link is typed by what the session can prove reached the
//! transport. A write that was actually sent is `Unconfirmed(failure)` with the
//! exact link cause; a write that never left is `Disconnected`; a command that
//! was already acknowledged stays `Accepted` and the connection changes on its
//! own.

#![forbid(unsafe_code)]

#[cfg(test)]
mod tests {
    use std::{
        sync::{
            Arc, Mutex,
            atomic::{AtomicBool, AtomicUsize, Ordering},
        },
        time::Duration,
    };

    use async_trait::async_trait;
    use bytes::Bytes;
    use openscl4_models::{DeviceState, ImmersiveExperience, ModelDriver};
    use openscl4_session::{
        CommandError, CommandOutcome, ConnectionState, IoStage, ReconnectPolicy, SessionCommand,
        SessionError, SessionHandle, SessionRunner,
    };
    use openscl4_transport::{
        ConnectTarget, LinkRx, LinkTx, RedactedMac, TransportError, TransportLink,
        TransportProvider,
    };
    use openscl4_transport_mock::{VirtualA3947, VirtualA3955};

    const IMMERSIVE_EXPERIENCE_COMMAND: [u8; 2] = [0x12, 0x81];
    const STATE_COMMAND: [u8; 2] = [0x01, 0x01];

    #[derive(Clone, Copy, PartialEq, Eq)]
    enum Fault {
        /// Return the transport error from the receive side as soon as the
        /// matching command has been handed to the virtual device.
        AfterSend,
        /// Deliver the matching inbound acknowledgement, then fail the next
        /// receive. The command completes before the connection does.
        AfterAck,
        /// Swallow the matching acknowledgement while keeping the link open.
        DropAck,
    }

    struct FaultControl {
        armed: AtomicBool,
        frames: Mutex<Vec<Vec<u8>>>,
    }

    impl FaultControl {
        fn new() -> Arc<Self> {
            Arc::new(Self {
                armed: AtomicBool::new(false),
                frames: Mutex::new(Vec::new()),
            })
        }

        fn arm(&self) {
            self.armed.store(true, Ordering::SeqCst);
        }

        fn frames(&self) -> Vec<Vec<u8>> {
            self.frames.lock().expect("the frame recorder").clone()
        }

        fn bodies(&self, command: [u8; 2]) -> Vec<Vec<u8>> {
            self.frames()
                .iter()
                .filter(|frame| frame.get(5..7) == Some(command.as_slice()))
                .map(|frame| frame[9..frame.len() - 1].to_vec())
                .collect()
        }

        fn sent(&self, command: [u8; 2], body: &[u8]) -> bool {
            self.bodies(command).iter().any(|recorded| recorded == body)
        }
    }

    struct FaultProvider<P> {
        inner: P,
        fault: Fault,
        command: [u8; 2],
        error: TransportError,
        control: Arc<FaultControl>,
    }

    impl<P> FaultProvider<P> {
        fn new(
            inner: P,
            fault: Fault,
            command: [u8; 2],
            error: TransportError,
        ) -> (Self, Arc<FaultControl>) {
            let control = FaultControl::new();
            (
                Self {
                    inner,
                    fault,
                    command,
                    error,
                    control: Arc::clone(&control),
                },
                control,
            )
        }
    }

    #[async_trait]
    impl<P: TransportProvider> TransportProvider for FaultProvider<P> {
        async fn connect(
            &self,
            target: &ConnectTarget,
        ) -> Result<Box<dyn TransportLink>, TransportError> {
            let inner = self.inner.connect(target).await?;
            let (tx, rx) = inner.split();
            let (trigger, trigger_rx) = tokio::sync::watch::channel(false);
            Ok(Box::new(FaultLink {
                tx: FaultTx {
                    inner: tx,
                    fault: self.fault,
                    command: self.command,
                    trigger,
                    control: Arc::clone(&self.control),
                },
                rx: FaultRx {
                    inner: rx,
                    fault: self.fault,
                    command: self.command,
                    error: self.error,
                    trigger: trigger_rx,
                    saw_ack: false,
                    control: Arc::clone(&self.control),
                },
            }))
        }
    }

    struct FaultLink {
        tx: FaultTx,
        rx: FaultRx,
    }

    impl TransportLink for FaultLink {
        fn split(self: Box<Self>) -> (Box<dyn LinkTx>, Box<dyn LinkRx>) {
            (Box::new(self.tx), Box::new(self.rx))
        }
    }

    struct FaultTx {
        inner: Box<dyn LinkTx>,
        fault: Fault,
        command: [u8; 2],
        trigger: tokio::sync::watch::Sender<bool>,
        control: Arc<FaultControl>,
    }

    #[async_trait]
    impl LinkTx for FaultTx {
        async fn send(&mut self, data: Bytes) -> Result<(), TransportError> {
            self.control
                .frames
                .lock()
                .expect("the frame recorder")
                .push(data.to_vec());
            let command = data.get(5..7).and_then(|bytes| bytes.try_into().ok());
            let result = self.inner.send(data).await;
            if result.is_ok()
                && self.fault == Fault::AfterSend
                && command == Some(self.command)
                && self.control.armed.swap(false, Ordering::SeqCst)
            {
                let _ = self.trigger.send(true);
            }
            result
        }

        async fn close(&mut self) {
            self.inner.close().await;
        }
    }

    struct FaultRx {
        inner: Box<dyn LinkRx>,
        fault: Fault,
        command: [u8; 2],
        error: TransportError,
        trigger: tokio::sync::watch::Receiver<bool>,
        saw_ack: bool,
        control: Arc<FaultControl>,
    }

    impl FaultRx {
        fn matching_ack(data: &[u8], command: [u8; 2]) -> bool {
            data.len() >= 10 && data[4] == 1 && data.get(5..7) == Some(command.as_slice())
        }
    }

    #[async_trait]
    impl LinkRx for FaultRx {
        async fn recv(&mut self) -> Result<Bytes, TransportError> {
            match self.fault {
                Fault::AfterSend => {
                    if *self.trigger.borrow() {
                        return Err(self.error);
                    }
                    tokio::select! {
                        biased;
                        _ = self.trigger.changed() => Err(self.error),
                        result = self.inner.recv() => result,
                    }
                }
                Fault::AfterAck => {
                    if self.saw_ack && self.control.armed.swap(false, Ordering::SeqCst) {
                        return Err(self.error);
                    }
                    let data = self.inner.recv().await?;
                    if self.control.armed.load(Ordering::SeqCst)
                        && Self::matching_ack(&data, self.command)
                    {
                        self.saw_ack = true;
                    }
                    Ok(data)
                }
                Fault::DropAck => loop {
                    let data = self.inner.recv().await?;
                    if self.control.armed.load(Ordering::SeqCst)
                        && Self::matching_ack(&data, self.command)
                        && self.control.armed.swap(false, Ordering::SeqCst)
                    {
                        continue;
                    }
                    return Ok(data);
                },
            }
        }
    }

    #[tokio::test(start_paused = true)]
    async fn eof_after_sent_immersive_write_is_unconfirmed_disconnected() {
        let (provider, control) = FaultProvider::new(
            VirtualA3955,
            Fault::AfterSend,
            IMMERSIVE_EXPERIENCE_COMMAND,
            TransportError::Disconnected,
        );
        let handle = SessionRunner::start(provider, target());
        let baseline = ready(&handle).await;
        control.arm();

        let result = wait(
            handle
                .dispatch(SessionCommand::SetImmersiveExperience(
                    ImmersiveExperience::MovieMode,
                ))
                .expect("queue the immersive action"),
        )
        .await;
        assert_eq!(
            result,
            Err(CommandError::Unconfirmed(SessionError::Transport {
                stage: IoStage::Receive,
                error: TransportError::Disconnected,
            })),
            "a sent write whose ACK is interrupted by EOF must be Unconfirmed with the link cause"
        );
        assert_eq!(
            control.bodies(IMMERSIVE_EXPERIENCE_COMMAND),
            vec![vec![0x02]],
            "the 12 81 frame left once before EOF and was never repeated"
        );
        assert!(matches!(
            handle.confirmed_view().await,
            Err(SessionError::Transport {
                stage: IoStage::Receive,
                error: TransportError::Disconnected,
            })
        ));
        let view = handle.subscribe();
        let view = view.borrow().clone();
        assert_eq!(
            view.last_confirmed.as_ref(),
            Some(&baseline),
            "the last confirmed state stays the pre-write baseline when EOF interrupts the ACK"
        );
    }

    #[tokio::test(start_paused = true)]
    async fn exact_closed_disconnected_and_io_after_the_sent_write_are_preserved() {
        for error in [
            TransportError::Closed,
            TransportError::Disconnected,
            TransportError::Io,
        ] {
            let (provider, control) = FaultProvider::new(
                VirtualA3955,
                Fault::AfterSend,
                IMMERSIVE_EXPERIENCE_COMMAND,
                error,
            );
            let handle = SessionRunner::start(provider, target());
            let baseline = ready(&handle).await;
            control.arm();
            let result = wait(
                handle
                    .dispatch(SessionCommand::SetImmersiveExperience(
                        ImmersiveExperience::MovieMode,
                    ))
                    .expect("queue the immersive action"),
            )
            .await;
            assert_eq!(
                result,
                Err(CommandError::Unconfirmed(SessionError::Transport {
                    stage: IoStage::Receive,
                    error,
                })),
                "{error:?}: the sent write keeps the exact transport cause as Unconfirmed"
            );
            assert_eq!(
                control.bodies(IMMERSIVE_EXPERIENCE_COMMAND),
                vec![vec![0x02]],
                "{error:?}: the action frame left once and was never repeated"
            );
            assert_eq!(
                handle.confirmed_view().await,
                Err(SessionError::Transport {
                    stage: IoStage::Receive,
                    error,
                }),
                "{error:?}: the connection fails with the same exact cause"
            );
            let view = handle.subscribe();
            let view = view.borrow().clone();
            assert_eq!(
                view.last_confirmed.as_ref(),
                Some(&baseline),
                "{error:?}: the last confirmed state stays the pre-write baseline when the sent write loses its ACK"
            );
        }
    }

    #[tokio::test(start_paused = true)]
    async fn eof_before_the_immersive_write_is_sent_stays_disconnected() {
        // The fresh state pre-read is sent after the command is accepted, but
        // the 12 81 write has not been transmitted when the link ends.
        let (provider, control) = FaultProvider::new(
            VirtualA3955,
            Fault::AfterSend,
            STATE_COMMAND,
            TransportError::Disconnected,
        );
        let handle = SessionRunner::start(provider, target());
        ready(&handle).await;
        let startup_state_reads = control.bodies(STATE_COMMAND).len();
        control.arm();
        let result = wait(
            handle
                .dispatch(SessionCommand::SetImmersiveExperience(
                    ImmersiveExperience::MovieMode,
                ))
                .expect("queue the immersive action"),
        )
        .await;
        assert_eq!(
            result,
            Err(CommandError::Disconnected),
            "EOF before the 12 81 write left stays the pre-send Disconnected result, not Unconfirmed"
        );
        assert!(
            control.bodies(IMMERSIVE_EXPERIENCE_COMMAND).is_empty(),
            "no 12 81 frame reached the transport before EOF"
        );
        assert_eq!(
            control.bodies(STATE_COMMAND).len(),
            startup_state_reads + 1,
            "only the fresh pre-read left before EOF"
        );
        assert!(
            control.bodies(STATE_COMMAND).iter().all(Vec::is_empty),
            "the state commands carried no body"
        );
    }

    #[tokio::test(start_paused = true)]
    async fn eof_after_the_acknowledged_write_keeps_accepted_and_fails_only_the_connection() {
        let (provider, control) = FaultProvider::new(
            VirtualA3955,
            Fault::AfterAck,
            IMMERSIVE_EXPERIENCE_COMMAND,
            TransportError::Disconnected,
        );
        let handle = SessionRunner::start(provider, target());
        let baseline = ready(&handle).await;
        control.arm();
        let result = wait(
            handle
                .dispatch(SessionCommand::SetImmersiveExperience(
                    ImmersiveExperience::MovieMode,
                ))
                .expect("queue the immersive action"),
        )
        .await;
        assert_eq!(
            result,
            Ok(CommandOutcome::Accepted(baseline)),
            "the acknowledged 12 81 write stays Accepted when the link ends afterwards"
        );
        assert_eq!(
            handle.confirmed_view().await,
            Err(SessionError::Transport {
                stage: IoStage::Receive,
                error: TransportError::Disconnected,
            }),
            "the connection failure after the ACK is reported independently"
        );
        tokio::time::sleep(Duration::from_millis(250)).await;
        assert_eq!(
            control.bodies(IMMERSIVE_EXPERIENCE_COMMAND),
            vec![vec![0x02]],
            "the accepted action is never repeated after the connection ends"
        );
    }

    #[tokio::test(start_paused = true)]
    async fn a_lost_ack_without_disconnect_is_unconfirmed_timeout_and_the_link_stays_ready() {
        let (provider, control) = FaultProvider::new(
            VirtualA3955,
            Fault::DropAck,
            IMMERSIVE_EXPERIENCE_COMMAND,
            TransportError::Disconnected,
        );
        let handle = SessionRunner::start(provider, target());
        let baseline = ready(&handle).await;
        control.arm();
        let result = wait(
            handle
                .dispatch(SessionCommand::SetImmersiveExperience(
                    ImmersiveExperience::MovieMode,
                ))
                .expect("queue the immersive action"),
        )
        .await;
        assert_eq!(
            result,
            Err(CommandError::Unconfirmed(SessionError::Timeout(
                IoStage::Receive
            ))),
            "a missed ACK without a link loss is the receive timeout as Unconfirmed"
        );
        let view = handle.confirmed_view().await.expect("confirmed view");
        assert_eq!(
            view.connection,
            ConnectionState::Ready(baseline),
            "the link remains usable after the missed ACK"
        );
        tokio::time::sleep(Duration::from_millis(250)).await;
        assert_eq!(
            control.bodies(IMMERSIVE_EXPERIENCE_COMMAND),
            vec![vec![0x02]],
            "the missed ACK is not retried automatically"
        );
        let retried = wait(
            handle
                .dispatch(SessionCommand::SetImmersiveExperience(
                    ImmersiveExperience::GamingMode,
                ))
                .expect("queue a fresh explicit action after the ambiguous timeout"),
        )
        .await;
        assert_eq!(
            retried,
            Err(CommandError::AcknowledgementAmbiguous {
                command: IMMERSIVE_EXPERIENCE_COMMAND,
            }),
            "the still-ready link cannot attribute another 12 81 ACK after the lost one: the explicit retry is refused before its write frame"
        );
        assert_eq!(
            control.bodies(IMMERSIVE_EXPERIENCE_COMMAND),
            vec![vec![0x02]],
            "the refused explicit retry adds no write frame and never replays the first action"
        );
    }

    #[tokio::test(start_paused = true)]
    async fn closing_the_session_while_awaiting_the_ack_is_unconfirmed_closed() {
        let (provider, control) = FaultProvider::new(
            VirtualA3955,
            Fault::DropAck,
            IMMERSIVE_EXPERIENCE_COMMAND,
            TransportError::Disconnected,
        );
        let handle = SessionRunner::start(provider, target());
        ready(&handle).await;
        control.arm();
        let pending = handle
            .dispatch(SessionCommand::SetImmersiveExperience(
                ImmersiveExperience::MovieMode,
            ))
            .expect("queue the immersive action");
        wait_for_body(&control, IMMERSIVE_EXPERIENCE_COMMAND, &[0x02]).await;
        handle
            .close()
            .await
            .expect("the explicit close ends cleanly");
        assert_eq!(
            wait(pending).await,
            Err(CommandError::Unconfirmed(SessionError::Closed)),
            "closing while the sent 12 81 awaits its ACK is Unconfirmed(Closed), not a clean success"
        );
        tokio::time::sleep(Duration::from_millis(250)).await;
        assert_eq!(
            control.bodies(IMMERSIVE_EXPERIENCE_COMMAND),
            vec![vec![0x02]],
            "the close never repeats the sent action"
        );
    }

    #[tokio::test(start_paused = true)]
    async fn internal_reconnect_keeps_the_sent_write_unconfirmed_and_drops_the_queued_command_without_replay()
     {
        let (provider, control) = FaultProvider::new(
            VirtualA3955,
            Fault::AfterSend,
            IMMERSIVE_EXPERIENCE_COMMAND,
            TransportError::Disconnected,
        );
        let handle =
            SessionRunner::start_with_policy(provider, target(), ReconnectPolicy::Internal);
        let baseline = ready(&handle).await;
        let first_generation = handle
            .confirmed_view()
            .await
            .expect("initial view")
            .generation;
        control.arm();
        let active = handle
            .dispatch(SessionCommand::SetImmersiveExperience(
                ImmersiveExperience::MovieMode,
            ))
            .expect("queue the active action");
        let queued = handle
            .dispatch(SessionCommand::SetImmersiveExperience(
                ImmersiveExperience::GamingMode,
            ))
            .expect("queue the action behind it");
        assert_eq!(
            wait(active).await,
            Err(CommandError::Unconfirmed(SessionError::Transport {
                stage: IoStage::Receive,
                error: TransportError::Disconnected,
            })),
            "the active sent write keeps its typed Unconfirmed(Disconnected) through internal reconnect"
        );
        assert_eq!(
            wait(queued).await,
            Err(CommandError::Disconnected),
            "the queued command never left the old connection, so it stays pre-send Disconnected"
        );
        let recovered = wait_for_generation_ready(&handle, first_generation).await;
        assert_eq!(
            recovered.connection,
            ConnectionState::Ready(baseline),
            "the reconnected device synchronizes its own confirmed state"
        );
        assert_eq!(
            control.bodies(IMMERSIVE_EXPERIENCE_COMMAND),
            vec![vec![0x02]],
            "neither the interrupted nor the queued action is replayed on the new connection"
        );
        let explicit = wait(
            handle
                .dispatch(SessionCommand::SetImmersiveExperience(
                    ImmersiveExperience::GamingMode,
                ))
                .expect("queue a fresh explicit action after recovery"),
        )
        .await;
        assert_eq!(
            explicit,
            Ok(CommandOutcome::Accepted(baseline)),
            "a fresh explicit action is accepted on the recovered link"
        );
        assert_eq!(
            control.bodies(IMMERSIVE_EXPERIENCE_COMMAND),
            vec![vec![0x02], vec![0x01]],
            "only the explicit post-recovery action adds one frame"
        );
    }

    #[tokio::test(start_paused = true)]
    async fn internal_reconnect_to_another_device_never_replays_or_confirms_the_old_write() {
        let (provider, control) = FaultProvider::new(
            VirtualA3955,
            Fault::AfterSend,
            IMMERSIVE_EXPERIENCE_COMMAND,
            TransportError::Disconnected,
        );
        let switching = SwitchAfterFirst::new(provider, VirtualA3947);
        let second_frames = Arc::clone(&switching.second_frames);
        let handle =
            SessionRunner::start_with_policy(switching, target(), ReconnectPolicy::Internal);
        let first_state = ready(&handle).await;
        assert_eq!(first_state.model, ModelDriver::A3955);
        let first_generation = handle
            .confirmed_view()
            .await
            .expect("initial view")
            .generation;
        control.arm();
        let pending = handle
            .dispatch(SessionCommand::SetImmersiveExperience(
                ImmersiveExperience::MovieMode,
            ))
            .expect("queue the action");
        assert_eq!(
            wait(pending).await,
            Err(CommandError::Unconfirmed(SessionError::Transport {
                stage: IoStage::Receive,
                error: TransportError::Disconnected,
            })),
            "the old device's interruption keeps its exact cause even when another device replaces it"
        );
        let recovered = wait_for_generation_ready(&handle, first_generation).await;
        let ConnectionState::Ready(second_state) = recovered.connection else {
            panic!("the replacement connection is ready");
        };
        assert_eq!(
            second_state.model,
            ModelDriver::A3947,
            "the recovery connected to a different device"
        );
        assert_eq!(
            control.bodies(IMMERSIVE_EXPERIENCE_COMMAND),
            vec![vec![0x02]],
            "the old write reached only the old device and was never sent again"
        );
        assert!(
            !second_frames
                .lock()
                .expect("the second device frame recorder")
                .iter()
                .any(|frame| frame.get(5..7) == Some(IMMERSIVE_EXPERIENCE_COMMAND.as_slice())),
            "the replacement device never receives the old device's 12 81 write"
        );
    }

    async fn wait_for_body(control: &FaultControl, command: [u8; 2], body: &[u8]) {
        for _ in 0..100 {
            if control.sent(command, body) {
                return;
            }
            tokio::time::sleep(Duration::from_millis(1)).await;
        }
        panic!("the expected {command:02x?} frame was never sent");
    }

    async fn wait_for_generation_ready(
        handle: &SessionHandle,
        first_generation: u64,
    ) -> Arc<openscl4_session::SessionView> {
        let mut view = handle.subscribe();
        tokio::time::timeout(
            Duration::from_secs(5),
            view.wait_for(|view| {
                view.generation > first_generation
                    && matches!(view.connection, ConnectionState::Ready(_))
            }),
        )
        .await
        .expect("recovery deadline")
        .expect("recovered view")
        .clone()
    }

    /// Serves one provider for the first connection and another for every
    /// later connection, recording the later device's frames independently.
    struct SwitchAfterFirst<A, B> {
        first: A,
        second: B,
        connections: AtomicUsize,
        second_frames: Arc<Mutex<Vec<Vec<u8>>>>,
    }

    impl<A, B> SwitchAfterFirst<A, B> {
        fn new(first: A, second: B) -> Self {
            Self {
                first,
                second,
                connections: AtomicUsize::new(0),
                second_frames: Arc::new(Mutex::new(Vec::new())),
            }
        }
    }

    #[async_trait]
    impl<A: TransportProvider, B: TransportProvider> TransportProvider for SwitchAfterFirst<A, B> {
        async fn connect(
            &self,
            target: &ConnectTarget,
        ) -> Result<Box<dyn TransportLink>, TransportError> {
            if self.connections.fetch_add(1, Ordering::SeqCst) == 0 {
                return self.first.connect(target).await;
            }
            let inner = self.second.connect(target).await?;
            Ok(Box::new(RecordedLink {
                inner,
                frames: Arc::clone(&self.second_frames),
            }))
        }
    }

    struct RecordedLink {
        inner: Box<dyn TransportLink>,
        frames: Arc<Mutex<Vec<Vec<u8>>>>,
    }

    impl TransportLink for RecordedLink {
        fn split(self: Box<Self>) -> (Box<dyn LinkTx>, Box<dyn LinkRx>) {
            let Self { inner, frames } = *self;
            let (tx, rx) = inner.split();
            (Box::new(RecordedTx { inner: tx, frames }), rx)
        }
    }

    struct RecordedTx {
        inner: Box<dyn LinkTx>,
        frames: Arc<Mutex<Vec<Vec<u8>>>>,
    }

    #[async_trait]
    impl LinkTx for RecordedTx {
        async fn send(&mut self, data: Bytes) -> Result<(), TransportError> {
            self.frames
                .lock()
                .expect("the second device frame recorder")
                .push(data.to_vec());
            self.inner.send(data).await
        }

        async fn close(&mut self) {
            self.inner.close().await;
        }
    }

    async fn ready(handle: &SessionHandle) -> DeviceState {
        let view = tokio::time::timeout(Duration::from_secs(3), handle.confirmed_view())
            .await
            .expect("sync deadline")
            .expect("confirmed state");
        let ConnectionState::Ready(state) = view.connection else {
            panic!("expected a confirmed state, got {:?}", view.connection);
        };
        state
    }

    async fn wait(
        pending: openscl4_session::PendingCommand,
    ) -> Result<CommandOutcome, CommandError> {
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
}

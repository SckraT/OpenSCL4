//! The Desktop audio binding relies on the session's ordering rules. Live equalizer values are admitted
//! against an expected connection generation, and a command result carries the revision of the view it completed
//! on, so a caller never pairs an older snapshot with a newer revision.

#![forbid(unsafe_code)]

#[cfg(test)]
mod tests {
    use std::{
        sync::{Arc, Mutex},
        time::Duration,
    };

    use async_trait::async_trait;
    use bytes::Bytes;
    use openscl4_models::EQUALIZER_COMMAND;
    use openscl4_protocol::FrameDecoder;
    use openscl4_session::{
        CommandOutcome, DispatchError, EqualizerSetting, ReconnectPolicy, SessionCommand,
        SessionHandle, SessionRunner, SoundMode,
    };
    use openscl4_transport::{
        ConnectTarget, LinkRx, LinkTx, RedactedMac, TransportError, TransportLink,
        TransportProvider,
    };
    use openscl4_transport_mock::VirtualA3062;

    fn target() -> ConnectTarget {
        ConnectTarget {
            mac: RedactedMac::from_octets([0; 6]),
            service: None,
        }
    }

    fn curve(first_band: i16) -> EqualizerSetting {
        let mut volume_adjustments = [0; 10];
        volume_adjustments[0] = first_band;
        EqualizerSetting {
            preset_id: 0xfefe,
            volume_adjustments,
        }
    }

    /// The commands of the frames the session sent to the virtual device.
    fn sent_commands(sent: &Arc<Mutex<Vec<Bytes>>>) -> Vec<[u8; 2]> {
        let frames = sent.lock().expect("the recorded frames");
        let mut decoder = FrameDecoder::default();
        let mut commands = Vec::new();
        for frame in frames.iter() {
            decoder.push(frame);
            while let Ok(Some(frame)) = decoder.next_frame() {
                commands.push(frame.command);
            }
        }
        commands
    }

    fn equalizer_frames(sent: &Arc<Mutex<Vec<Bytes>>>) -> usize {
        sent_commands(sent)
            .iter()
            .filter(|command| **command == EQUALIZER_COMMAND)
            .count()
    }

    /// A provider that records every frame the session sends to its virtual device.
    struct RecordingProvider {
        sent: Arc<Mutex<Vec<Bytes>>>,
    }

    #[async_trait]
    impl TransportProvider for RecordingProvider {
        async fn connect(
            &self,
            target: &ConnectTarget,
        ) -> Result<Box<dyn TransportLink>, TransportError> {
            let link = VirtualA3062.connect(target).await?;
            Ok(Box::new(RecordingLink {
                inner: link,
                sent: Arc::clone(&self.sent),
            }))
        }
    }

    struct RecordingLink {
        inner: Box<dyn TransportLink>,
        sent: Arc<Mutex<Vec<Bytes>>>,
    }

    impl TransportLink for RecordingLink {
        fn split(self: Box<Self>) -> (Box<dyn LinkTx>, Box<dyn LinkRx>) {
            let Self { inner, sent } = *self;
            let (tx, rx) = inner.split();
            (
                Box::new(RecordingTx { inner: tx, sent }),
                Box::new(RecordingRx { inner: rx }),
            )
        }
    }

    struct RecordingTx {
        inner: Box<dyn LinkTx>,
        sent: Arc<Mutex<Vec<Bytes>>>,
    }

    #[async_trait]
    impl LinkTx for RecordingTx {
        async fn send(&mut self, data: Bytes) -> Result<(), TransportError> {
            self.sent
                .lock()
                .expect("the recorded frames")
                .push(data.clone());
            self.inner.send(data).await
        }

        async fn close(&mut self) {
            self.inner.close().await;
        }
    }

    struct RecordingRx {
        inner: Box<dyn LinkRx>,
    }

    #[async_trait]
    impl LinkRx for RecordingRx {
        async fn recv(&mut self) -> Result<Bytes, TransportError> {
            self.inner.recv().await
        }
    }

    fn start(sent: &Arc<Mutex<Vec<Bytes>>>) -> SessionHandle {
        SessionRunner::start_with_policy(
            RecordingProvider {
                sent: Arc::clone(sent),
            },
            target(),
            ReconnectPolicy::External,
        )
    }

    #[tokio::test(start_paused = true)]
    async fn a_live_value_of_an_older_generation_is_rejected_before_a_frame() {
        let sent = Arc::new(Mutex::new(Vec::new()));
        let handle = start(&sent);
        let view = handle.confirmed_view().await.expect("initial A3062 state");
        let generation = view.generation;
        let frames = equalizer_frames(&sent);

        assert_eq!(
            handle.set_live_equalizer_in_generation(curve(60), generation + 1),
            Err(DispatchError::NotReady),
            "a value moved on a generation the session is not in is refused"
        );
        tokio::time::sleep(Duration::from_millis(300)).await;
        assert_eq!(
            equalizer_frames(&sent),
            frames,
            "a refused live value sends no equalizer frame"
        );

        // The generation the caller shows is accepted and reaches the wire.
        handle
            .set_live_equalizer_in_generation(curve(60), generation)
            .expect("the current generation admits the live value");
        tokio::time::sleep(Duration::from_millis(300)).await;
        assert!(
            equalizer_frames(&sent) > frames,
            "the accepted live value was written"
        );
        handle.close().await.expect("close the virtual link");
    }

    #[tokio::test(start_paused = true)]
    async fn a_delayed_wait_returns_the_published_view_at_completion() {
        let sent = Arc::new(Mutex::new(Vec::new()));
        let handle = start(&sent);
        handle.confirmed_view().await.expect("initial A3062 state");
        let mut views = handle.subscribe();
        let first = handle
            .dispatch(SessionCommand::SetAmbientSoundMode(SoundMode::Transparency))
            .unwrap();
        let published = Arc::clone(
            &views
                .wait_for(|view| {
                    view.last_confirmed.and_then(|state| state.sound_mode)
                        == Some(SoundMode::Transparency)
                })
                .await
                .unwrap(),
        );
        handle
            .dispatch(SessionCommand::SetAmbientSoundMode(SoundMode::Normal))
            .unwrap()
            .wait()
            .await
            .unwrap();
        let latest = handle.latest_view();
        assert!(latest.revision > published.revision);
        let (result, at_completion) = first.wait_with_admission_and_view().await;
        result.unwrap();
        let at_completion = at_completion.unwrap();
        assert!(Arc::ptr_eq(&published, &at_completion));
        assert_eq!(
            Some(SoundMode::Transparency),
            at_completion
                .last_confirmed
                .and_then(|state| state.sound_mode)
        );
        assert_eq!(
            Some(SoundMode::Normal),
            latest.last_confirmed.and_then(|state| state.sound_mode)
        );
        handle.close().await.expect("close the virtual link");
    }

    #[tokio::test(start_paused = true)]
    async fn a_command_result_carries_the_revision_of_its_completion_view() {
        let sent = Arc::new(Mutex::new(Vec::new()));
        let handle = start(&sent);
        let initial = handle.confirmed_view().await.expect("initial A3062 state");

        let pending = handle
            .dispatch(SessionCommand::SetAmbientSoundMode(SoundMode::Transparency))
            .expect("queue the ambient mode");
        let (result, revision) = pending.wait_with_revision().await;
        let CommandOutcome::Applied(applied) = result.expect("the mode is confirmed") else {
            panic!("expected a confirmed state");
        };

        let view = handle.subscribe();
        let view = view.borrow();
        assert_eq!(
            view.revision, revision,
            "the revision is the one of the view the outcome was completed on"
        );
        assert_eq!(
            view.last_confirmed,
            Some(applied),
            "the outcome snapshot is the one of that revision"
        );
        assert!(
            revision > initial.revision,
            "a confirming command publishes a newer view"
        );
        drop(view);
        handle.close().await.expect("close the virtual link");
    }
}

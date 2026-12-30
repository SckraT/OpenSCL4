//! A3954, firmware 04.29. The masked initial state and the four bytes of
//! the Normal write come from core/data/README.md (Windows run #154).
//! The same virtual radio retains the applied state across distinct links.

use std::sync::{
    Arc, Mutex,
    atomic::{AtomicUsize, Ordering::Relaxed},
};

use async_trait::async_trait;
use bytes::Bytes;
use openscl4_protocol::FrameDecoder;
use openscl4_session::{
    CommandError, ConnectionState, IoStage, ReconnectPolicy, SessionCommand, SessionError,
    SessionRunner, SoundModeSetting,
};
use openscl4_transport::{
    ConnectTarget, LinkRx, LinkTx, RedactedMac, TransportError, TransportLink, TransportProvider,
};
use openscl4_transport_mock::{
    MockDisconnect, SharedVirtualSoundcoreDevice, VirtualSoundcoreDevice,
};

#[tokio::test(start_paused = true)]
async fn losing_the_link_before_send_leaves_the_original_mode_and_no_write_to_replay() {
    check_disconnect(Fault::BeforeSend, ReconnectPolicy::External).await;
}

#[tokio::test(start_paused = true)]
async fn explicit_reconnect_reads_the_applied_mode_without_replaying_the_disconnected_write() {
    check_disconnect(Fault::AfterSend, ReconnectPolicy::External).await;
}

#[tokio::test(start_paused = true)]
async fn internal_reconnect_never_replays_the_interrupted_or_queued_write() {
    check_disconnect(Fault::AfterSend, ReconnectPolicy::Internal).await;
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Fault {
    BeforeSend,
    AfterSend,
}

async fn check_disconnect(fault: Fault, policy: ReconnectPolicy) {
    let device = TestDevice(Arc::new(Device {
        radio: VirtualSoundcoreDevice::with_shared_state(),
        fault,
        open_links: AtomicUsize::new(0),
        opens: AtomicUsize::new(0),
        closes: AtomicUsize::new(0),
        writes: Mutex::new(Vec::new()),
        reconnect_reads: AtomicUsize::new(0),
    }));
    let target = || ConnectTarget {
        mac: RedactedMac::from_octets([0; 6]),
        service: None,
    };
    let scenario = SessionRunner::start_with_policy(device.clone(), target(), policy);
    let initial = scenario.confirmed_view().await.expect("read initial state");
    let ConnectionState::Ready(state) = initial.connection else {
        panic!("expected a confirmed scenario state");
    };
    assert_eq!(
        state.sound_mode_setting(),
        Some(SoundModeSetting::NOISE_CANCELING)
    );
    let changed = scenario
        .dispatch(SessionCommand::SetSoundMode(SoundModeSetting::NORMAL))
        .expect("queue the change");
    let queued = scenario
        .dispatch(SessionCommand::SetSoundMode(
            SoundModeSetting::NOISE_CANCELING,
        ))
        .expect("queue a subsequent command");
    assert_eq!(changed.wait().await, Err(CommandError::Disconnected));
    assert_eq!(queued.wait().await, Err(CommandError::Disconnected));

    let reconnected = match policy {
        ReconnectPolicy::External => {
            let stage = match fault {
                Fault::BeforeSend => IoStage::Send,
                Fault::AfterSend => IoStage::Receive,
            };
            assert_eq!(
                scenario.close().await,
                Err(SessionError::Transport {
                    stage,
                    error: TransportError::Disconnected,
                }),
            );
            assert_eq!(device.0.open_links.load(Relaxed), 0);
            assert_eq!(device.0.closes.load(Relaxed), 1);
            SessionRunner::start(device.clone(), target())
        }
        ReconnectPolicy::Internal => scenario,
    };
    let recovered = reconnected.confirmed_view().await.expect("fresh state");
    if policy == ReconnectPolicy::Internal {
        assert!(recovered.generation > initial.generation);
    }
    let ConnectionState::Ready(state) = recovered.connection else {
        panic!("expected a confirmed state after reconnect");
    };
    assert_eq!(
        state.sound_mode_setting(),
        Some(match fault {
            Fault::BeforeSend => SoundModeSetting::NOISE_CANCELING,
            Fault::AfterSend => SoundModeSetting::NORMAL,
        }),
    );
    reconnected.close().await.expect("close recovered link");
    assert_eq!(device.0.reconnect_reads.load(Relaxed), 1);
    assert_eq!(device.0.opens.load(Relaxed), 2);
    assert_eq!(device.0.closes.load(Relaxed), 2);
    assert_eq!(device.0.open_links.load(Relaxed), 0);
    let writes = device.0.writes.lock().expect("recorded writes");
    match fault {
        Fault::BeforeSend => assert!(writes.is_empty()),
        Fault::AfterSend => assert_eq!(&*writes, &[(0, Bytes::from_static(&[2, 6, 0, 1]))]),
    }
}

#[derive(Clone)]
struct TestDevice(Arc<Device>);

struct Device {
    radio: SharedVirtualSoundcoreDevice,
    fault: Fault,
    open_links: AtomicUsize,
    opens: AtomicUsize,
    closes: AtomicUsize,
    writes: Mutex<Vec<(usize, Bytes)>>,
    reconnect_reads: AtomicUsize,
}

// Keep the mock socket open until both halves are dropped.
struct OpenLink(Arc<Device>);

impl Drop for OpenLink {
    fn drop(&mut self) {
        self.0.open_links.fetch_sub(1, Relaxed);
    }
}

struct ScenarioLink {
    link: Box<dyn TransportLink>,
    disconnect: MockDisconnect,
    index: usize,
    lifetime: Arc<OpenLink>,
}

struct ScenarioTx {
    inner: Box<dyn LinkTx>,
    disconnect: MockDisconnect,
    index: usize,
    lifetime: Arc<OpenLink>,
}

struct ScenarioRx {
    inner: Box<dyn LinkRx>,
    _lifetime: Arc<OpenLink>,
}

#[async_trait]
impl TransportProvider for TestDevice {
    async fn connect(
        &self,
        _target: &ConnectTarget,
    ) -> Result<Box<dyn TransportLink>, TransportError> {
        assert_eq!(
            self.0.open_links.fetch_add(1, Relaxed),
            0,
            "RFCOMM sockets overlapped"
        );
        let (link, disconnect) = self.0.radio.connect_with_fault_injection();
        Ok(Box::new(ScenarioLink {
            link,
            disconnect,
            index: self.0.opens.fetch_add(1, Relaxed),
            lifetime: Arc::new(OpenLink(Arc::clone(&self.0))),
        }))
    }
}

impl TransportLink for ScenarioLink {
    fn split(self: Box<Self>) -> (Box<dyn LinkTx>, Box<dyn LinkRx>) {
        let (tx, rx) = self.link.split();
        (
            Box::new(ScenarioTx {
                inner: tx,
                disconnect: self.disconnect,
                index: self.index,
                lifetime: Arc::clone(&self.lifetime),
            }),
            Box::new(ScenarioRx {
                inner: rx,
                _lifetime: self.lifetime,
            }),
        )
    }
}

#[async_trait]
impl LinkTx for ScenarioTx {
    async fn send(&mut self, data: Bytes) -> Result<(), TransportError> {
        let mut decoder = FrameDecoder::default();
        decoder.push(&data);
        let frame = decoder
            .next_frame()
            .expect("valid outbound frame")
            .expect("complete outbound frame");
        let device = &self.lifetime.0;
        let mode_write = frame.command == [0x06, 0x81];
        if mode_write && self.index == 0 && device.fault == Fault::BeforeSend {
            self.disconnect.disconnect();
        }
        self.inner.send(data).await?;
        if mode_write {
            device
                .writes
                .lock()
                .expect("record write")
                .push((self.index, frame.body));
            if self.index == 0 {
                // The shared radio applied the write but did not acknowledge it.
                self.disconnect.disconnect();
            }
        } else if self.index > 0 && frame.command == [0x01, 0x01] {
            device.reconnect_reads.fetch_add(1, Relaxed);
        }
        Ok(())
    }

    async fn close(&mut self) {
        self.inner.close().await;
        self.lifetime.0.closes.fetch_add(1, Relaxed);
    }
}

#[async_trait]
impl LinkRx for ScenarioRx {
    async fn recv(&mut self) -> Result<Bytes, TransportError> {
        self.inner.recv().await
    }
}

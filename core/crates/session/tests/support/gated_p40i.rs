//! A P40i virtual device whose inbound immersive-experience ACKs can be held,
//! injected and dropped per frame while every other reply keeps flowing.
//!
//! The inner `VirtualA3955` serves identity, state and write acknowledgements.
//! This wrapper intercepts inbound `12 81` acknowledgements only: with holding
//! enabled they are saved instead of delivered, so state pre-reads and every
//! other opcode still complete on virtual time. The test can inject a saved
//! frame later, or fail the current link to drive reconnection.

use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use bytes::Bytes;
use openscl4_protocol::{Direction, FrameDecoder};
use openscl4_transport::{
    ConnectTarget, LinkRx, LinkTx, TransportError, TransportLink, TransportProvider,
};
use openscl4_transport_mock::VirtualA3955;
use tokio::sync::mpsc;

/// The P40i write-only immersive-experience command (`12 81`).
pub const IMMERSIVE_EXPERIENCE_COMMAND: [u8; 2] = [0x12, 0x81];

/// A frame injected into the receive side out of band.
enum Control {
    Deliver(Bytes),
    Fail(TransportError),
}

struct GateState {
    hold_immersive_acks: bool,
    held: Vec<Bytes>,
    frames: Vec<([u8; 2], Vec<u8>)>,
    connections: usize,
    current: Option<mpsc::UnboundedSender<Control>>,
}

/// A cloneable P40i provider whose inbound `12 81` ACKs the test controls.
#[derive(Clone)]
pub struct GatedP40i {
    state: Arc<Mutex<GateState>>,
}

impl GatedP40i {
    /// Creates a provider that delivers every acknowledgement immediately.
    pub fn new() -> Self {
        Self {
            state: Arc::new(Mutex::new(GateState {
                hold_immersive_acks: false,
                held: Vec::new(),
                frames: Vec::new(),
                connections: 0,
                current: None,
            })),
        }
    }

    /// Whether inbound `12 81` acknowledgements are saved instead of delivered.
    pub fn hold_immersive_acks(&self, hold: bool) {
        self.state.lock().expect("gate state").hold_immersive_acks = hold;
    }

    /// How many frames with the given command the session sent.
    pub fn command_sends(&self, command: [u8; 2]) -> usize {
        self.state
            .lock()
            .expect("gate state")
            .frames
            .iter()
            .filter(|(sent, _)| *sent == command)
            .count()
    }

    /// The bodies of every `12 81` write the session sent, in order.
    pub fn immersive_sends(&self) -> Vec<Vec<u8>> {
        self.state
            .lock()
            .expect("gate state")
            .frames
            .iter()
            .filter(|(sent, _)| *sent == IMMERSIVE_EXPERIENCE_COMMAND)
            .map(|(_, body)| body.clone())
            .collect()
    }

    /// The `12 81` acknowledgements the gate captured, in arrival order.
    pub fn held_acks(&self) -> Vec<Bytes> {
        self.state.lock().expect("gate state").held.clone()
    }

    /// How many links the provider created.
    pub fn connections(&self) -> usize {
        self.state.lock().expect("gate state").connections
    }

    /// Injects the first saved ACK once, as a late reply to the earlier write.
    pub fn deliver_first_held_ack(&self) -> Bytes {
        let frame = self
            .state
            .lock()
            .expect("gate state")
            .held
            .first()
            .cloned()
            .expect("a held acknowledgement");
        self.inject(frame.clone());
        frame
    }

    /// Delivers a saved frame to the session out of band.
    pub fn inject(&self, frame: Bytes) {
        let sender = self
            .state
            .lock()
            .expect("gate state")
            .current
            .clone()
            .expect("a connected link");
        sender
            .send(Control::Deliver(frame))
            .expect("the receive gate is alive");
    }

    /// Ends the current link from the receive side, as a dropped device would.
    pub fn fail_connection(&self) {
        let sender = self
            .state
            .lock()
            .expect("gate state")
            .current
            .clone()
            .expect("a connected link");
        sender
            .send(Control::Fail(TransportError::Disconnected))
            .expect("the receive gate is alive");
    }
}

impl Default for GatedP40i {
    fn default() -> Self {
        Self::new()
    }
}

#[async_trait]
impl TransportProvider for GatedP40i {
    async fn connect(
        &self,
        target: &ConnectTarget,
    ) -> Result<Box<dyn TransportLink>, TransportError> {
        let inner = VirtualA3955.connect(target).await?;
        let (control, incoming) = mpsc::unbounded_channel();
        {
            let mut state = self.state.lock().expect("gate state");
            state.connections += 1;
            // Saved replies belong to the link that received them; a new link
            // cannot deliver the previous connection's acknowledgement.
            state.held.clear();
            state.current = Some(control.clone());
        }
        Ok(Box::new(GatedLink {
            inner,
            state: Arc::clone(&self.state),
            control,
            incoming,
        }))
    }
}

struct GatedLink {
    inner: Box<dyn TransportLink>,
    state: Arc<Mutex<GateState>>,
    control: mpsc::UnboundedSender<Control>,
    incoming: mpsc::UnboundedReceiver<Control>,
}

impl TransportLink for GatedLink {
    fn split(self: Box<Self>) -> (Box<dyn LinkTx>, Box<dyn LinkRx>) {
        let Self {
            inner,
            state,
            control,
            incoming,
        } = *self;
        let (tx, rx) = inner.split();
        (
            Box::new(GatedTx {
                inner: tx,
                decoder: FrameDecoder::default(),
                state: Arc::clone(&state),
            }),
            Box::new(GatedRx {
                inner: rx,
                control: incoming,
                _keepalive: control,
                state,
            }),
        )
    }
}

struct GatedTx {
    inner: Box<dyn LinkTx>,
    decoder: FrameDecoder,
    state: Arc<Mutex<GateState>>,
}

#[async_trait]
impl LinkTx for GatedTx {
    async fn send(&mut self, data: Bytes) -> Result<(), TransportError> {
        self.decoder.push(&data);
        while let Some(frame) = self.decoder.next_frame().map_err(|_| TransportError::Io)? {
            if frame.direction == Direction::Outbound {
                self.state
                    .lock()
                    .expect("gate state")
                    .frames
                    .push((frame.command, frame.body.to_vec()));
            }
        }
        self.inner.send(data).await
    }

    async fn close(&mut self) {
        self.inner.close().await;
    }
}

struct GatedRx {
    inner: Box<dyn LinkRx>,
    control: mpsc::UnboundedReceiver<Control>,
    /// Keeps the control channel open for the lifetime of this receive half.
    _keepalive: mpsc::UnboundedSender<Control>,
    state: Arc<Mutex<GateState>>,
}

#[async_trait]
impl LinkRx for GatedRx {
    async fn recv(&mut self) -> Result<Bytes, TransportError> {
        loop {
            tokio::select! {
                biased;
                control = self.control.recv() => {
                    return match control {
                        Some(Control::Deliver(frame)) => Ok(frame),
                        Some(Control::Fail(error)) => Err(error),
                        None => Err(TransportError::Closed),
                    };
                }
                result = self.inner.recv() => {
                    let frame = result?;
                    let held = {
                        let mut state = self.state.lock().expect("gate state");
                        if state.hold_immersive_acks
                            && frame.get(5..7) == Some(IMMERSIVE_EXPERIENCE_COMMAND.as_slice())
                        {
                            state.held.push(frame.clone());
                            true
                        } else {
                            false
                        }
                    };
                    if held {
                        // Keep pulling so state replies and other opcodes are
                        // still delivered while this ACK is withheld.
                        continue;
                    }
                    return Ok(frame);
                }
            }
        }
    }
}

//! A fixed-reply virtual device for write-confirmation tests.
//!
//! The device answers from fixed frames only: one identity body, a fixed
//! sequence of state bodies (the last one repeats) and empty acknowledgements
//! for selected write commands. It never builds a reply from the command it
//! received, so a confirmed write is proven by fixed inbound states and golden
//! outbound frames. Every outbound frame is recorded, which lets a test assert
//! the exact exchange and prove that a rejected write never reached the
//! transport.

use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use bytes::Bytes;
use openscl4_models::{IDENTITY_COMMAND, STATE_COMMAND};
use openscl4_protocol::{Direction, Frame, FrameDecoder, encode_frame};
use openscl4_transport::{
    ConnectTarget, LinkRx, LinkTx, TransportError, TransportLink, TransportProvider,
};
use tokio::sync::mpsc;

/// Every outbound frame the session transmitted, in order.
pub type Frames = Arc<Mutex<Vec<Vec<u8>>>>;

/// Fixed identity, state sequence and acknowledgements of one virtual device.
pub struct FixedDevice {
    identity: Option<Vec<u8>>,
    states: Vec<Vec<u8>>,
    acknowledgements: Vec<([u8; 2], Option<usize>)>,
}

impl FixedDevice {
    /// Serves `states` for successive state reads; the last entry repeats.
    pub fn new(identity: Option<Vec<u8>>, states: Vec<Vec<u8>>) -> Self {
        assert!(!states.is_empty(), "at least one fixed state is needed");
        Self {
            identity,
            states,
            acknowledgements: Vec::new(),
        }
    }

    /// Answers the given write command with an empty acknowledgement frame.
    pub fn acknowledge(mut self, command: [u8; 2]) -> Self {
        self.acknowledgements.push((command, None));
        self
    }

    /// Answers at most `count` acknowledgements for `command`, then stops.
    ///
    /// An ordered write whose intermediate frame is never acknowledged must
    /// stop before its restore frame; the remaining state reads still answer.
    pub fn acknowledge_times(mut self, command: [u8; 2], count: usize) -> Self {
        self.acknowledgements.push((command, Some(count)));
        self
    }
}

/// A provider that records the session's frames and serves `FixedDevice`.
pub struct Recording {
    device: FixedDevice,
    frames: Frames,
}

impl Recording {
    pub fn new(device: FixedDevice) -> Self {
        Self {
            device,
            frames: Arc::new(Mutex::new(Vec::new())),
        }
    }

    /// A handle to the recorded outbound frames.
    pub fn frames(&self) -> Frames {
        Arc::clone(&self.frames)
    }
}

#[async_trait]
impl TransportProvider for Recording {
    async fn connect(
        &self,
        _target: &ConnectTarget,
    ) -> Result<Box<dyn TransportLink>, TransportError> {
        let (replies, incoming) = mpsc::unbounded_channel();
        Ok(Box::new(FixedLink {
            tx: FixedTx {
                decoder: FrameDecoder::default(),
                replies,
                state_index: 0,
                identity: self.device.identity.clone(),
                states: self.device.states.clone(),
                acknowledgements: self.device.acknowledgements.clone(),
                frames: Arc::clone(&self.frames),
            },
            rx: FixedRx(incoming),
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
    decoder: FrameDecoder,
    replies: mpsc::UnboundedSender<Bytes>,
    state_index: usize,
    identity: Option<Vec<u8>>,
    states: Vec<Vec<u8>>,
    acknowledgements: Vec<([u8; 2], Option<usize>)>,
    frames: Frames,
}

#[async_trait]
impl LinkTx for FixedTx {
    async fn send(&mut self, request: Bytes) -> Result<(), TransportError> {
        self.frames
            .lock()
            .expect("request trace")
            .push(request.to_vec());
        self.decoder.push(&request);
        while let Some(frame) = self.decoder.next_frame().map_err(|_| TransportError::Io)? {
            if let Some(reply) = self.reply(&frame) {
                self.replies
                    .send(reply)
                    .map_err(|_| TransportError::Closed)?;
            }
        }
        Ok(())
    }

    async fn close(&mut self) {}
}

impl FixedTx {
    /// The fixed reply for one outbound frame, if the device answers it.
    fn reply(&mut self, frame: &Frame) -> Option<Bytes> {
        if frame.direction != Direction::Outbound {
            return None;
        }
        if frame.command == IDENTITY_COMMAND && frame.body.is_empty() {
            let body = self.identity.as_deref()?;
            return encode_frame(Direction::Inbound, IDENTITY_COMMAND, body).ok();
        }
        if frame.command == STATE_COMMAND && frame.body.is_empty() {
            let body = self
                .states
                .get(self.state_index)
                .or_else(|| self.states.last())?;
            self.state_index = (self.state_index + 1).min(self.states.len());
            return encode_frame(Direction::Inbound, STATE_COMMAND, body).ok();
        }
        if let Some((_, remaining)) = self
            .acknowledgements
            .iter_mut()
            .find(|(command, _)| *command == frame.command)
        {
            if let Some(remaining) = remaining {
                if *remaining == 0 {
                    return None;
                }
                *remaining -= 1;
            }
            return encode_frame(Direction::Inbound, frame.command, &[]).ok();
        }
        None
    }
}

struct FixedRx(mpsc::UnboundedReceiver<Bytes>);

#[async_trait]
impl LinkRx for FixedRx {
    async fn recv(&mut self) -> Result<Bytes, TransportError> {
        self.0.recv().await.ok_or(TransportError::Closed)
    }
}

/// Decodes every recorded frame into `(command, body)` pairs.
pub fn exchanges(frames: &Frames) -> Vec<([u8; 2], Vec<u8>)> {
    let mut decoder = FrameDecoder::default();
    let mut decoded = Vec::new();
    for frame in frames.lock().expect("request trace").iter() {
        decoder.push(frame);
        while let Ok(Some(frame)) = decoder.next_frame() {
            decoded.push((frame.command, frame.body.to_vec()));
        }
    }
    decoded
}

/// How many times the session transmitted `command`.
pub fn count_command(frames: &Frames, command: [u8; 2]) -> usize {
    exchanges(frames)
        .into_iter()
        .filter(|(sent, _)| *sent == command)
        .count()
}

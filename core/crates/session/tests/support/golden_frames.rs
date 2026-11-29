//! Fixed inbound replies for the independent A3027/A3030/A3031 replays.
//!
//! The replies are the checked-in legacy-layout fixtures from `core/data` with
//! the documented body offsets patched, or fixed acknowledgement frames. None
//! of them is produced by the model codec under test, and the session's
//! outbound frames are recorded separately for byte-exact assertions.

#![forbid(unsafe_code)]
#![allow(dead_code)]

use std::{
    collections::{HashMap, VecDeque},
    sync::{Arc, Mutex},
};

use async_trait::async_trait;
use bytes::Bytes;
use openscl4_models::{IDENTITY_COMMAND, STATE_COMMAND};
use openscl4_protocol::{Direction, FrameDecoder, encode_frame};
use openscl4_transport::{
    ConnectTarget, LinkRx, LinkTx, TransportError, TransportLink, TransportProvider,
};
use tokio::sync::mpsc;

/// An inbound acknowledgement for a write command.
pub fn ack(command: [u8; 2]) -> Bytes {
    encode_frame(Direction::Inbound, command, &[]).expect("acknowledgement frame")
}

/// Copies an inbound frame with documented body offsets replaced.
///
/// The offsets are body offsets, so the frame header is skipped. The trailing
/// checksum is recomputed over the patched bytes; the reply data stays a fixed
/// input of the test.
pub fn patched(frame: &[u8], patches: &[(usize, u8)]) -> Bytes {
    let mut bytes = frame.to_vec();
    for (offset, value) in patches {
        bytes[9 + offset] = *value;
    }
    checksum(&mut bytes);
    Bytes::from(bytes)
}

/// Copies an inbound frame with one value written across a body range.
pub fn patched_range(frame: &[u8], range: std::ops::Range<usize>, value: u8) -> Bytes {
    let mut bytes = frame.to_vec();
    bytes[9 + range.start..9 + range.end].fill(value);
    checksum(&mut bytes);
    Bytes::from(bytes)
}

fn checksum(bytes: &mut [u8]) {
    let checksum_index = bytes.len() - 1;
    bytes[checksum_index] = bytes[..checksum_index]
        .iter()
        .fold(0u8, |sum, byte| sum.wrapping_add(*byte));
}

/// Answers fixed requests with fixed inbound frames.
///
/// Every state read takes the next queued state frame; once the queue is empty
/// the last served state repeats, so a read-back poll under a write deadline is
/// answered by the same fixed frame. Writes named by [`with_ack`] are answered
/// with an empty inbound acknowledgement; every other write gets no reply.
pub struct GoldenReplay {
    identity: Option<Bytes>,
    states: Vec<Bytes>,
    acks: HashMap<[u8; 2], Bytes>,
}

impl GoldenReplay {
    pub fn new(states: impl IntoIterator<Item = Bytes>) -> Self {
        Self {
            identity: None,
            states: states.into_iter().collect(),
            acks: HashMap::new(),
        }
    }

    /// Serves the separate `01 05` identity response.
    pub fn with_identity(mut self, identity: Bytes) -> Self {
        self.identity = Some(identity);
        self
    }

    /// Answers a write of this command with its empty acknowledgement.
    pub fn with_ack(mut self, command: [u8; 2]) -> Self {
        self.acks.insert(command, ack(command));
        self
    }
}

#[async_trait]
impl TransportProvider for GoldenReplay {
    async fn connect(
        &self,
        _target: &ConnectTarget,
    ) -> Result<Box<dyn TransportLink>, TransportError> {
        let (replies, incoming) = mpsc::unbounded_channel();
        Ok(Box::new(GoldenLink {
            tx: GoldenTx {
                identity: self.identity.clone(),
                states: Arc::new(Mutex::new(StateReplies {
                    pending: self.states.iter().cloned().collect(),
                    last: None,
                })),
                acks: self.acks.clone(),
                replies,
            },
            rx: GoldenRx(incoming),
        }))
    }
}

struct GoldenLink {
    tx: GoldenTx,
    rx: GoldenRx,
}

struct GoldenTx {
    identity: Option<Bytes>,
    states: Arc<Mutex<StateReplies>>,
    acks: HashMap<[u8; 2], Bytes>,
    replies: mpsc::UnboundedSender<Bytes>,
}

struct GoldenRx(mpsc::UnboundedReceiver<Bytes>);

struct StateReplies {
    pending: VecDeque<Bytes>,
    last: Option<Bytes>,
}

impl TransportLink for GoldenLink {
    fn split(self: Box<Self>) -> (Box<dyn LinkTx>, Box<dyn LinkRx>) {
        (Box::new(self.tx), Box::new(self.rx))
    }
}

#[async_trait]
impl LinkTx for GoldenTx {
    async fn send(&mut self, request: Bytes) -> Result<(), TransportError> {
        let mut decoder = FrameDecoder::default();
        decoder.push(&request);
        let Ok(Some(frame)) = decoder.next_frame() else {
            return Ok(());
        };
        let reply = if frame.command == IDENTITY_COMMAND && frame.body.is_empty() {
            self.identity.clone()
        } else if frame.command == STATE_COMMAND && frame.body.is_empty() {
            let mut states = self.states.lock().expect("state script");
            let next = states.pending.pop_front().or_else(|| states.last.clone());
            if let Some(state) = &next {
                states.last = Some(state.clone());
            }
            next
        } else {
            self.acks.get(&frame.command).cloned()
        };
        if let Some(reply) = reply {
            self.replies
                .send(reply)
                .map_err(|_| TransportError::Closed)?;
        }
        Ok(())
    }

    async fn close(&mut self) {}
}

#[async_trait]
impl LinkRx for GoldenRx {
    async fn recv(&mut self) -> Result<Bytes, TransportError> {
        self.0.recv().await.ok_or(TransportError::Closed)
    }
}

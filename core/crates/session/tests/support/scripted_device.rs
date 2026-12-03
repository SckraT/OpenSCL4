//! A scripted virtual device for acknowledgement-timing and reconnect tests.
//!
//! Each connection serves one script: an identity body, a queue of state
//! bodies, and a queue of equalizer replies. A reply can be immediate, delayed
//! by virtual time, or absent. Every outbound frame is recorded with the
//! virtual instant it was sent. The test can fail the current link to drive the
//! session's reconnect policy; the next connection consumes the next script.

use std::{
    collections::VecDeque,
    sync::{Arc, Mutex},
    time::Duration,
};

use async_trait::async_trait;
use bytes::Bytes;
use openscl4_models::{IDENTITY_COMMAND, STATE_COMMAND};
use openscl4_protocol::{Direction, FrameDecoder};
use openscl4_transport::{
    ConnectTarget, LinkRx, LinkTx, TransportError, TransportLink, TransportProvider,
};
use tokio::sync::mpsc;
use tokio::time::{Instant, sleep};

/// One recorded outbound frame: command, body and the virtual send instant.
pub type Frames = Arc<Mutex<Vec<([u8; 2], Vec<u8>, Instant)>>>;

/// The channel the scripted device sends its replies through.
type ReplySender = mpsc::UnboundedSender<Result<Bytes, TransportError>>;
/// The reply channel of the current connection, replaced on every connect.
type CurrentLink = Arc<Mutex<Option<ReplySender>>>;

/// A reply the scripted device sends, optionally after a virtual delay.
#[derive(Clone)]
pub struct Reply {
    pub delay: Duration,
    pub frame: Bytes,
}

impl Reply {
    pub fn now(frame: Bytes) -> Self {
        Self {
            delay: Duration::ZERO,
            frame,
        }
    }

    pub fn after(delay: Duration, frame: Bytes) -> Self {
        Self { delay, frame }
    }
}

/// What one connection serves.
pub struct LinkScript {
    pub identity: Option<Bytes>,
    pub states: Vec<Reply>,
    pub equalizers: Vec<Option<Reply>>,
}

impl LinkScript {
    pub fn new(
        identity: Option<Bytes>,
        states: Vec<Reply>,
        equalizers: Vec<Option<Reply>>,
    ) -> Self {
        Self {
            identity,
            states,
            equalizers,
        }
    }
}

/// A provider that serves one script per connection.
#[derive(Clone)]
pub struct ScriptedDevice {
    scripts: Arc<Mutex<VecDeque<LinkScript>>>,
    frames: Frames,
    current: CurrentLink,
    connections: Arc<Mutex<usize>>,
}

impl ScriptedDevice {
    pub fn new(scripts: Vec<LinkScript>) -> Self {
        Self {
            scripts: Arc::new(Mutex::new(VecDeque::from(scripts))),
            frames: Arc::new(Mutex::new(Vec::new())),
            current: Arc::new(Mutex::new(None)),
            connections: Arc::new(Mutex::new(0)),
        }
    }

    pub fn frames(&self) -> Frames {
        Arc::clone(&self.frames)
    }

    /// How many times the provider created a link.
    pub fn connections(&self) -> usize {
        *self.connections.lock().expect("connection count")
    }

    /// Ends the current link from the receive side, as a dropped device would.
    pub fn fail_connection(&self) {
        if let Some(replies) = self.current.lock().expect("current link").take() {
            let _ = replies.send(Err(TransportError::Disconnected));
        }
    }
}

#[async_trait]
impl TransportProvider for ScriptedDevice {
    async fn connect(
        &self,
        _target: &ConnectTarget,
    ) -> Result<Box<dyn TransportLink>, TransportError> {
        let script = self
            .scripts
            .lock()
            .expect("scripts")
            .pop_front()
            .ok_or(TransportError::Closed)?;
        let (replies, incoming) = mpsc::unbounded_channel();
        *self.current.lock().expect("current link") = Some(replies.clone());
        *self.connections.lock().expect("connection count") += 1;
        Ok(Box::new(ScriptedLink {
            tx: ScriptedTx {
                decoder: FrameDecoder::default(),
                script,
                replies,
                frames: Arc::clone(&self.frames),
            },
            rx: ScriptedRx(incoming),
        }))
    }
}

struct ScriptedLink {
    tx: ScriptedTx,
    rx: ScriptedRx,
}

impl TransportLink for ScriptedLink {
    fn split(self: Box<Self>) -> (Box<dyn LinkTx>, Box<dyn LinkRx>) {
        (Box::new(self.tx), Box::new(self.rx))
    }
}

struct ScriptedTx {
    decoder: FrameDecoder,
    script: LinkScript,
    replies: ReplySender,
    frames: Frames,
}

#[async_trait]
impl LinkTx for ScriptedTx {
    async fn send(&mut self, request: Bytes) -> Result<(), TransportError> {
        self.decoder.push(&request);
        while let Some(frame) = self.decoder.next_frame().map_err(|_| TransportError::Io)? {
            if frame.direction != Direction::Outbound {
                continue;
            }
            self.frames.lock().expect("frames").push((
                frame.command,
                frame.body.to_vec(),
                Instant::now(),
            ));
            if frame.command == IDENTITY_COMMAND
                && frame.body.is_empty()
                && let Some(identity) = self.script.identity.clone()
            {
                send_reply(&self.replies, Reply::now(identity))?;
            } else if frame.command == STATE_COMMAND && frame.body.is_empty() {
                let state = if self.script.states.len() > 1 {
                    Some(self.script.states.remove(0))
                } else {
                    self.script.states.first().cloned()
                };
                if let Some(state) = state {
                    send_reply(&self.replies, state)?;
                }
            } else if frame.command == [0x02, 0x81] && !self.script.equalizers.is_empty() {
                let reply = self.script.equalizers.remove(0);
                if let Some(reply) = reply {
                    send_reply(&self.replies, reply)?;
                }
            }
        }
        Ok(())
    }

    async fn close(&mut self) {}
}

fn send_reply(replies: &ReplySender, reply: Reply) -> Result<(), TransportError> {
    if reply.delay.is_zero() {
        replies
            .send(Ok(reply.frame))
            .map_err(|_| TransportError::Closed)
    } else {
        let replies = replies.clone();
        tokio::spawn(async move {
            sleep(reply.delay).await;
            let _ = replies.send(Ok(reply.frame));
        });
        Ok(())
    }
}

struct ScriptedRx(mpsc::UnboundedReceiver<Result<Bytes, TransportError>>);

#[async_trait]
impl LinkRx for ScriptedRx {
    async fn recv(&mut self) -> Result<Bytes, TransportError> {
        self.0.recv().await.unwrap_or(Err(TransportError::Closed))
    }
}

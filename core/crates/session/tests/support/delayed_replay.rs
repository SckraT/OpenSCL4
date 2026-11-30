use std::{collections::VecDeque, time::Duration};

use async_trait::async_trait;
use bytes::Bytes;
use openscl4_transport::{
    ConnectTarget, LinkRx, LinkTx, TransportError, TransportLink, TransportProvider,
};
use tokio::{sync::mpsc, time::sleep};

/// Chunks of one response, each sent after the previous chunk's delay.
pub type ChunkedReply = Vec<(Duration, Bytes)>;

/// A replay whose response can be split into transport chunks that arrive
/// after virtual-time delays, for multi-page deadline tests.
pub struct DelayedReplay(pub VecDeque<(Bytes, Option<ChunkedReply>)>);

struct DelayedReplayLink(DelayedReplayTx, DelayedReplayRx);
struct DelayedReplayTx {
    exchanges: VecDeque<(Bytes, Option<ChunkedReply>)>,
    replies: mpsc::UnboundedSender<Bytes>,
}
struct DelayedReplayRx(mpsc::UnboundedReceiver<Bytes>);

#[async_trait]
impl TransportProvider for DelayedReplay {
    async fn connect(
        &self,
        _target: &ConnectTarget,
    ) -> Result<Box<dyn TransportLink>, TransportError> {
        let (replies, incoming) = mpsc::unbounded_channel();
        Ok(Box::new(DelayedReplayLink(
            DelayedReplayTx {
                exchanges: self.0.clone(),
                replies,
            },
            DelayedReplayRx(incoming),
        )))
    }
}

impl TransportLink for DelayedReplayLink {
    fn split(self: Box<Self>) -> (Box<dyn LinkTx>, Box<dyn LinkRx>) {
        (Box::new(self.0), Box::new(self.1))
    }
}

#[async_trait]
impl LinkTx for DelayedReplayTx {
    async fn send(&mut self, request: Bytes) -> Result<(), TransportError> {
        let (expected, reply) = self.exchanges.pop_front().expect("next request");
        assert_eq!(request, expected);
        if let Some(chunks) = reply {
            let replies = self.replies.clone();
            tokio::spawn(async move {
                for (delay, chunk) in chunks {
                    sleep(delay).await;
                    if replies.send(chunk).is_err() {
                        return;
                    }
                }
            });
        }
        Ok(())
    }

    async fn close(&mut self) {
        assert!(self.exchanges.is_empty(), "every captured exchange ran");
    }
}

#[async_trait]
impl LinkRx for DelayedReplayRx {
    async fn recv(&mut self) -> Result<Bytes, TransportError> {
        self.0.recv().await.ok_or(TransportError::Closed)
    }
}

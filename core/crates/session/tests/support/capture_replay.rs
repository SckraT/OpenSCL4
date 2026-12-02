// The module is shared by every replay-based test binary; a binary that only
// needs one of the two providers must not warn about the other, so each item
// allows dead code individually (an inner attribute would be invalid where the
// CLI tests `include!` this file).

use std::collections::VecDeque;

use async_trait::async_trait;
use bytes::Bytes;
use openscl4_protocol::{Direction, encode_frame};
use openscl4_transport::{
    ConnectTarget, LinkRx, LinkTx, TransportError, TransportLink, TransportProvider,
};
use tokio::sync::mpsc;

/// The command of the masked peer-list read.
#[allow(dead_code)]
const DUAL_CONNECTIONS_READ: [u8; 2] = [0x0b, 0x01];
/// The command prefix position inside an encoded request frame.
#[allow(dead_code)]
const COMMAND_OFFSET: usize = 5;

pub type Exchange = (Bytes, Option<Bytes>);

/// The conditional multipoint peer-list read.
#[allow(dead_code)]
const PEERS_COMMAND: [u8; 2] = [0x0b, 0x01];

#[allow(dead_code)]
fn peer_list_request() -> Bytes {
    encode_frame(Direction::Outbound, PEERS_COMMAND, &[]).expect("peer-list request")
}

/// One complete empty `0B 01` page: one page, first page, no peer records.
#[allow(dead_code)]
fn empty_peer_page() -> Bytes {
    encode_frame(Direction::Inbound, PEERS_COMMAND, &[1, 1]).expect("empty peer page")
}

#[allow(dead_code)]
pub struct Replay(pub VecDeque<Exchange>);
#[allow(dead_code)]
struct ReplayLink(ReplayTx, ReplayRx);
#[allow(dead_code)]
struct ReplayTx {
    exchanges: VecDeque<Exchange>,
    replies: mpsc::UnboundedSender<Bytes>,
}
struct ReplayRx(mpsc::UnboundedReceiver<Bytes>);

/// A replay that answers the conditional multipoint startup read with one empty
/// page when the next recorded exchange is not that request.
///
/// The measured dual-battery states enable multipoint, but no peer-list capture
/// exists for those models. Scenarios that exercise the peer list record their
/// own `0B 01` exchange, which is matched first; every other request must match
/// its recorded exchange exactly.
#[allow(dead_code)]
pub struct ReplayWithEmptyPeerPages(pub VecDeque<Exchange>);
#[allow(dead_code)]
struct PeerPageReplayLink(PeerPageReplayTx, ReplayRx);
#[allow(dead_code)]
struct PeerPageReplayTx {
    exchanges: VecDeque<Exchange>,
    replies: mpsc::UnboundedSender<Bytes>,
}

#[async_trait]
impl TransportProvider for ReplayWithEmptyPeerPages {
    async fn connect(
        &self,
        _target: &ConnectTarget,
    ) -> Result<Box<dyn TransportLink>, TransportError> {
        let (replies, incoming) = mpsc::unbounded_channel();
        Ok(Box::new(PeerPageReplayLink(
            PeerPageReplayTx {
                exchanges: self.0.clone(),
                replies,
            },
            ReplayRx(incoming),
        )))
    }
}

impl TransportLink for PeerPageReplayLink {
    fn split(self: Box<Self>) -> (Box<dyn LinkTx>, Box<dyn LinkRx>) {
        (Box::new(self.0), Box::new(self.1))
    }
}

#[async_trait]
impl LinkTx for PeerPageReplayTx {
    async fn send(&mut self, request: Bytes) -> Result<(), TransportError> {
        let peer_read = request == peer_list_request();
        let next_is_peer_read = self
            .exchanges
            .front()
            .is_some_and(|(expected, _)| *expected == peer_list_request());
        if peer_read && !next_is_peer_read {
            self.replies
                .send(empty_peer_page())
                .map_err(|_| TransportError::Closed)?;
            return Ok(());
        }
        let (expected, reply) = self.exchanges.pop_front().expect("next request");
        assert_eq!(request, expected);
        if let Some(reply) = reply {
            self.replies
                .send(reply)
                .map_err(|_| TransportError::Closed)?;
        }
        Ok(())
    }

    async fn close(&mut self) {
        assert!(self.exchanges.is_empty(), "every captured exchange ran");
    }
}

#[async_trait]
impl LinkRx for ReplayRx {
    async fn recv(&mut self) -> Result<Bytes, TransportError> {
        self.0.recv().await.ok_or(TransportError::Closed)
    }
}

#[async_trait]
impl TransportProvider for Replay {
    async fn connect(
        &self,
        _target: &ConnectTarget,
    ) -> Result<Box<dyn TransportLink>, TransportError> {
        let (replies, incoming) = mpsc::unbounded_channel();
        Ok(Box::new(ReplayLink(
            ReplayTx {
                exchanges: self.0.clone(),
                replies,
            },
            ReplayRx(incoming),
        )))
    }
}

impl TransportLink for ReplayLink {
    fn split(self: Box<Self>) -> (Box<dyn LinkTx>, Box<dyn LinkRx>) {
        (Box::new(self.0), Box::new(self.1))
    }
}

#[async_trait]
impl LinkTx for ReplayTx {
    async fn send(&mut self, request: Bytes) -> Result<(), TransportError> {
        // A model that reports multipoint enabled reads the peer list once
        // during synchronization. A capture that predates that read has no
        // exchange for it, so answer it with an empty single page and keep the
        // captured sequence for the operations the test describes.
        let peer_read = request.get(COMMAND_OFFSET..COMMAND_OFFSET + 2)
            == Some(DUAL_CONNECTIONS_READ.as_slice());
        let expected_peer_read = self.exchanges.front().is_some_and(|(expected, _)| {
            expected.get(COMMAND_OFFSET..COMMAND_OFFSET + 2)
                == Some(DUAL_CONNECTIONS_READ.as_slice())
        });
        if peer_read && !expected_peer_read {
            let empty = encode_frame(Direction::Inbound, DUAL_CONNECTIONS_READ, &[1, 1])
                .map_err(|_| TransportError::Closed)?;
            self.replies
                .send(empty)
                .map_err(|_| TransportError::Closed)?;
            return Ok(());
        }
        let (expected, reply) = self.exchanges.pop_front().expect("next request");
        assert_eq!(request, expected);
        if let Some(reply) = reply {
            self.replies
                .send(reply)
                .map_err(|_| TransportError::Closed)?;
        }
        Ok(())
    }

    async fn close(&mut self) {
        assert!(self.exchanges.is_empty(), "every captured exchange ran");
    }
}

//! Assemble one Multipoint read and resolve actions against complete lists.

use openscl4_models::{
    DUAL_CONNECTIONS_CONNECT_COMMAND, DUAL_CONNECTIONS_DISCONNECT_COMMAND, DualConnectionsPage,
    DualConnectionsPeers, ModelDriver, PeerCommandBody, PeerId,
};

use crate::CommandError;

/// A completed read stays sealed until the machine starts a fresh poll.
pub enum PeerPages {
    Collecting(Vec<Option<DualConnectionsPage>>),
    Complete,
}

pub enum PageUpdate {
    Ignored,
    Accepted,
    Complete(DualConnectionsPeers),
}

impl PeerPages {
    pub fn new() -> Self {
        Self::Collecting(Vec::new())
    }

    pub fn accept(&mut self, model: ModelDriver, body: &[u8]) -> PageUpdate {
        let Self::Collecting(slots) = self else {
            return PageUpdate::Ignored;
        };
        let Ok(page) = model.decode_dual_connections_page(body) else {
            return PageUpdate::Ignored;
        };
        // The model validates one-based indices. The first valid page fixes
        // the size of this read, even when the last page arrives first.
        let total = usize::from(page.total());
        if slots.is_empty() {
            slots.resize_with(total, || None);
        } else if slots.len() != total {
            return PageUpdate::Ignored;
        }
        let slot = &mut slots[usize::from(page.index() - 1)];
        if slot.is_some() {
            return PageUpdate::Ignored;
        }
        *slot = Some(page);
        if slots.iter().any(Option::is_none) {
            return PageUpdate::Accepted;
        }
        let pages = std::mem::take(slots).into_iter().flatten().collect();
        *self = Self::Complete;
        PageUpdate::Complete(DualConnectionsPeers::from_pages(pages))
    }
}

/// A connection change keeps its target through the pre-read and every poll.
#[derive(Clone, Copy)]
pub enum PeerConnection {
    Connect(PeerId),
    Disconnect(PeerId),
}

impl PeerConnection {
    pub fn peer(self) -> PeerId {
        match self {
            Self::Connect(peer) | Self::Disconnect(peer) => peer,
        }
    }

    pub fn command(self) -> [u8; 2] {
        match self {
            Self::Connect(_) => DUAL_CONNECTIONS_CONNECT_COMMAND,
            Self::Disconnect(_) => DUAL_CONNECTIONS_DISCONNECT_COMMAND,
        }
    }

    /// Only the fresh list decides whether a frame is still needed.
    pub fn prepare(
        self,
        list: &DualConnectionsPeers,
    ) -> Result<Option<PeerCommandBody>, CommandError> {
        if self.confirmed(list)? {
            return Ok(None);
        }
        if matches!(self, Self::Connect(_))
            && list.peers().iter().filter(|peer| peer.connected).count() >= 2
        {
            return Err(CommandError::TooManyConnectedPeers);
        }
        command_body(list, self.peer()).map(Some)
    }

    pub fn confirmed(self, list: &DualConnectionsPeers) -> Result<bool, CommandError> {
        let connected = list
            .peer_connected(self.peer())
            .ok_or(CommandError::PeerListChanged)?;
        Ok(connected == matches!(self, Self::Connect(_)))
    }
}

/// The position is used only for the mismatch report. The verification
/// follows the identities that must disappear and remain, in any order.
pub struct PeerRemoval {
    peer: PeerId,
    position: usize,
    expected: Vec<PeerId>,
}

impl PeerRemoval {
    pub fn prepare(
        list: &DualConnectionsPeers,
        peer: PeerId,
    ) -> Result<(Self, PeerCommandBody), CommandError> {
        let position = list.slot_of(peer).ok_or(CommandError::PeerListChanged)?;
        let body = command_body(list, peer)?;
        let expected = list
            .remaining_ids(position)
            .ok_or(CommandError::PeerListChanged)?;
        Ok((
            Self {
                peer,
                position,
                expected,
            },
            body,
        ))
    }

    pub fn verify(&self, list: &DualConnectionsPeers) -> Result<(), CommandError> {
        if list.confirms_removal(self.peer, &self.expected) {
            Ok(())
        } else {
            Err(CommandError::PeerListMismatch {
                position: self.position,
                expected: self.expected.len(),
                observed: list.len(),
            })
        }
    }
}

fn command_body(
    list: &DualConnectionsPeers,
    peer: PeerId,
) -> Result<PeerCommandBody, CommandError> {
    list.peer_command_body(peer)
        .map_err(|_| CommandError::PeerListUnavailable)
}

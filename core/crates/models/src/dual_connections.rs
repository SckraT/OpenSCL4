//! Dual-connections peer list shared by the single-peer family.
//!
//! The legacy driver reads the list with `0B 01` after a confirmed state whose
//! dual-connections flag is enabled. Every page starts with the total page
//! count and a one-based page index, followed by peer records. A record is a
//! length byte, the connection flag, six Bluetooth address bytes and a
//! zero-padded name; the length byte counts the whole record.
//!
//! Only a peer's connection state is published. Its position in the list is the
//! opaque identifier a per-peer command addresses. The six address bytes stay
//! inside the opaque page and list values because the outbound `0B 83` forget
//! command needs them; they are released only by
//! `DualConnectionsPeers::peer_command_body`, the feature-gated accessor that
//! exists to build that frame body. The accessor is compiled only for the
//! `peer-frame-internals` Cargo feature, which only `openscl4-session` enables,
//! so a default consumer of this crate cannot obtain a peer address. The name is
//! dropped while parsing, so no published entry, `Debug` form or diagnostic
//! export carries a peer identifier.

use std::fmt;

use crate::ModelError;

/// Bytes of a peer record before the name: length, flag and address.
const PEER_RECORD_HEADER: usize = 8;

/// One page of the dual-connections peer list.
///
/// The parsed page keeps each peer's address inside this value for a per-peer
/// command and exposes only connection states. The record name is dropped while
/// parsing.
#[derive(Clone, PartialEq, Eq)]
pub struct DualConnectionsPage {
    total: u8,
    index: u8,
    peers: Vec<PeerRecord>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct PeerRecord {
    connected: bool,
    address: [u8; 6],
}

/// One entry of the published dual-connections peer list.
///
/// The entry carries only the connection state; its position in the list is the
/// opaque identifier used by [`crate::DUAL_CONNECTIONS_FORGET_COMMAND`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DualConnectionsPeer {
    /// Whether the device reports this peer as connected.
    pub connected: bool,
}

impl DualConnectionsPage {
    /// Number of pages the device split its peer list into.
    pub const fn total(&self) -> u8 {
        self.total
    }

    /// Position of this page, starting at one.
    pub const fn index(&self) -> u8 {
        self.index
    }

    /// The page's peers in device order, without their identifiers.
    pub fn peers(&self) -> Vec<DualConnectionsPeer> {
        self.peers
            .iter()
            .map(|peer| DualConnectionsPeer {
                connected: peer.connected,
            })
            .collect()
    }

    /// Number of peers on this page.
    pub fn len(&self) -> usize {
        self.peers.len()
    }

    /// Whether the page carries no peer records.
    pub fn is_empty(&self) -> bool {
        self.peers.is_empty()
    }
}

impl fmt::Debug for DualConnectionsPage {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("DualConnectionsPage")
            .field("total", &self.total)
            .field("index", &self.index)
            .field("peers", &self.peers())
            .finish()
    }
}

/// The reassembled peer list of one confirmed multipoint session.
///
/// Pages are concatenated in device order. Each peer's address stays inside
/// this value so the outbound `0B 83` forget command can address it. The address
/// is released only by `DualConnectionsPeers::peer_command_body`, the
/// feature-gated accessor that exists to build that frame body; it is never
/// published as a peer entry, formatted by `Debug` or included in the diagnostic
/// export.
#[derive(Clone, PartialEq, Eq)]
pub struct DualConnectionsPeers {
    peers: Vec<PeerRecord>,
}

impl DualConnectionsPeers {
    /// Concatenates complete pages in the order the device placed them.
    pub fn from_pages(pages: Vec<DualConnectionsPage>) -> Self {
        Self {
            peers: pages.into_iter().flat_map(|page| page.peers).collect(),
        }
    }

    /// The peers in device order, without their identifiers.
    pub fn peers(&self) -> Vec<DualConnectionsPeer> {
        self.peers
            .iter()
            .map(|peer| DualConnectionsPeer {
                connected: peer.connected,
            })
            .collect()
    }

    /// Number of remembered peers.
    pub fn len(&self) -> usize {
        self.peers.len()
    }

    /// Whether the device remembered no peer.
    pub fn is_empty(&self) -> bool {
        self.peers.is_empty()
    }

    /// The six address bytes of the peer at `slot`, for the outbound `0B 83`
    /// forget command body.
    ///
    /// This is the only accessor that releases an address. The caller writes the
    /// returned body straight into the frame; no published entry, `Debug` form
    /// or diagnostic export carries it. The accessor is hidden from the public
    /// API and compiled only with the `peer-frame-internals` Cargo feature, which
    /// the session crate enables to build the frame; a default consumer of this
    /// crate cannot obtain an address.
    #[cfg(feature = "peer-frame-internals")]
    #[doc(hidden)]
    pub fn peer_command_body(&self, slot: usize) -> Result<[u8; 6], ModelError> {
        self.peers
            .get(slot)
            .map(|peer| peer.address)
            .ok_or(ModelError::InvalidDualConnectionsPeer)
    }

    /// The same list without the peer at `slot`.
    ///
    /// The remaining peers keep their order and identifiers, so a fresh list
    /// read can be compared with this value to confirm a forget action without
    /// publishing any address.
    pub fn without(&self, slot: usize) -> Option<Self> {
        if slot >= self.peers.len() {
            return None;
        }
        let mut peers = self.peers.clone();
        peers.remove(slot);
        Some(Self { peers })
    }
}

impl fmt::Debug for DualConnectionsPeers {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("DualConnectionsPeers")
            .field("peers", &self.peers())
            .finish()
    }
}

/// Decodes one `0B 01` peer-list page in the legacy container layout.
///
/// The layout is the common `DualConnectionsDevicePacket` body: the total page
/// count, the current page index starting at one and zero or more records. A
/// record whose length byte claims more name bytes than remain is clamped the
/// same way as the legacy parser, which accepts the short padding real devices
/// send. Any other deviation is rejected rather than reported as a confirmed
/// page.
pub fn decode_dual_connections_page(body: &[u8]) -> Result<DualConnectionsPage, ModelError> {
    let (total, index, mut records) = match body {
        [total, index, rest @ ..] => (*total, *index, rest),
        _ => return Err(ModelError::InvalidDualConnectionsPage),
    };
    if total == 0 || index == 0 || index > total {
        return Err(ModelError::InvalidDualConnectionsPage);
    }

    let mut peers = Vec::new();
    while !records.is_empty() {
        if records.len() < PEER_RECORD_HEADER {
            return Err(ModelError::InvalidDualConnectionsPage);
        }
        let length = usize::from(records[0]);
        if length < PEER_RECORD_HEADER {
            return Err(ModelError::InvalidDualConnectionsPage);
        }
        let connected = match records[1] {
            0 => false,
            1 => true,
            _ => return Err(ModelError::InvalidDualConnectionsPage),
        };
        let address = records[2..PEER_RECORD_HEADER]
            .try_into()
            .map_err(|_| ModelError::InvalidDualConnectionsPage)?;
        let declared_name_length = length - PEER_RECORD_HEADER;
        let name_length = declared_name_length.min(records.len() - PEER_RECORD_HEADER);
        records = &records[PEER_RECORD_HEADER + name_length..];
        peers.push(PeerRecord { connected, address });
    }

    Ok(DualConnectionsPage {
        total,
        index,
        peers,
    })
}

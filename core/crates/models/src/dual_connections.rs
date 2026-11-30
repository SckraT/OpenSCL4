//! Dual-connections peer list of the A3954 pilot.
//!
//! The legacy driver reads the list with `0B 01` after a confirmed state whose
//! dual-connections flag is enabled. Every page starts with the total page
//! count and a one-based page index, followed by peer records. A record is a
//! length byte, the connection flag, six Bluetooth address bytes and a
//! zero-padded name; the length byte counts the whole record.
//!
//! Only a peer's connection state is published. Its position in the list is the
//! opaque identifier a per-peer command addresses. The six address bytes stay
//! inside the opaque page and list values because an outbound peer command
//! needs them; no accessor returns them, and the name is dropped while parsing,
//! so neither a published entry nor the `Debug` form carries a peer identifier.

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
/// this value so an outbound peer command can address it; no accessor returns
/// or formats an address.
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

    /// The six address bytes of the peer at `slot`, for an outbound peer command.
    ///
    /// The body is written straight into the command frame; the address never
    /// leaves the session and is never published.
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

#[cfg(test)]
mod tests {
    use super::*;

    const PAGE_1: &[u8] = include_bytes!("../../../data/a3954-peers-page-1.bin");
    const PAGE_2: &[u8] = include_bytes!("../../../data/a3954-peers-page-2.bin");
    const AFTER_FORGET: &[u8] = include_bytes!("../../../data/a3954-peers-after-forget.bin");

    fn body(fixture: &[u8]) -> &[u8] {
        &fixture[9..fixture.len() - 1]
    }

    #[test]
    fn decodes_the_measured_page_layout_without_publishing_identifiers() {
        let page = decode_dual_connections_page(body(PAGE_1)).expect("measured page");
        assert_eq!(page.total(), 2);
        assert_eq!(page.index(), 1);
        assert_eq!(
            page.peers(),
            vec![
                DualConnectionsPeer { connected: true },
                DualConnectionsPeer { connected: true },
            ]
        );
        // Neither the address nor the name survives the published form.
        let debug = format!("{page:?}");
        for needle in ["02:11:22:33:44:55", "2,17,34", "Synthetic Peer One"] {
            assert!(!debug.contains(needle), "identifier leaked: {debug}");
        }
        assert!(!format!("{:?}", page.peers()).contains("Synthetic"));
    }

    #[test]
    fn reassembles_pages_in_device_order() {
        let first = decode_dual_connections_page(body(PAGE_1)).expect("page one");
        let second = decode_dual_connections_page(body(PAGE_2)).expect("page two");
        let peers = DualConnectionsPeers::from_pages(vec![first, second]);
        assert_eq!(
            peers.peers(),
            vec![
                DualConnectionsPeer { connected: true },
                DualConnectionsPeer { connected: true },
                DualConnectionsPeer { connected: false },
                DualConnectionsPeer { connected: false },
            ]
        );
        assert_eq!(peers.len(), 4);
        assert_eq!(
            peers.peer_command_body(1).expect("second address"),
            [0x02, 0x11, 0x22, 0x33, 0x44, 0x66]
        );
        assert_eq!(
            peers.peer_command_body(4),
            Err(ModelError::InvalidDualConnectionsPeer)
        );
        let remaining = peers.without(1).expect("second position");
        assert_eq!(remaining.len(), 3);
        assert_eq!(
            remaining,
            DualConnectionsPeers::from_pages(vec![
                decode_dual_connections_page(body(AFTER_FORGET)).expect("after-forget page"),
            ])
        );
        assert_eq!(peers.without(4), None);
        assert!(!format!("{peers:?}").contains("02:11:22:33:44:66"));
    }

    #[test]
    fn rejects_a_page_with_an_unknown_flag_or_layout() {
        let mut unknown_flag = body(PAGE_1).to_vec();
        unknown_flag[3] = 2;
        assert_eq!(
            decode_dual_connections_page(&unknown_flag),
            Err(ModelError::InvalidDualConnectionsPage)
        );
        assert_eq!(
            decode_dual_connections_page(&[]),
            Err(ModelError::InvalidDualConnectionsPage)
        );
        assert_eq!(
            decode_dual_connections_page(&[0, 1]),
            Err(ModelError::InvalidDualConnectionsPage)
        );
        assert_eq!(
            decode_dual_connections_page(&[1, 2]),
            Err(ModelError::InvalidDualConnectionsPage)
        );
        assert_eq!(
            decode_dual_connections_page(&[1, 1, 0x28]),
            Err(ModelError::InvalidDualConnectionsPage)
        );
        let mut short_record = body(PAGE_1).to_vec();
        short_record[2] = 7;
        assert_eq!(
            decode_dual_connections_page(&short_record),
            Err(ModelError::InvalidDualConnectionsPage)
        );
    }
}

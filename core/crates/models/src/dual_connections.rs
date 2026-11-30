//! Dual-connections peer list shared by the models that report it.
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

/// Bytes of the Bluetooth address inside a peer record.
const PEER_ADDRESS_LEN: usize = 6;

/// The connection flag and the internal address of one remembered peer.
#[derive(Clone, Copy, PartialEq, Eq)]
struct PeerRecord {
    connected: bool,
    address: [u8; PEER_ADDRESS_LEN],
}

impl PeerRecord {
    fn published(self) -> DualConnectionsPeer {
        DualConnectionsPeer {
            connected: self.connected,
        }
    }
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
        self.peers.iter().map(|peer| peer.published()).collect()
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
        self.peers.iter().map(|peer| peer.published()).collect()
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
    pub fn peer_command_body(&self, slot: usize) -> Result<[u8; PEER_ADDRESS_LEN], ModelError> {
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

    const PEERS: &[u8] = include_bytes!("../../../data/a3062-dual-connections.bin");

    /// The captured frame body starts after the nine header bytes and excludes
    /// the checksum.
    fn captured_body() -> &'static [u8] {
        assert_eq!(PEERS[5..7], [0x0b, 0x01]);
        &PEERS[9..PEERS.len() - 1]
    }

    #[test]
    fn the_remaining_lists_are_told_apart_by_their_identifiers() {
        // Two remembered peers can publish the same connection flag. Removing
        // the first or the second position leaves the same published flags, so
        // only the retained addresses distinguish the expected lists.
        let records = [
            (1, [0x02, 0x00, 0x00, 0x00, 0x00, 0x01]),
            (1, [0x02, 0x00, 0x00, 0x00, 0x00, 0x02]),
        ];
        let page = decode_dual_connections_page(&page_with(&records)).expect("synthetic page");
        assert_eq!(
            page.peers(),
            [
                DualConnectionsPeer { connected: true },
                DualConnectionsPeer { connected: true },
            ]
        );

        let list = DualConnectionsPeers::from_pages(vec![page]);
        let without_first = list.without(0).expect("first position");
        let without_second = list.without(1).expect("second position");
        assert_eq!(without_first.peers(), without_second.peers());
        assert_ne!(
            without_first, without_second,
            "the remaining lists must keep the identifiers of the kept peer"
        );
        assert_eq!(
            without_first.peer_command_body(0),
            Ok([0x02, 0x00, 0x00, 0x00, 0x00, 0x02])
        );
        assert_eq!(
            without_second.peer_command_body(0),
            Ok([0x02, 0x00, 0x00, 0x00, 0x00, 0x01])
        );
    }

    /// Builds a one-page body with a 40-byte record per `(flag, address)`.
    fn page_with(records: &[(u8, [u8; PEER_ADDRESS_LEN])]) -> Vec<u8> {
        let mut body = vec![1, 1];
        for (flag, address) in records {
            body.push(0x28);
            body.push(*flag);
            body.extend_from_slice(address);
            body.extend_from_slice(&[0; 32]);
        }
        body
    }

    #[test]
    fn decodes_the_captured_page_without_publishing_identifiers() {
        let page = decode_dual_connections_page(captured_body()).expect("captured page");
        assert_eq!((page.total(), page.index()), (1, 1));
        assert_eq!(page.len(), 2);
        assert!(!page.is_empty());
        assert_eq!(
            page.peers(),
            [
                DualConnectionsPeer { connected: true },
                DualConnectionsPeer { connected: false },
            ]
        );
        let debug = format!("{page:?}");
        assert!(!debug.contains("Desktop"));
        assert!(!debug.contains("Phone model"));
        assert!(!debug.contains("2, 0, 0, 0, 0, 1"));
    }

    #[test]
    fn clamps_a_short_name_padding_like_the_legacy_parser() {
        // A real device has been observed claiming a longer name than the final
        // page carries. The legacy parser clamps it to the bytes that remain;
        // the capture's last record claims 32 name bytes, so raising its length
        // byte by eight exercises that clamp.
        let mut body = captured_body().to_vec();
        body[42] = 0x30;
        let page = decode_dual_connections_page(&body).expect("short padding");
        assert_eq!(page.len(), 2);
        assert_eq!(page.peers()[1], DualConnectionsPeer { connected: false });

        // A record is rejected when its length byte leaves no room for the
        // header even though the remaining bytes would fit it.
        let mut truncated = captured_body().to_vec();
        truncated[2] = 0x07;
        assert_eq!(
            decode_dual_connections_page(&truncated),
            Err(ModelError::InvalidDualConnectionsPage)
        );
    }

    #[test]
    fn rejects_record_layouts_that_cannot_be_a_confirmed_page() {
        for body in [
            Vec::new(),
            vec![1],
            vec![0, 0],
            vec![1, 2],
            vec![1, 1, 0x28],
            vec![1, 1, 0x07, 0, 0, 0, 0, 0, 0],
            vec![1, 1, 0x28, 2, 0, 0, 0, 0, 0],
        ] {
            assert_eq!(
                decode_dual_connections_page(&body).map_err(|_| ()),
                Err(()),
                "body {body:?}"
            );
        }
    }
}

//! Dual-connections peer list shared by every model that reads it.
//!
//! The legacy driver reads the list with `0B 01` after a confirmed state whose
//! dual-connections flag is enabled. Every page starts with the total page
//! count and a one-based page index, followed by peer records. A record is a
//! length byte, the connection flag, six Bluetooth address bytes and a
//! zero-padded name; the length byte counts the whole record.
//!
//! A published entry carries the peer's connection state and its opaque
//! [`PeerId`]. The id is stable for a remembered peer within the list, so a
//! command built from one snapshot still addresses the same device after the
//! list shifts; the six address bytes stay inside the opaque page and list
//! values because the outbound `0B 83` forget command needs them, and they are
//! released only as the opaque [`PeerCommandBody`] returned by
//! [`DualConnectionsPeers::peer_command_body`]. The published interface,
//! `Debug`, the logs and the diagnostic export keep addresses out: [`PeerId`]
//! exposes no bytes, the command body prints no field, and the name is dropped
//! while parsing. The raw bytes are reachable only through the internal,
//! doc-hidden `PeerCommandBody::into_frame_body` hook compiled with the
//! `peer-frame-internals` Cargo feature. That hook is an integration seam, not
//! a privacy barrier: Cargo unifies features, so a crate that depends on both
//! `openscl4-models` and `openscl4-session` compiles it as well.
//!
//! The single `DualConnectionsPeers`/`PeerCommandBody` pair is shared by the
//! A3035/A3040 family and the A3005, so every model that registers the legacy
//! dual-connections module builds its `0B 83` body through the same opaque
//! value. The page container is decoded by [`decode_dual_connections_page`] for
//! all of them.

use std::fmt;

use crate::ModelError;

/// Bytes of a peer record before the name: length, flag and address.
const PEER_RECORD_HEADER: usize = 8;

/// Bytes of the Bluetooth address inside a peer record.
const PEER_ADDRESS_LEN: usize = 6;

/// The opaque identity of one remembered peer.
///
/// The value wraps the six address bytes with no accessor: it exists so a
/// caller can address one peer of the confirmed list and have the session
/// reject a command whose peer is no longer listed. The identity is stable for
/// a remembered device, so it keeps addressing that peer when other peers are
/// forgotten and the list shifts. Equality compares the whole identity; a value
/// can only be obtained from a confirmed list or page, never constructed by a
/// caller. [`fmt::Debug`] prints no field, so the token never reveals an
/// address.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct PeerId {
    address: [u8; PEER_ADDRESS_LEN],
}

impl PeerId {
    const fn new(address: [u8; PEER_ADDRESS_LEN]) -> Self {
        Self { address }
    }
}

impl fmt::Debug for PeerId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("<redacted-peer-id>")
    }
}

/// The opaque body of one outbound per-peer command.
///
/// The value carries the six address bytes the `0B 83` frame needs, but the
/// published API exposes no bytes: `Debug` prints no field and no accessor
/// available without the internal feature returns or formats an address. The
/// raw bytes are reachable only through the internal, doc-hidden
/// `into_frame_body` hook compiled with the `peer-frame-internals` feature. The
/// feature is off by default and enabled by `openscl4-session`, which needs the
/// bytes for the outbound frame; it is an internal integration seam, not a
/// barrier, because Cargo unifies features and a crate that depends on both
/// `openscl4-models` and `openscl4-session` compiles it too.
#[cfg_attr(
    not(feature = "peer-frame-internals"),
    doc = r#"
A build of this crate that does not enable the internal feature compiles no
method that converts the body to raw bytes, so this does not compile:

```compile_fail
use openscl4_models::{DualConnectionsPeers, decode_dual_connections_page};

let page = decode_dual_connections_page(&[
    1, 1, 0x28, 1, 0x02, 0x00, 0x00, 0x00, 0x00, 0x01,
])
.expect("one-page peer list");
let peers = DualConnectionsPeers::from_pages(vec![page]);
let id = peers.peers()[0].id;
let _body: [u8; 6] = peers
    .peer_command_body(id)
    .expect("missing peer")
    .into_frame_body();
```
"#
)]
#[derive(Clone, Copy)]
pub struct PeerCommandBody {
    // Read only by the internal `into_frame_body` hook, which a default build
    // does not compile.
    #[cfg_attr(not(feature = "peer-frame-internals"), allow(dead_code))]
    body: [u8; PEER_ADDRESS_LEN],
}

impl PeerCommandBody {
    /// Wraps the six address bytes of one peer.
    pub(crate) const fn new(body: [u8; PEER_ADDRESS_LEN]) -> Self {
        Self { body }
    }

    /// The six raw bytes of the `0B 83` frame body.
    ///
    /// This is an internal integration hook between `openscl4-models` and the
    /// session, not part of the published API: it is compiled only with the
    /// `peer-frame-internals` feature, hidden from the generated documentation
    /// and called only when the session prepares the outbound frame. It is not
    /// a privacy barrier: Cargo unifies features, so a crate that depends on
    /// both `openscl4-models` and `openscl4-session` also compiles this hook.
    /// The guarantee is that the published values, `Debug`, the logs and the
    /// diagnostic export never format an address.
    #[cfg(feature = "peer-frame-internals")]
    #[doc(hidden)]
    pub const fn into_frame_body(self) -> [u8; PEER_ADDRESS_LEN] {
        self.body
    }
}

impl fmt::Debug for PeerCommandBody {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("<redacted-peer-command-body>")
    }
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

#[derive(Clone, Copy, PartialEq, Eq)]
struct PeerRecord {
    connected: bool,
    address: [u8; PEER_ADDRESS_LEN],
}

/// One entry of the published dual-connections peer list.
///
/// The entry carries the peer's opaque [`PeerId`] and its connection state. A
/// per-peer command addresses the entry by [`Self::id`], which stays valid for
/// the same remembered device even when the list order changes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DualConnectionsPeer {
    /// The opaque identity of the peer. Stable for the same remembered device
    /// within the list; address-free in every published form.
    pub id: PeerId,
    /// Whether the device reports this peer as connected.
    pub connected: bool,
}

impl DualConnectionsPeer {
    fn new(record: &PeerRecord) -> Self {
        Self {
            id: PeerId::new(record.address),
            connected: record.connected,
        }
    }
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

    /// The page's peers in device order, each with its opaque identity.
    pub fn peers(&self) -> Vec<DualConnectionsPeer> {
        self.peers.iter().map(DualConnectionsPeer::new).collect()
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
/// this value so the outbound `0B 83` forget command can address it. The
/// published entries keep the connection state and an equality-only
/// [`PeerId`]; [`Self::peer_id`] and [`Self::slot_of`] map between the two, and
/// the internal frame hook is the only place where the bytes leave the value.
/// The `Debug` form and the diagnostic export never format an address.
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

    /// The peers in device order, each with its opaque identity.
    pub fn peers(&self) -> Vec<DualConnectionsPeer> {
        self.peers.iter().map(DualConnectionsPeer::new).collect()
    }

    /// Number of remembered peers.
    pub fn len(&self) -> usize {
        self.peers.len()
    }

    /// Whether the device remembered no peer.
    pub fn is_empty(&self) -> bool {
        self.peers.is_empty()
    }

    /// The opaque identity of the peer at `slot`.
    ///
    /// The identity is a stable equality token for the remembered device, so a
    /// caller can submit it later and still address the same peer after the
    /// list shifted. It exposes no bytes.
    pub fn peer_id(&self, slot: usize) -> Option<PeerId> {
        self.peers.get(slot).map(|peer| PeerId::new(peer.address))
    }

    /// The zero-based position of the identified peer, if it is still listed.
    pub fn slot_of(&self, id: PeerId) -> Option<usize> {
        self.peers
            .iter()
            .position(|peer| peer.address == id.address)
    }

    /// The identities remaining after removing the peer at `slot`.
    ///
    /// The value keeps the device order of the remaining peers; comparing it
    /// with a fresh list through [`Self::has_same_ids`] confirms a forget action
    /// without publishing any address. `None` means the position is outside the
    /// list.
    pub fn remaining_ids(&self, slot: usize) -> Option<Vec<PeerId>> {
        (slot < self.peers.len()).then(|| {
            self.peers
                .iter()
                .enumerate()
                .filter(|(index, _)| *index != slot)
                .map(|(_, peer)| PeerId::new(peer.address))
                .collect()
        })
    }

    /// Whether this list remembers exactly the given peer identities.
    ///
    /// The comparison is a multiset comparison: the order of the peers and
    /// their connection flags do not matter, so a neighbour that reconnected or
    /// moved between the forget command and the control read never turns a
    /// correct removal into a mismatch.
    pub fn has_same_ids(&self, expected: &[PeerId]) -> bool {
        if self.peers.len() != expected.len() {
            return false;
        }
        let mut unmatched = expected.to_vec();
        for peer in &self.peers {
            let identity = PeerId::new(peer.address);
            let Some(index) = unmatched.iter().position(|expected| *expected == identity) else {
                return false;
            };
            unmatched.swap_remove(index);
        }
        true
    }

    /// The connection state of the identified peer, if it is still listed.
    ///
    /// A connect or disconnect action confirms itself from this flag on a
    /// fresh list read; `None` means the list no longer remembers the peer.
    pub fn peer_connected(&self, id: PeerId) -> Option<bool> {
        self.peers
            .iter()
            .find(|peer| peer.address == id.address)
            .map(|peer| peer.connected)
    }

    /// The opaque body of the per-peer command for the identified peer.
    ///
    /// The returned value carries the address but exposes no bytes. The session
    /// prepares the command frame from it with the internal, doc-hidden
    /// `PeerCommandBody::into_frame_body` hook, which is compiled only with the
    /// `peer-frame-internals` feature that `openscl4-session` enables. The hook
    /// is an integration seam rather than a barrier against a crate that
    /// already compiles the session. A peer that is no longer listed is an
    /// [`ModelError::InvalidDualConnectionsPeer`].
    pub fn peer_command_body(&self, id: PeerId) -> Result<PeerCommandBody, ModelError> {
        let Some(slot) = self.slot_of(id) else {
            return Err(ModelError::InvalidDualConnectionsPeer);
        };
        self.peers
            .get(slot)
            .map(|peer| PeerCommandBody::new(peer.address))
            .ok_or(ModelError::InvalidDualConnectionsPeer)
    }

    /// The same list without the peer at `slot`.
    ///
    /// The remaining peers keep their order and identifiers. The session does
    /// not compare this value with a fresh list to confirm a forget: a
    /// neighbour can reconnect or move between the command and the control
    /// read, so the confirmation compares identity sets through
    /// [`Self::remaining_ids`] and [`Self::has_same_ids`] instead.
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

    /// The published connection flags of a peer sequence, in device order.
    fn flags(peers: &[DualConnectionsPeer]) -> Vec<bool> {
        peers.iter().map(|peer| peer.connected).collect()
    }

    #[test]
    fn decodes_the_measured_page_layout_without_publishing_identifiers() {
        let page = decode_dual_connections_page(body(PAGE_1)).expect("measured page");
        assert_eq!(page.total(), 2);
        assert_eq!(page.index(), 1);
        assert_eq!(flags(&page.peers()), vec![true, true]);
        // Neither the address nor the name survives the published form.
        let debug = format!("{page:?}");
        for needle in ["02:11:22:33:44:55", "2,17,34", "Synthetic Peer One"] {
            assert!(!debug.contains(needle), "identifier leaked: {debug}");
        }
        assert!(!format!("{:?}", page.peers()).contains("Synthetic"));
        assert_eq!(
            format!("{:?}", page.peers()[0].id),
            "<redacted-peer-id>",
            "the opaque identity prints no address bytes"
        );
    }

    #[test]
    fn reassembles_pages_in_device_order() {
        let first = decode_dual_connections_page(body(PAGE_1)).expect("page one");
        let second = decode_dual_connections_page(body(PAGE_2)).expect("page two");
        let peers = DualConnectionsPeers::from_pages(vec![first, second]);
        assert_eq!(flags(&peers.peers()), vec![true, true, false, false]);
        assert_eq!(peers.len(), 4);
        // The address stays inside the opaque body: the published interface
        // exposes the identity only as an equality token and the command body
        // only as an opaque value.
        let remaining = peers.without(1).expect("second position");
        let removed = peers.peer_id(1).expect("second identity");
        assert_eq!(
            remaining.peer_command_body(removed).err(),
            Some(ModelError::InvalidDualConnectionsPeer)
        );
        assert_eq!(remaining.len(), 3);
        assert_eq!(
            remaining,
            DualConnectionsPeers::from_pages(vec![
                decode_dual_connections_page(body(AFTER_FORGET)).expect("after-forget page"),
            ])
        );
        assert_eq!(peers.without(4), None);
        assert!(!format!("{peers:?}").contains("Synthetic"));
        assert!(!format!("{peers:?}").contains("02:11"));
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

    const A3062_PEERS: &[u8] = include_bytes!("../../../data/a3062-dual-connections.bin");

    /// The captured A3062 frame body starts after the nine header bytes and
    /// excludes the checksum.
    fn captured_body() -> &'static [u8] {
        assert_eq!(A3062_PEERS[5..7], [0x0b, 0x01]);
        &A3062_PEERS[9..A3062_PEERS.len() - 1]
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
    fn the_remaining_lists_are_told_apart_by_their_identities() {
        // Two remembered peers can publish the same connection flag. Removing
        // the first or the second position leaves the same published flags, so
        // only the retained opaque identities distinguish the expected lists.
        let records = [
            (1, [0x02, 0x00, 0x00, 0x00, 0x00, 0x01]),
            (1, [0x02, 0x00, 0x00, 0x00, 0x00, 0x02]),
        ];
        let page = decode_dual_connections_page(&page_with(&records)).expect("synthetic page");
        assert_eq!(flags(&page.peers()), [true, true]);

        let list = DualConnectionsPeers::from_pages(vec![page]);
        let without_first = list.without(0).expect("first position");
        let without_second = list.without(1).expect("second position");
        assert_eq!(
            flags(&without_first.peers()),
            flags(&without_second.peers())
        );
        assert_ne!(
            without_first, without_second,
            "the remaining lists must keep the identities of the kept peer"
        );
        assert_ne!(
            ids(&without_first),
            ids(&without_second),
            "the opaque identities tell the two remaining lists apart"
        );
        for peer in [&without_first, &without_second] {
            let id = peer.peer_id(0).expect("remaining identity");
            peer.peer_command_body(id)
                .expect("the kept peer is addressable");
        }
        assert!(!without_first.has_same_ids(&ids(&without_second)));
    }

    /// The opaque identities of every peer, in device order.
    fn ids(peers: &DualConnectionsPeers) -> Vec<PeerId> {
        peers.peers().iter().map(|peer| peer.id).collect()
    }

    #[test]
    fn a_peer_id_keeps_addressing_the_same_device_after_the_list_shifts() {
        // Forgetting the first peer shifts the others. The id obtained from the
        // old list must still name the same device in the new one; a removed
        // peer is no longer addressable, which is what lets the session reject a
        // stale command before it forgets the peer that moved into the position.
        let records = [
            (1, [0x02, 0x00, 0x00, 0x00, 0x00, 0x01]),
            (0, [0x02, 0x00, 0x00, 0x00, 0x00, 0x02]),
            (1, [0x02, 0x00, 0x00, 0x00, 0x00, 0x03]),
        ];
        let page = decode_dual_connections_page(&page_with(&records)).expect("synthetic page");
        let list = DualConnectionsPeers::from_pages(vec![page]);
        let a = list.peer_id(0).expect("first identity");
        let b = list.peer_id(1).expect("second identity");
        let c = list.peer_id(2).expect("third identity");

        let shifted = list.without(0).expect("a supported removal");
        assert_eq!(shifted.slot_of(a), None, "a forgotten peer is not listed");
        assert_eq!(shifted.slot_of(b), Some(0), "the shifted peer keeps its id");
        assert_eq!(shifted.slot_of(c), Some(1));
        assert_eq!(shifted.len(), 2);
        assert_eq!(
            shifted.remaining_ids(0),
            Some(vec![c]),
            "the submission removes the peer that shifted into the position"
        );
        assert!(shifted.has_same_ids(&[b, c]));
        assert!(!shifted.has_same_ids(&[a, c]));
        assert_eq!(shifted.peer_id(0), Some(b));
        assert_eq!(list.peer_id(3), None);
    }

    #[cfg(feature = "peer-frame-internals")]
    #[test]
    fn a_peer_id_selects_the_address_of_the_addressed_peer() {
        let records = [
            (1, [0x02, 0x00, 0x00, 0x00, 0x00, 0x01]),
            (1, [0x02, 0x00, 0x00, 0x00, 0x00, 0x02]),
        ];
        let page = decode_dual_connections_page(&page_with(&records)).expect("synthetic page");
        let list = DualConnectionsPeers::from_pages(vec![page]);
        let first = list.peer_id(0).expect("first identity");
        let second = list.peer_id(1).expect("second identity");
        assert_eq!(
            list.peer_command_body(second)
                .map(PeerCommandBody::into_frame_body),
            Ok([0x02, 0x00, 0x00, 0x00, 0x00, 0x02])
        );
        assert_eq!(
            list.peer_command_body(first)
                .map(PeerCommandBody::into_frame_body),
            Ok([0x02, 0x00, 0x00, 0x00, 0x00, 0x01])
        );
    }

    #[test]
    fn decodes_the_captured_page_without_publishing_identifiers() {
        let page = decode_dual_connections_page(captured_body()).expect("captured page");
        assert_eq!((page.total(), page.index()), (1, 1));
        assert_eq!(page.len(), 2);
        assert!(!page.is_empty());
        assert_eq!(flags(&page.peers()), [true, false]);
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
        assert!(!page.peers()[1].connected);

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

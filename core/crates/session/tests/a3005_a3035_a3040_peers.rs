//! End-to-end multipoint peer connect/disconnect parity for the Q11i (A3005),
//! Space One (A3035) and Space Q45 (A3040) pilots.
//!
//! Each of the three models registers the shared legacy dual-connections
//! module: after a state whose multipoint flag is enabled its driver reads the
//! `0B 01` peer list, and the shared state modifier sends the `0B 82` connect
//! and `0B 81` disconnect frames built from the selected peer's six address
//! bytes. The firmware sends no response of its own for either frame, so this
//! suite follows the A3062/A3954 contract:
//!
//! - a fresh complete `0B 01` list is read before any decision (no-op, the
//!   two-connected-source limit and the target address); the published
//!   snapshot may predate a connection change and never decides;
//! - a connect with two active sources is rejected with the typed
//!   `TooManyConnectedPeers` before any frame;
//! - the frame addresses the submitted opaque `PeerId`, so a target that
//!   moved keeps being addressed and a target that vanished from the fresh
//!   list is a typed `PeerListChanged` (also when another peer took its old
//!   slot);
//! - only a fresh complete list after the frame, showing the expected flag for
//!   the same `PeerId`, confirms the action; every read and the frame share one
//!   four-second deadline and an incomplete list stays unconfirmed;
//! - a missing page before the frame is a typed `ReadTimeout`, never a
//!   successful no-op; a missing page after the frame stays `Unconfirmed`.
//!
//! The peer identifiers never leave the opaque list value: the published
//! entries and `Debug` carry only connection flags and the six address bytes
//! stay inside `DualConnectionsPeers` for the outbound frame. The diagnostic
//! export masks the `0B 81`/`0B 82` body.
//!
//! ## Reply fixture provenance and masking
//!
//! The page container is the legacy `DualConnectionsDevicePacket` layout
//! (`lib/src/devices/soundcore/common/packet/inbound/dual_connections_device.rs`):
//! the total page count, a one-based page index, then 40-byte records of a
//! length byte `0x28`, the connection flag, six Bluetooth address bytes and a
//! zero-padded 32-byte name. The outbound `0B 81`/`0B 82` frame is the six
//! address bytes of the addressed record
//! (`lib/src/devices/soundcore/common/packet/outbound/dual_connections.rs`).
//!
//! **No physical peer-list capture exists for A3005, A3035 or A3040**, so the
//! pages are `protocolFixture`s built from that container and not a measured
//! model reply. The A3005 pages are the complete checked-in fixture
//! `core/data/a3005-peers-page-{1,2}.bin` (two pages, three records); the
//! A3035 and A3040 pages below are complete inbound frames in the same
//! container, one model-specific fixture each. Every address is a synthetic
//! placeholder (`02 11 22 33 44 55..77` for A3005, `02 30 35 00 00 01..03` for
//! A3035, `02 30 40 00 00 01..03` for A3040) and the names are synthetic
//! placeholders too; no real peer identifier is committed. The frame checksum
//! is the legacy additive sum. The confirmation pages are explicitly derived
//! protocol frames: only the page envelope, record order and documented
//! connection-flag byte change, never the parser or the session under test.

#![forbid(unsafe_code)]

#[cfg(test)]
#[path = "support/capture_replay.rs"]
mod capture_replay;

#[cfg(test)]
#[path = "support/delayed_replay.rs"]
mod delayed_replay;

#[cfg(test)]
mod tests {
    use std::{collections::VecDeque, fs, time::Duration};

    use bytes::Bytes;
    use openscl4_models::{
        A3005_DUAL_CONNECTIONS, A3035_DUAL_CONNECTIONS, A3040_DUAL_CONNECTIONS,
        DUAL_CONNECTIONS_CONNECT_COMMAND, DUAL_CONNECTIONS_DISCONNECT_COMMAND,
        DUAL_CONNECTIONS_PEERS_COMMAND, DualConnectionsPeers, IDENTITY_COMMAND, STATE_COMMAND,
        decode_dual_connections_page,
    };
    use openscl4_protocol::{Direction, FrameDecoder, encode_frame};
    use openscl4_session::{
        CommandError, CommandOutcome, CommandResult, ConnectionState, DeviceState, DispatchError,
        IoStage, ModelDriver, PeerId, PendingCommand, SessionCommand, SessionError, SessionHandle,
        SessionRunner,
    };
    use openscl4_transport::{ConnectTarget, RedactedMac};

    use super::capture_replay::{Exchange, Replay};
    use super::delayed_replay::{ChunkedReply, DelayedReplay};

    /// The `0B 84` multipoint enable switch shared by the three models.
    const DUAL_CONNECTIONS_COMMAND: [u8; 2] = [0x0b, 0x84];

    /// Complete inbound `01 01` frames from `core/data`.
    const A3005_STATE: &[u8] = include_bytes!("../../../data/a3005-pilot-state.bin");
    const A3035_STATE: &[u8] = include_bytes!("../../../data/a3035-state-reference.bin");
    const A3040_STATE: &[u8] = include_bytes!("../../../data/a3040-state-reference.bin");

    /// The fixed Q11i `0B 01` pages: page one keeps the first source connected
    /// and the second remembered, page two keeps the third remembered.
    const A3005_PEERS_PAGE_1: &[u8] = include_bytes!("../../../data/a3005-peers-page-1.bin");
    const A3005_PEERS_PAGE_2: &[u8] = include_bytes!("../../../data/a3005-peers-page-2.bin");

    /// A3035's complete two-page `0B 01` reply protocol fixture.
    ///
    /// Derived from the legacy `DualConnectionsDevicePacket` container: page
    /// one carries the connected first source and the remembered second, page
    /// two the remembered third, so the fixture exercises page reassembly. The
    /// addresses and names are synthetic placeholders and the checksum is the
    /// legacy additive sum; no physical A3035 capture exists.
    const A3035_PEERS_PAGE_1: &[u8] = &[
        0x09, 0xff, 0x00, 0x00, 0x01, 0x0b, 0x01, 0x5c, 0x00, 0x02, 0x01, 0x28, 0x01, 0x02, 0x30,
        0x35, 0x00, 0x00, 0x01, 0x41, 0x33, 0x30, 0x33, 0x35, 0x20, 0x50, 0x65, 0x65, 0x72, 0x20,
        0x4f, 0x6e, 0x65, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
        0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x28, 0x00, 0x02, 0x30, 0x35, 0x00, 0x00, 0x02, 0x41,
        0x33, 0x30, 0x33, 0x35, 0x20, 0x50, 0x65, 0x65, 0x72, 0x20, 0x54, 0x77, 0x6f, 0x00, 0x00,
        0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
        0x00, 0xa2,
    ];
    const A3035_PEERS_PAGE_2: &[u8] = &[
        0x09, 0xff, 0x00, 0x00, 0x01, 0x0b, 0x01, 0x34, 0x00, 0x02, 0x02, 0x28, 0x00, 0x02, 0x30,
        0x35, 0x00, 0x00, 0x03, 0x41, 0x33, 0x30, 0x33, 0x35, 0x20, 0x50, 0x65, 0x65, 0x72, 0x20,
        0x54, 0x68, 0x72, 0x65, 0x65, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
        0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0xaf,
    ];

    /// A3040's complete two-page `0B 01` reply protocol fixture.
    ///
    /// Same container and derivation as the A3035 fixture, with the model's own
    /// synthetic identifiers; no physical A3040 capture exists.
    const A3040_PEERS_PAGE_1: &[u8] = &[
        0x09, 0xff, 0x00, 0x00, 0x01, 0x0b, 0x01, 0x5c, 0x00, 0x02, 0x01, 0x28, 0x01, 0x02, 0x30,
        0x40, 0x00, 0x00, 0x01, 0x41, 0x33, 0x30, 0x34, 0x30, 0x20, 0x50, 0x65, 0x65, 0x72, 0x20,
        0x4f, 0x6e, 0x65, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
        0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x28, 0x00, 0x02, 0x30, 0x40, 0x00, 0x00, 0x02, 0x41,
        0x33, 0x30, 0x34, 0x30, 0x20, 0x50, 0x65, 0x65, 0x72, 0x20, 0x54, 0x77, 0x6f, 0x00, 0x00,
        0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
        0x00, 0xb0,
    ];
    const A3040_PEERS_PAGE_2: &[u8] = &[
        0x09, 0xff, 0x00, 0x00, 0x01, 0x0b, 0x01, 0x34, 0x00, 0x02, 0x02, 0x28, 0x00, 0x02, 0x30,
        0x40, 0x00, 0x00, 0x03, 0x41, 0x33, 0x30, 0x34, 0x30, 0x20, 0x50, 0x65, 0x65, 0x72, 0x20,
        0x54, 0x68, 0x72, 0x65, 0x65, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
        0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0xb6,
    ];

    /// One model's complete peer-list fixture and the synthetic identifiers of
    /// its three records in device order.
    struct PeerFixture {
        model: ModelDriver,
        state: &'static [u8],
        /// Body offset of the model's multipoint enabled flag.
        dual_offset: usize,
        page_1: &'static [u8],
        page_2: &'static [u8],
        /// Synthetic addresses of the three records; never published.
        addresses: [[u8; 6]; 3],
        /// Synthetic names of the three records; dropped while parsing.
        names: [&'static str; 3],
    }

    fn fixtures() -> [PeerFixture; 3] {
        [
            PeerFixture {
                model: ModelDriver::A3005,
                state: A3005_STATE,
                dual_offset: A3005_DUAL_CONNECTIONS,
                page_1: A3005_PEERS_PAGE_1,
                page_2: A3005_PEERS_PAGE_2,
                addresses: [
                    [0x02, 0x11, 0x22, 0x33, 0x44, 0x55],
                    [0x02, 0x11, 0x22, 0x33, 0x44, 0x66],
                    [0x02, 0x11, 0x22, 0x33, 0x44, 0x77],
                ],
                names: [
                    "Synthetic Peer One",
                    "Synthetic Peer Two",
                    "Synthetic Peer Three",
                ],
            },
            PeerFixture {
                model: ModelDriver::A3035,
                state: A3035_STATE,
                dual_offset: A3035_DUAL_CONNECTIONS,
                page_1: A3035_PEERS_PAGE_1,
                page_2: A3035_PEERS_PAGE_2,
                addresses: [
                    [0x02, 0x30, 0x35, 0x00, 0x00, 0x01],
                    [0x02, 0x30, 0x35, 0x00, 0x00, 0x02],
                    [0x02, 0x30, 0x35, 0x00, 0x00, 0x03],
                ],
                names: ["A3035 Peer One", "A3035 Peer Two", "A3035 Peer Three"],
            },
            PeerFixture {
                model: ModelDriver::A3040,
                state: A3040_STATE,
                dual_offset: A3040_DUAL_CONNECTIONS,
                page_1: A3040_PEERS_PAGE_1,
                page_2: A3040_PEERS_PAGE_2,
                addresses: [
                    [0x02, 0x30, 0x40, 0x00, 0x00, 0x01],
                    [0x02, 0x30, 0x40, 0x00, 0x00, 0x02],
                    [0x02, 0x30, 0x40, 0x00, 0x00, 0x03],
                ],
                names: ["A3040 Peer One", "A3040 Peer Two", "A3040 Peer Three"],
            },
        ]
    }

    impl PeerFixture {
        /// The complete two-page startup reply of the fixture.
        fn initial_list(&self) -> Bytes {
            peer_chunk(&[
                Bytes::from_static(self.page_1),
                Bytes::from_static(self.page_2),
            ])
        }

        /// The fixed state body with the documented multipoint flag enabled.
        fn enabled_state(&self) -> Vec<u8> {
            let mut body = frame_body(self.state);
            body[self.dual_offset] = 1;
            body
        }

        /// The fixed state body with the documented multipoint flag disabled.
        fn disabled_state(&self) -> Vec<u8> {
            let mut body = frame_body(self.state);
            body[self.dual_offset] = 0;
            body
        }
    }

    fn request(command: [u8; 2], body: &[u8]) -> Bytes {
        encode_frame(Direction::Outbound, command, body).expect("outbound frame")
    }

    fn inbound(command: [u8; 2], body: &[u8]) -> Bytes {
        encode_frame(Direction::Inbound, command, body).expect("inbound frame")
    }

    /// The body of one complete fixed inbound frame.
    fn frame_body(fixture: &[u8]) -> Vec<u8> {
        let mut decoder = FrameDecoder::default();
        decoder.push(fixture);
        let frame = decoder
            .next_frame()
            .expect("valid fixture")
            .expect("complete fixture");
        assert_eq!(frame.direction, Direction::Inbound);
        frame.body.to_vec()
    }

    /// Concatenates complete inbound frames the way one transport chunk
    /// carries the consecutive pages of a list.
    fn peer_chunk(pages: &[Bytes]) -> Bytes {
        Bytes::from(
            pages
                .iter()
                .flat_map(|page| page.iter().copied())
                .collect::<Vec<_>>(),
        )
    }

    /// One inbound `0B 01` page in the documented legacy container.
    ///
    /// Only the page envelope, record order and connection flags change; the
    /// records keep the fixture's synthetic addresses and a zero-padded name
    /// field. This is an explicitly derived protocol fixture, not a captured
    /// reply, and it never goes through the peer parser under test.
    fn peer_page(total: u8, index: u8, records: &[([u8; 6], bool)]) -> Bytes {
        let mut body = vec![total, index];
        for (address, connected) in records {
            body.push(0x28);
            body.push(u8::from(*connected));
            body.extend_from_slice(address);
            // The fixed record header is eight bytes; the name field pads the
            // record to the legacy 40-byte length.
            body.resize(body.len() + 32, 0);
        }
        inbound(DUAL_CONNECTIONS_PEERS_COMMAND, &body)
    }

    /// The fixture's two-page list re-encoded with the given connection flags.
    fn list_with_flags(fixture: &PeerFixture, flags: [bool; 3]) -> Bytes {
        peer_chunk(&[
            peer_page(
                2,
                1,
                &[
                    (fixture.addresses[0], flags[0]),
                    (fixture.addresses[1], flags[1]),
                ],
            ),
            peer_page(2, 2, &[(fixture.addresses[2], flags[2])]),
        ])
    }

    /// One inbound `0B 01` page with raw record flag bytes, for the negative
    /// case where a page reports a connection value the parser does not know.
    fn peer_page_raw(total: u8, index: u8, records: &[([u8; 6], u8)]) -> Bytes {
        let mut body = vec![total, index];
        for (address, flag) in records {
            body.push(0x28);
            body.push(*flag);
            body.extend_from_slice(address);
            body.resize(body.len() + 32, 0);
        }
        inbound(DUAL_CONNECTIONS_PEERS_COMMAND, &body)
    }

    fn target() -> ConnectTarget {
        ConnectTarget {
            service: None,
            mac: RedactedMac::from_octets([0; 6]),
        }
    }

    fn start(exchanges: VecDeque<Exchange>) -> SessionHandle {
        SessionRunner::start(Replay(exchanges), target())
    }

    async fn ready(handle: &SessionHandle) -> DeviceState {
        let view = handle
            .confirmed_view()
            .await
            .expect("confirmed pilot state");
        let ConnectionState::Ready(state) = view.connection else {
            panic!("expected a confirmed pilot state");
        };
        state
    }

    /// The published connection flags of the current peer list.
    fn peer_flags(handle: &SessionHandle) -> Option<Vec<bool>> {
        handle
            .dual_connections_peers()
            .map(|peers| peers.iter().map(|peer| peer.connected).collect())
    }

    /// The opaque identity of the peer at `slot` of the confirmed list.
    fn peer_id(handle: &SessionHandle, slot: usize) -> PeerId {
        handle
            .dual_connections_peers()
            .expect("the confirmed peer list")
            .get(slot)
            .expect("the requested position")
            .id
    }

    /// An opaque identity outside every fixture list.
    fn unlisted_peer_id() -> PeerId {
        decode_dual_connections_page(&[1, 1, 0x28, 1, 0x02, 0x00, 0x00, 0x00, 0x00, 0x09])
            .expect("a synthetic page with an unlisted peer")
            .peers()[0]
            .id
    }

    async fn wait(pending: PendingCommand) -> CommandResult {
        tokio::time::timeout(Duration::from_secs(20), pending.wait())
            .await
            .expect("command deadline")
    }

    fn applied(outcome: CommandOutcome) -> DeviceState {
        match outcome {
            CommandOutcome::Applied(state) => state,
            other => panic!("expected an applied peer action, got {other:?}"),
        }
    }

    /// The startup replay of a model: identity fallback, the enabled state and
    /// the conditional peer-list read.
    fn startup_with(fixture: &PeerFixture, flags: [bool; 3]) -> VecDeque<Exchange> {
        VecDeque::from([
            (request(IDENTITY_COMMAND, &[]), None),
            (
                request(STATE_COMMAND, &[]),
                Some(inbound(STATE_COMMAND, &fixture.enabled_state())),
            ),
            (
                request(DUAL_CONNECTIONS_PEERS_COMMAND, &[]),
                Some(list_with_flags(fixture, flags)),
            ),
        ])
    }

    fn startup(fixture: &PeerFixture) -> VecDeque<Exchange> {
        startup_with(fixture, [true, false, false])
    }

    /// Asserts neither a fixture peer address nor its name appears in `text`.
    fn assert_identifiers_absent(text: &str, fixture: &PeerFixture) {
        let lower = text.to_ascii_lowercase();
        for address in fixture.addresses {
            let hex = address
                .iter()
                .map(|byte| format!("{byte:02x}"))
                .collect::<String>();
            assert!(!lower.contains(&hex), "peer address leaked: {text}");
            let decimal = address.map(|byte| byte.to_string()).join(",");
            assert!(!lower.contains(&decimal), "peer address leaked: {text}");
        }
        for name in fixture.names {
            assert!(
                !lower.contains(&name.to_ascii_lowercase()),
                "peer name leaked: {text}"
            );
        }
    }

    #[test]
    fn the_three_models_admit_the_list_confirmed_peer_actions() {
        for model in [ModelDriver::A3005, ModelDriver::A3035, ModelDriver::A3040] {
            let capabilities = model.capabilities();
            assert!(
                capabilities.dual_connections_peer_read,
                "{} reads the peer list",
                model.code()
            );
            assert!(
                capabilities.dual_connections_peer_forget,
                "{} forgets peers",
                model.code()
            );
            assert!(
                capabilities.dual_connections_peer_connect,
                "{} confirms peer connect/disconnect from a fresh list",
                model.code()
            );
        }
    }

    #[tokio::test(start_paused = true)]
    async fn reads_each_models_complete_paged_list_fixture() {
        for fixture in fixtures() {
            let model = fixture.model;
            // The shared parser decodes each model's own complete fixture; the
            // per-model call also proves the model's capability gate admits it.
            let page_1 = model
                .decode_dual_connections_page(&frame_body(fixture.page_1))
                .expect("first fixture page");
            let page_2 = model
                .decode_dual_connections_page(&frame_body(fixture.page_2))
                .expect("second fixture page");
            assert_eq!((page_1.total(), page_1.index()), (2, 1));
            assert_eq!((page_2.total(), page_2.index()), (2, 2));
            let list = DualConnectionsPeers::from_pages(vec![page_1, page_2]);
            assert_eq!(
                list.peers()
                    .iter()
                    .map(|peer| peer.connected)
                    .collect::<Vec<_>>(),
                [true, false, false],
                "{} fixture connection flags",
                model.code()
            );
            assert_ne!(list.peer_id(0), list.peer_id(1));

            let handle = start(startup(&fixture));
            let state = ready(&handle).await;
            assert_eq!(state.model, model);
            assert_eq!(state.dual_connections_enabled(), Some(true));
            assert_eq!(
                peer_flags(&handle),
                Some(vec![true, false, false]),
                "{} publishes its complete fixture list",
                model.code()
            );
            let peers = handle
                .dual_connections_peers()
                .expect("the confirmed peer list");
            assert_identifiers_absent(&format!("{peers:?}"), &fixture);
            assert_identifiers_absent(&format!("{state:?}"), &fixture);
            handle.close().await.expect("close the replay link");
        }
    }

    #[tokio::test(start_paused = true)]
    async fn each_models_own_flag_gates_the_peer_list_read() {
        for fixture in fixtures() {
            // The A3005 reports multipoint as a state field while the
            // A3035/A3040 report it in their settings snapshot. Each model's
            // disabled fixture must publish no list and never send 0B 01: the
            // strict replay plan holds no peer exchange and would panic on an
            // unexpected read.
            let exchanges = VecDeque::from([
                (request(IDENTITY_COMMAND, &[]), None),
                (
                    request(STATE_COMMAND, &[]),
                    Some(inbound(STATE_COMMAND, &fixture.disabled_state())),
                ),
            ]);
            let handle = start(exchanges);
            let state = ready(&handle).await;
            assert_eq!(
                state.dual_connections_enabled(),
                Some(false),
                "{} decodes its own disabled flag",
                fixture.model.code()
            );
            assert_eq!(
                handle.dual_connections_peers(),
                None,
                "{} skips the conditional list read",
                fixture.model.code()
            );
            handle.close().await.expect("close the replay link");
        }
    }

    #[tokio::test(start_paused = true)]
    async fn connect_and_disconnect_confirm_from_fresh_lists() {
        for fixture in fixtures() {
            let model = fixture.model;
            let mut exchanges = startup(&fixture);
            // A fresh list is the only decision source for the connect; after
            // the frame a second complete list must show the same PeerId
            // connected.
            exchanges.push_back((
                request(DUAL_CONNECTIONS_PEERS_COMMAND, &[]),
                Some(list_with_flags(&fixture, [true, false, false])),
            ));
            exchanges.push_back((
                request(DUAL_CONNECTIONS_CONNECT_COMMAND, &fixture.addresses[1]),
                None,
            ));
            exchanges.push_back((
                request(DUAL_CONNECTIONS_PEERS_COMMAND, &[]),
                Some(list_with_flags(&fixture, [true, true, false])),
            ));
            // The disconnect follows the same contract and clears the first
            // source.
            exchanges.push_back((
                request(DUAL_CONNECTIONS_PEERS_COMMAND, &[]),
                Some(list_with_flags(&fixture, [true, true, false])),
            ));
            exchanges.push_back((
                request(DUAL_CONNECTIONS_DISCONNECT_COMMAND, &fixture.addresses[0]),
                None,
            ));
            exchanges.push_back((
                request(DUAL_CONNECTIONS_PEERS_COMMAND, &[]),
                Some(list_with_flags(&fixture, [false, true, false])),
            ));
            let handle = start(exchanges);
            ready(&handle).await;

            let target = peer_id(&handle, 1);
            let connected = applied(
                wait(
                    handle
                        .dispatch(SessionCommand::ConnectPeer { id: target })
                        .expect("queue the connect"),
                )
                .await
                .expect("confirm the connect"),
            );
            assert_eq!(connected.dual_connections_enabled(), Some(true));
            assert_eq!(
                peer_flags(&handle),
                Some(vec![true, true, false]),
                "{} confirms the connect from the fresh list",
                model.code()
            );
            assert_eq!(
                peer_id(&handle, 1),
                target,
                "the same PeerId stays listed after the connect"
            );

            let first = peer_id(&handle, 0);
            applied(
                wait(
                    handle
                        .dispatch(SessionCommand::DisconnectPeer { id: first })
                        .expect("queue the disconnect"),
                )
                .await
                .expect("confirm the disconnect"),
            );
            assert_eq!(
                peer_flags(&handle),
                Some(vec![false, true, false]),
                "{} confirms the disconnect from the fresh list",
                model.code()
            );
            assert_eq!(peer_id(&handle, 0), first);
            handle.close().await.expect("close the replay link");
        }
    }

    #[tokio::test(start_paused = true)]
    async fn no_op_peer_actions_send_no_frame() {
        for fixture in fixtures() {
            // A connect of a source the fresh list already shows connected is
            // a no-op: the strict replay plan holds only the pre-read and
            // fails if any frame is sent.
            let mut exchanges = startup(&fixture);
            exchanges.push_back((
                request(DUAL_CONNECTIONS_PEERS_COMMAND, &[]),
                Some(list_with_flags(&fixture, [true, false, false])),
            ));
            let handle = start(exchanges);
            ready(&handle).await;
            let connected = peer_id(&handle, 0);
            assert!(
                matches!(
                    wait(
                        handle
                            .dispatch(SessionCommand::ConnectPeer { id: connected })
                            .expect("queue the no-op connect")
                    )
                    .await,
                    Ok(CommandOutcome::AlreadyInState(_))
                ),
                "{} connect of a connected source",
                fixture.model.code()
            );
            handle.close().await.expect("close the replay link");

            // A disconnect of a source the fresh list already shows
            // disconnected is the same no-op.
            let mut exchanges = startup(&fixture);
            exchanges.push_back((
                request(DUAL_CONNECTIONS_PEERS_COMMAND, &[]),
                Some(list_with_flags(&fixture, [true, false, false])),
            ));
            let handle = start(exchanges);
            ready(&handle).await;
            let disconnected = peer_id(&handle, 1);
            assert!(
                matches!(
                    wait(
                        handle
                            .dispatch(SessionCommand::DisconnectPeer { id: disconnected })
                            .expect("queue the no-op disconnect")
                    )
                    .await,
                    Ok(CommandOutcome::AlreadyInState(_))
                ),
                "{} disconnect of a disconnected source",
                fixture.model.code()
            );
            handle.close().await.expect("close the replay link");
        }
    }

    #[tokio::test(start_paused = true)]
    async fn the_fresh_pre_read_not_the_published_snapshot_settles_the_action() {
        for fixture in fixtures() {
            // The published snapshot says no source is connected; the fresh
            // pre-read shows the first source connected. A disconnect decided
            // from the snapshot would be a false no-op, so the frame must go
            // out and the complete confirmation list clears it again.
            let mut exchanges = startup_with(&fixture, [false, false, false]);
            exchanges.push_back((
                request(DUAL_CONNECTIONS_PEERS_COMMAND, &[]),
                Some(list_with_flags(&fixture, [true, false, false])),
            ));
            exchanges.push_back((
                request(DUAL_CONNECTIONS_DISCONNECT_COMMAND, &fixture.addresses[0]),
                None,
            ));
            exchanges.push_back((
                request(DUAL_CONNECTIONS_PEERS_COMMAND, &[]),
                Some(list_with_flags(&fixture, [false, false, false])),
            ));
            let handle = start(exchanges);
            ready(&handle).await;
            let first = peer_id(&handle, 0);
            applied(
                wait(
                    handle
                        .dispatch(SessionCommand::DisconnectPeer { id: first })
                        .expect("queue the disconnect"),
                )
                .await
                .expect("confirm the disconnect"),
            );
            assert_eq!(
                peer_flags(&handle),
                Some(vec![false, false, false]),
                "{} sends the frame the stale snapshot would have skipped",
                fixture.model.code()
            );
            handle.close().await.expect("close the replay link");
        }
    }

    #[tokio::test(start_paused = true)]
    async fn connect_is_rejected_when_the_fresh_list_has_two_connected_sources() {
        for fixture in fixtures() {
            // The published snapshot shows one active source; only the fresh
            // pre-read shows the legacy two-source limit reached.
            let mut exchanges = startup_with(&fixture, [true, false, false]);
            exchanges.push_back((
                request(DUAL_CONNECTIONS_PEERS_COMMAND, &[]),
                Some(list_with_flags(&fixture, [true, true, false])),
            ));
            let handle = start(exchanges);
            ready(&handle).await;
            let third = peer_id(&handle, 2);
            assert_eq!(
                wait(
                    handle
                        .dispatch(SessionCommand::ConnectPeer { id: third })
                        .expect("queue the limited connect")
                )
                .await,
                Err(CommandError::TooManyConnectedPeers),
                "{} rejects the third active source before any frame",
                fixture.model.code()
            );
            assert_eq!(
                peer_flags(&handle),
                Some(vec![true, true, false]),
                "the fresh pre-read stays published"
            );
            handle.close().await.expect("close the replay link");
        }
    }

    #[tokio::test(start_paused = true)]
    async fn the_fresh_pre_read_can_lift_a_stale_two_source_limit() {
        for fixture in fixtures() {
            // The published snapshot shows two active sources, but one of them
            // disconnected since; the fresh pre-read shows one, so connecting
            // the third source is allowed and confirmed by a fresh list.
            let mut exchanges = startup_with(&fixture, [true, true, false]);
            exchanges.push_back((
                request(DUAL_CONNECTIONS_PEERS_COMMAND, &[]),
                Some(list_with_flags(&fixture, [true, false, false])),
            ));
            exchanges.push_back((
                request(DUAL_CONNECTIONS_CONNECT_COMMAND, &fixture.addresses[2]),
                None,
            ));
            exchanges.push_back((
                request(DUAL_CONNECTIONS_PEERS_COMMAND, &[]),
                Some(list_with_flags(&fixture, [true, false, true])),
            ));
            let handle = start(exchanges);
            ready(&handle).await;
            let third = peer_id(&handle, 2);
            applied(
                wait(
                    handle
                        .dispatch(SessionCommand::ConnectPeer { id: third })
                        .expect("queue the connect"),
                )
                .await
                .expect("confirm the connect"),
            );
            assert_eq!(
                peer_flags(&handle),
                Some(vec![true, false, true]),
                "{} decides the limit on the fresh pre-read",
                fixture.model.code()
            );
            handle.close().await.expect("close the replay link");
        }
    }

    #[tokio::test(start_paused = true)]
    async fn a_connect_target_that_vanishes_reports_the_list_change() {
        for fixture in fixtures() {
            let mut exchanges = startup(&fixture);
            exchanges.push_back((
                request(DUAL_CONNECTIONS_PEERS_COMMAND, &[]),
                Some(list_with_flags(&fixture, [true, false, false])),
            ));
            exchanges.push_back((
                request(DUAL_CONNECTIONS_CONNECT_COMMAND, &fixture.addresses[1]),
                None,
            ));
            // A foreign controller forgot the target while the action was
            // confirming; the remaining list still holds the other two peers,
            // one of them in the vanished target's old slot.
            exchanges.push_back((
                request(DUAL_CONNECTIONS_PEERS_COMMAND, &[]),
                Some(peer_chunk(&[peer_page(
                    1,
                    1,
                    &[(fixture.addresses[0], true), (fixture.addresses[2], false)],
                )])),
            ));
            let handle = start(exchanges);
            ready(&handle).await;
            let target = peer_id(&handle, 1);
            assert_eq!(
                wait(
                    handle
                        .dispatch(SessionCommand::ConnectPeer { id: target })
                        .expect("queue the connect")
                )
                .await,
                Err(CommandError::PeerListChanged),
                "{} reports the vanished identity instead of applying the connect",
                fixture.model.code()
            );
            assert_eq!(
                peer_flags(&handle),
                Some(vec![true, false]),
                "the remaining fresh list stays published"
            );
            handle.close().await.expect("close the replay link");

            // The target can also vanish between the submission and the fresh
            // pre-read. The action never decided from the stale snapshot and
            // sends no frame: the strict plan holds no 0B 82 exchange.
            let mut exchanges = startup(&fixture);
            exchanges.push_back((
                request(DUAL_CONNECTIONS_PEERS_COMMAND, &[]),
                Some(peer_chunk(&[peer_page(
                    1,
                    1,
                    &[(fixture.addresses[0], true), (fixture.addresses[2], false)],
                )])),
            ));
            let handle = start(exchanges);
            ready(&handle).await;
            let target = peer_id(&handle, 1);
            assert_eq!(
                wait(
                    handle
                        .dispatch(SessionCommand::ConnectPeer { id: target })
                        .expect("queue the connect")
                )
                .await,
                Err(CommandError::PeerListChanged),
                "{} reports the identity the pre-read no longer lists",
                fixture.model.code()
            );
            handle.close().await.expect("close the replay link");
        }
    }

    #[tokio::test(start_paused = true)]
    async fn a_moved_target_is_still_addressed_by_its_identity() {
        for fixture in fixtures() {
            // The fresh pre-read reorders the remembered sources: the target
            // moved from slot one to slot zero and another source took its old
            // slot. The frame must still address the moved source's bytes and
            // the confirmation checks that same identity.
            let mut exchanges = startup(&fixture);
            exchanges.push_back((
                request(DUAL_CONNECTIONS_PEERS_COMMAND, &[]),
                Some(peer_chunk(&[peer_page(
                    1,
                    1,
                    &[
                        (fixture.addresses[1], false),
                        (fixture.addresses[0], true),
                        (fixture.addresses[2], false),
                    ],
                )])),
            ));
            exchanges.push_back((
                request(DUAL_CONNECTIONS_CONNECT_COMMAND, &fixture.addresses[1]),
                None,
            ));
            exchanges.push_back((
                request(DUAL_CONNECTIONS_PEERS_COMMAND, &[]),
                Some(peer_chunk(&[peer_page(
                    1,
                    1,
                    &[
                        (fixture.addresses[1], true),
                        (fixture.addresses[0], true),
                        (fixture.addresses[2], false),
                    ],
                )])),
            ));
            let handle = start(exchanges);
            ready(&handle).await;
            let target = peer_id(&handle, 1);
            applied(
                wait(
                    handle
                        .dispatch(SessionCommand::ConnectPeer { id: target })
                        .expect("queue the connect"),
                )
                .await
                .expect("confirm the moved target connect"),
            );
            assert_eq!(
                peer_id(&handle, 0),
                target,
                "{} keeps addressing the moved PeerId, not its old slot",
                fixture.model.code()
            );
            assert_eq!(peer_flags(&handle), Some(vec![true, true, false]));
            handle.close().await.expect("close the replay link");
        }
    }

    #[tokio::test(start_paused = true)]
    async fn an_incomplete_confirmation_list_stays_unconfirmed() {
        for fixture in fixtures() {
            let mut exchanges = startup(&fixture);
            exchanges.push_back((
                request(DUAL_CONNECTIONS_PEERS_COMMAND, &[]),
                Some(list_with_flags(&fixture, [true, false, false])),
            ));
            exchanges.push_back((
                request(DUAL_CONNECTIONS_CONNECT_COMMAND, &fixture.addresses[1]),
                None,
            ));
            // The frame reached the transport, but only the first of the two
            // confirmation pages arrives. Its target flag already looks
            // connected; the missing variable-length page must keep the action
            // unconfirmed instead of reporting a silent success.
            exchanges.push_back((
                request(DUAL_CONNECTIONS_PEERS_COMMAND, &[]),
                Some(peer_page(
                    2,
                    1,
                    &[(fixture.addresses[0], true), (fixture.addresses[1], true)],
                )),
            ));
            let handle = start(exchanges);
            ready(&handle).await;
            let target = peer_id(&handle, 1);
            assert_eq!(
                wait(
                    handle
                        .dispatch(SessionCommand::ConnectPeer { id: target })
                        .expect("queue the connect")
                )
                .await,
                Err(CommandError::Unconfirmed(SessionError::Timeout(
                    IoStage::Receive
                ))),
                "{} never confirms from an incomplete list",
                fixture.model.code()
            );
            assert_eq!(
                peer_flags(&handle),
                None,
                "an incomplete list is never published"
            );
            assert_eq!(
                handle
                    .dispatch(SessionCommand::ConnectPeer { id: target })
                    .err(),
                Some(DispatchError::PeerListUnavailable),
                "an abandoned list read cannot be mixed with a later page"
            );
            handle.close().await.expect("close the replay link");
        }
    }

    #[tokio::test(start_paused = true)]
    async fn an_unknown_connection_flag_never_confirms_the_action() {
        for fixture in fixtures() {
            let mut exchanges = startup(&fixture);
            exchanges.push_back((
                request(DUAL_CONNECTIONS_PEERS_COMMAND, &[]),
                Some(list_with_flags(&fixture, [true, false, false])),
            ));
            exchanges.push_back((
                request(DUAL_CONNECTIONS_CONNECT_COMMAND, &fixture.addresses[1]),
                None,
            ));
            // The complete confirmation page reports the addressed peer with
            // flag `2`, a value the legacy parser does not know. Unknown bytes
            // are never interpreted as connected, so the page is rejected and
            // the action ends unconfirmed.
            exchanges.push_back((
                request(DUAL_CONNECTIONS_PEERS_COMMAND, &[]),
                Some(peer_page_raw(1, 1, &[(fixture.addresses[1], 2)])),
            ));
            let handle = start(exchanges);
            ready(&handle).await;
            let target = peer_id(&handle, 1);
            assert_eq!(
                wait(
                    handle
                        .dispatch(SessionCommand::ConnectPeer { id: target })
                        .expect("queue the connect")
                )
                .await,
                Err(CommandError::Unconfirmed(SessionError::Timeout(
                    IoStage::Receive
                ))),
                "{} does not treat an unknown flag as connected",
                fixture.model.code()
            );
            assert_eq!(peer_flags(&handle), None);
            handle.close().await.expect("close the replay link");
        }
    }

    #[tokio::test(start_paused = true)]
    async fn a_missing_pre_read_page_is_a_read_error_before_any_peer_frame() {
        for fixture in fixtures() {
            let mut exchanges = startup(&fixture);
            // The action's fresh pre-read starts, then the second page never
            // arrives. Nothing was written, so the action fails as a read and
            // the strict replay plan holds no 0B 82 frame.
            exchanges.push_back((
                request(DUAL_CONNECTIONS_PEERS_COMMAND, &[]),
                Some(peer_page(
                    2,
                    1,
                    &[(fixture.addresses[0], true), (fixture.addresses[1], false)],
                )),
            ));
            let handle = start(exchanges);
            ready(&handle).await;
            let target = peer_id(&handle, 1);
            assert_eq!(
                wait(
                    handle
                        .dispatch(SessionCommand::ConnectPeer { id: target })
                        .expect("queue the connect")
                )
                .await,
                Err(CommandError::ReadTimeout(SessionError::Timeout(
                    IoStage::Receive
                ))),
                "{} reports the missing pre-read page before any frame",
                fixture.model.code()
            );
            handle.close().await.expect("close the replay link");
        }
    }

    #[tokio::test(start_paused = true)]
    async fn the_confirmation_polls_share_the_peer_action_deadline() {
        for fixture in fixtures() {
            let stale = || list_with_flags(&fixture, [true, false, false]);
            let mut exchanges: VecDeque<(Bytes, Option<ChunkedReply>)> = VecDeque::from([
                (request(IDENTITY_COMMAND, &[]), None),
                (
                    request(STATE_COMMAND, &[]),
                    Some(vec![(
                        Duration::ZERO,
                        inbound(STATE_COMMAND, &fixture.enabled_state()),
                    )]),
                ),
                (
                    request(DUAL_CONNECTIONS_PEERS_COMMAND, &[]),
                    Some(vec![(Duration::ZERO, fixture.initial_list())]),
                ),
                (
                    request(DUAL_CONNECTIONS_PEERS_COMMAND, &[]),
                    Some(vec![(Duration::ZERO, stale())]),
                ),
                (
                    request(DUAL_CONNECTIONS_CONNECT_COMMAND, &fixture.addresses[1]),
                    None,
                ),
            ]);
            // Eight stale complete confirmation lists. The last one answers
            // 400 ms late, so its poll pause must be clamped to the action's
            // four-second deadline instead of extending it by another interval.
            for index in 0..8 {
                exchanges.push_back((
                    request(DUAL_CONNECTIONS_PEERS_COMMAND, &[]),
                    Some(vec![(
                        if index == 7 {
                            Duration::from_millis(400)
                        } else {
                            Duration::ZERO
                        },
                        stale(),
                    )]),
                ));
            }
            let handle = SessionRunner::start(DelayedReplay(exchanges), target());
            ready(&handle).await;
            let target_peer = peer_id(&handle, 1);
            let submitted = tokio::time::Instant::now();
            assert_eq!(
                wait(
                    handle
                        .dispatch(SessionCommand::ConnectPeer { id: target_peer })
                        .expect("queue the connect")
                )
                .await,
                Err(CommandError::Unconfirmed(SessionError::Timeout(
                    IoStage::Receive
                ))),
                "{} stays unconfirmed when the flag never settles",
                fixture.model.code()
            );
            let elapsed = submitted.elapsed();
            assert!(
                elapsed >= Duration::from_secs(4) && elapsed < Duration::from_millis(4100),
                "{} clamps the last poll pause to the shared deadline, got {elapsed:?}",
                fixture.model.code()
            );
            handle.close().await.expect("no ninth poll was sent");
        }
    }

    #[tokio::test(start_paused = true)]
    async fn a_confirmed_multipoint_disable_invalidates_the_peer_list() {
        for fixture in fixtures() {
            let model = fixture.model;
            let mut exchanges = startup(&fixture);
            // The write pipeline reads the current state, writes the switch
            // and reads the disabled state back.
            exchanges.push_back((
                request(STATE_COMMAND, &[]),
                Some(inbound(STATE_COMMAND, &fixture.enabled_state())),
            ));
            exchanges.push_back((
                request(DUAL_CONNECTIONS_COMMAND, &[0]),
                Some(inbound(DUAL_CONNECTIONS_COMMAND, &[])),
            ));
            exchanges.push_back((
                request(STATE_COMMAND, &[]),
                Some(inbound(STATE_COMMAND, &fixture.disabled_state())),
            ));
            let handle = start(exchanges);
            ready(&handle).await;
            let stale = peer_id(&handle, 1);
            let applied = applied(
                wait(
                    handle
                        .dispatch(SessionCommand::SetDualConnections(false))
                        .expect("queue the multipoint disable"),
                )
                .await
                .expect("confirm the multipoint disable"),
            );
            assert_eq!(applied.dual_connections_enabled(), Some(false));
            assert_eq!(
                handle.dual_connections_peers(),
                None,
                "{} drops the list of the ended multipoint session",
                model.code()
            );
            // Both actions built from the ended session are rejected before a
            // frame because the list they addressed is gone.
            for command in [
                SessionCommand::ConnectPeer { id: stale },
                SessionCommand::DisconnectPeer { id: stale },
            ] {
                assert_eq!(
                    handle.dispatch(command).err(),
                    Some(DispatchError::PeerListUnavailable),
                    "{} drops the stale peer list",
                    model.code()
                );
            }
            handle.close().await.expect("close the replay link");
        }
    }

    #[tokio::test(start_paused = true)]
    async fn rejects_a_peer_action_with_an_unlisted_identity_before_a_frame() {
        for fixture in fixtures() {
            let handle = start(startup(&fixture));
            ready(&handle).await;
            for command in [
                SessionCommand::ConnectPeer {
                    id: unlisted_peer_id(),
                },
                SessionCommand::DisconnectPeer {
                    id: unlisted_peer_id(),
                },
                SessionCommand::ForgetPeer {
                    id: unlisted_peer_id(),
                },
            ] {
                assert_eq!(
                    handle.dispatch(command).err(),
                    Some(DispatchError::PeerNotFound),
                    "{} rejects an identity outside the confirmed list",
                    fixture.model.code()
                );
            }
            handle.close().await.expect("close the replay link");
        }
    }

    #[tokio::test(start_paused = true)]
    async fn exports_the_peer_action_frames_with_masked_addresses() {
        for fixture in fixtures() {
            let directory = tempfile::tempdir().expect("local export directory");
            let path = directory
                .path()
                .join(format!("{}-peers.zip", fixture.model.code()));
            let mut exchanges = startup(&fixture);
            exchanges.push_back((
                request(DUAL_CONNECTIONS_PEERS_COMMAND, &[]),
                Some(list_with_flags(&fixture, [true, false, false])),
            ));
            exchanges.push_back((
                request(DUAL_CONNECTIONS_CONNECT_COMMAND, &fixture.addresses[1]),
                None,
            ));
            exchanges.push_back((
                request(DUAL_CONNECTIONS_PEERS_COMMAND, &[]),
                Some(list_with_flags(&fixture, [true, true, false])),
            ));
            exchanges.push_back((
                request(DUAL_CONNECTIONS_PEERS_COMMAND, &[]),
                Some(list_with_flags(&fixture, [true, true, false])),
            ));
            exchanges.push_back((
                request(DUAL_CONNECTIONS_DISCONNECT_COMMAND, &fixture.addresses[0]),
                None,
            ));
            exchanges.push_back((
                request(DUAL_CONNECTIONS_PEERS_COMMAND, &[]),
                Some(list_with_flags(&fixture, [false, true, false])),
            ));
            let handle = start(exchanges);
            handle.set_frame_capture_enabled(true);
            ready(&handle).await;
            let target = peer_id(&handle, 1);
            applied(
                wait(
                    handle
                        .dispatch(SessionCommand::ConnectPeer { id: target })
                        .expect("queue the connect"),
                )
                .await
                .expect("confirm the connect"),
            );
            let first = peer_id(&handle, 0);
            applied(
                wait(
                    handle
                        .dispatch(SessionCommand::DisconnectPeer { id: first })
                        .expect("queue the disconnect"),
                )
                .await
                .expect("confirm the disconnect"),
            );
            handle.set_frame_capture_enabled(false);
            handle.close().await.expect("close the replay link");
            handle
                .export_diagnostics(&path)
                .await
                .expect("export the captured session");

            let archive = fs::read(&path).expect("read the generated archive");
            let text = String::from_utf8_lossy(&archive);
            assert_identifiers_absent(&text, &fixture);
            let records = capture_records(&archive);
            for (needle, command) in [
                ("\"command\":[11,130]", DUAL_CONNECTIONS_CONNECT_COMMAND),
                ("\"command\":[11,129]", DUAL_CONNECTIONS_DISCONNECT_COMMAND),
            ] {
                let record = records
                    .iter()
                    .find(|record| record.contains(needle))
                    .unwrap_or_else(|| {
                        panic!(
                            "{} diagnostic export missed command {command:?}",
                            fixture.model.code()
                        )
                    });
                assert!(record.contains("\"sanitized\""));
                let frame = decode_hex_frame(record);
                assert_eq!(frame[5..7], command);
                assert_eq!(
                    &frame[9..15],
                    &[0; 6],
                    "{} diagnostic frame keeps no peer address",
                    fixture.model.code()
                );
            }
        }
    }

    /// Extracts the compact JSONL records from the stored export ZIP entry.
    fn capture_records(archive: &[u8]) -> Vec<String> {
        let text = String::from_utf8_lossy(archive);
        let mut records = Vec::new();
        let mut rest = text.as_ref();
        while let Some(start) = rest.find("{\"elapsed_millis\":") {
            let after = &rest[start..];
            let Some(end) = after.find('}') else {
                break;
            };
            records.push(after[..=end].to_owned());
            rest = &after[end + 1..];
        }
        records
    }

    fn decode_hex_frame(record: &str) -> Vec<u8> {
        let marker = "\"frame_hex\":\"";
        let start = record.find(marker).expect("sanitized frame hex") + marker.len();
        let rest = &record[start..];
        let end = rest.find('"').expect("frame hex terminator");
        rest.as_bytes()[..end]
            .chunks(2)
            .map(|pair| {
                let text = std::str::from_utf8(pair).expect("ASCII hex");
                u8::from_str_radix(text, 16).expect("hex byte")
            })
            .collect()
    }
}

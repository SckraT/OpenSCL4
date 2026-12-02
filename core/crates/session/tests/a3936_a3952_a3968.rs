//! End-to-end Space A40 (A3936), Liberty 3 Pro (A3952) and Sport X20 (A3968)
//! sessions on the virtual transport.
//!
//! Every expected outbound frame below is the documented legacy wire format
//! built from the masked pilot capture and the legacy builders/parsers in
//! `lib/src/devices/soundcore/{a3936,a3952,a3968}`. State before and after each
//! operation is an independent inbound frame; the after states change only the
//! documented effect of the write at the offset the model crate measured. The
//! negative cases answer the confirmation read-back with a stale or partial
//! frame and expect a typed failure instead of `Applied`.
//!
//! The conditional multipoint list is read after a captured state whose flag is
//! enabled. No peer-list capture exists for these three models; the page
//! fixtures are the shared masked A3954 peer container
//! (`core/data/README.md#a3954-peers-reference`), whose synthetic addresses and
//! dropped names are documented there, and every `0B 83`/`0B 82`/`0B 81` body
//! below is addressed by those synthetic bytes.

#![forbid(unsafe_code)]

#[cfg(test)]
#[path = "support/capture_replay.rs"]
mod capture_replay;

#[cfg(test)]
mod tests {
    use std::collections::VecDeque;

    use bytes::Bytes;
    use openscl4_models::{ModelError, NoiseCancelingMode, PeerId, TransparencyMode};
    use openscl4_protocol::{Direction, FrameDecoder, encode_frame};
    use openscl4_session::{
        CommandError, CommandOutcome, ConnectionState, DeviceState, DispatchError,
        EqualizerSetting, ModelDriver, QuickPresetValues, SessionCommand, SessionHandle,
        SessionRunner,
    };
    use openscl4_transport::{ConnectTarget, RedactedMac};

    use super::capture_replay::{Exchange, Replay};

    // Reference wire opcodes from the legacy builders and packet constants.
    const IDENTITY_COMMAND: [u8; 2] = [0x01, 0x05];
    const STATE_COMMAND: [u8; 2] = [0x01, 0x01];
    const LDAC_STATE_COMMAND: [u8; 2] = [0x01, 0x7f];
    const LDAC_COMMAND: [u8; 2] = [0x01, 0xff];
    const TOUCH_TONE_COMMAND: [u8; 2] = [0x01, 0x83];
    const WEARING_DETECTION_COMMAND: [u8; 2] = [0x01, 0x81];
    const WEARING_TONE_COMMAND: [u8; 2] = [0x01, 0x8c];
    const RESET_BUTTONS_COMMAND: [u8; 2] = [0x04, 0x82];
    const SOUND_MODE_COMMAND: [u8; 2] = [0x06, 0x81];
    const SURROUND_SOUND_COMMAND: [u8; 2] = [0x02, 0x86];
    const DUAL_CONNECTIONS_COMMAND: [u8; 2] = [0x0b, 0x84];
    const PEERS_COMMAND: [u8; 2] = [0x0b, 0x01];
    const DISCONNECT_PEER_COMMAND: [u8; 2] = [0x0b, 0x81];
    const CONNECT_PEER_COMMAND: [u8; 2] = [0x0b, 0x82];
    const FORGET_PEER_COMMAND: [u8; 2] = [0x0b, 0x83];
    const EQUALIZER_WITHOUT_HEAR_ID_COMMAND: [u8; 2] = [0x03, 0x86];

    /// The measured `01 01` bodies with synthetic model-prefixed serials.
    const A3936_FRAME: &[u8] = include_bytes!("../../../data/a3936-pilot-state.bin");
    const A3952_FRAME: &[u8] = include_bytes!("../../../data/a3952-pilot-state.bin");
    const A3968_FRAME: &[u8] = include_bytes!("../../../data/a3968-pilot-state.bin");

    /// The masked peer container shared with the A3954 reference pages. Every
    /// address in it is synthetic; names are dropped by the decoder.
    const PEERS_PAGE_1: &[u8] = include_bytes!("../../../data/a3954-peers-page-1.bin");
    const PEERS_PAGE_2: &[u8] = include_bytes!("../../../data/a3954-peers-page-2.bin");

    #[derive(Clone, Copy)]
    struct Model {
        driver: ModelDriver,
        fixture: &'static [u8],
        /// Body offset of the multipoint enabled flag.
        dual_connections: Option<usize>,
        touch_tone: Option<usize>,
        ldac: Option<usize>,
        wearing_detection: Option<usize>,
        wearing_tone: Option<usize>,
        surrounding: Option<usize>,
        /// First byte of the six-byte sound-mode block.
        sound_modes: usize,
        /// First byte of the equalizer preset id.
        equalizer_preset: usize,
    }

    const A3936: Model = Model {
        driver: ModelDriver::A3936,
        fixture: A3936_FRAME,
        dual_connections: Some(127),
        touch_tone: Some(123),
        ldac: Some(126),
        wearing_detection: None,
        wearing_tone: None,
        surrounding: None,
        sound_modes: 117,
        equalizer_preset: 32,
    };
    const A3952: Model = Model {
        driver: ModelDriver::A3952,
        fixture: A3952_FRAME,
        dual_connections: None,
        touch_tone: Some(127),
        ldac: Some(133),
        wearing_detection: Some(128),
        wearing_tone: Some(136),
        surrounding: None,
        sound_modes: 121,
        equalizer_preset: 32,
    };
    const A3968: Model = Model {
        driver: ModelDriver::A3968,
        fixture: A3968_FRAME,
        dual_connections: Some(126),
        touch_tone: Some(127),
        ldac: None,
        wearing_detection: None,
        wearing_tone: None,
        surrounding: Some(124),
        sound_modes: 117,
        equalizer_preset: 38,
    };
    const MODELS: [Model; 3] = [A3936, A3952, A3968];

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

    fn body(model: Model) -> Vec<u8> {
        frame_body(model.fixture)
    }

    /// The recorded body with the documented offsets changed.
    fn with_bytes(model: Model, changes: &[(usize, u8)]) -> Vec<u8> {
        let mut changed = body(model);
        for (offset, value) in changes {
            changed[*offset] = *value;
        }
        changed
    }

    fn with_flags(model: Model, flags: &[(Option<usize>, bool)]) -> Vec<u8> {
        let changes: Vec<(usize, u8)> = flags
            .iter()
            .filter_map(|(offset, enabled)| offset.map(|offset| (offset, u8::from(*enabled))))
            .collect();
        with_bytes(model, &changes)
    }

    fn with_sound_modes(model: Model, block: [u8; 6]) -> Vec<u8> {
        let mut changed = body(model);
        changed[model.sound_modes..model.sound_modes + 6].copy_from_slice(&block);
        changed
    }

    fn request(command: [u8; 2], body: &[u8]) -> Bytes {
        encode_frame(Direction::Outbound, command, body).expect("outbound frame")
    }

    fn identity_request() -> Bytes {
        request(IDENTITY_COMMAND, &[])
    }

    fn state_request() -> Bytes {
        request(STATE_COMMAND, &[])
    }

    fn peer_request() -> Bytes {
        request(PEERS_COMMAND, &[])
    }

    fn inbound(command: [u8; 2], body: &[u8]) -> Bytes {
        encode_frame(Direction::Inbound, command, body).expect("inbound frame")
    }

    fn state_reply(body: &[u8]) -> Bytes {
        inbound(STATE_COMMAND, body)
    }

    fn acknowledgement(command: [u8; 2]) -> Bytes {
        inbound(command, &[])
    }

    fn target() -> ConnectTarget {
        ConnectTarget {
            service: None,
            mac: RedactedMac::from_octets([0; 6]),
        }
    }

    fn multipoint_reads_peers(model: Model, state: &[u8]) -> bool {
        model
            .dual_connections
            .is_some_and(|offset| state[offset] == 1)
    }

    /// The boot exchanges: the family identity is not recorded, so the session
    /// probes the state after the identity deadline, then reads the conditional
    /// multipoint list when the confirmed state enables it.
    fn boot(model: Model, state: &[u8], peers: Bytes) -> VecDeque<Exchange> {
        let mut exchanges = VecDeque::from([
            (identity_request(), None),
            (state_request(), Some(state_reply(state))),
        ]);
        if multipoint_reads_peers(model, state) {
            exchanges.push_back((peer_request(), Some(peers)));
        }
        exchanges
    }

    async fn ready(handle: &SessionHandle) -> DeviceState {
        let view =
            tokio::time::timeout(std::time::Duration::from_secs(10), handle.confirmed_view())
                .await
                .expect("sync deadline")
                .expect("confirmed state");
        let ConnectionState::Ready(state) = view.connection else {
            panic!("expected a confirmed state");
        };
        state
    }

    fn peer_chunks(frames: &[Bytes]) -> Bytes {
        Bytes::from(
            frames
                .iter()
                .flat_map(|frame| frame.to_vec())
                .collect::<Vec<_>>(),
        )
    }

    /// The four synthetic records of the shared masked peer container.
    fn peer_records() -> Vec<Vec<u8>> {
        let mut records = Vec::new();
        for fixture in [PEERS_PAGE_1, PEERS_PAGE_2] {
            let body = frame_body(fixture);
            let mut offset = 2;
            while offset < body.len() {
                let length = usize::from(body[offset]);
                assert!(length >= 8 && offset + length <= body.len());
                records.push(body[offset..offset + length].to_vec());
                offset += length;
            }
        }
        assert_eq!(records.len(), 4);
        records
    }

    /// The synthetic six-byte addresses of the container records.
    fn peer_addresses() -> [[u8; 6]; 4] {
        let records = peer_records();
        let mut addresses = [[0u8; 6]; 4];
        for (address, record) in addresses.iter_mut().zip(records) {
            address.copy_from_slice(&record[2..8]);
        }
        addresses
    }

    /// Rebuilds one page from the masked records, changing only the page
    /// envelope, the record order and the connection flags.
    fn peer_page(total: u8, index: u8, entries: &[(usize, bool)]) -> Bytes {
        let records = peer_records();
        let mut page = vec![total, index];
        for &(slot, connected) in entries {
            let mut record = records[slot].clone();
            record[1] = u8::from(connected);
            page.extend_from_slice(&record);
        }
        inbound(PEERS_COMMAND, &page)
    }

    fn peer_pages(flags: [bool; 4]) -> Bytes {
        peer_chunks(&[
            peer_page(2, 1, &[(0, flags[0]), (1, flags[1])]),
            peer_page(2, 2, &[(2, flags[2]), (3, flags[3])]),
        ])
    }

    fn single_peer_page(entries: &[(usize, bool)]) -> Bytes {
        peer_page(1, 1, entries)
    }

    fn startup_peers() -> Bytes {
        peer_pages([true, true, false, false])
    }

    fn peer_handle_id(handle: &SessionHandle, slot: usize) -> PeerId {
        handle
            .dual_connections_peers()
            .expect("a complete confirmed peer list")
            .get(slot)
            .expect("peer position")
            .id
    }

    fn peer_flags(handle: &SessionHandle) -> Option<Vec<bool>> {
        handle
            .dual_connections_peers()
            .map(|peers| peers.iter().map(|peer| peer.connected).collect())
    }

    // ------------------------------------------------------------------
    // State reads
    // ------------------------------------------------------------------

    #[tokio::test(start_paused = true)]
    async fn reads_the_captured_state_of_each_model() {
        for model in MODELS {
            let handle =
                SessionRunner::start(Replay(boot(model, &body(model), startup_peers())), target());
            let state = ready(&handle).await;
            assert_eq!(state.model, model.driver);
            assert!(state.battery.left.is_some(), "{:?}", model.driver);
            assert!(state.battery.right.is_some(), "{:?}", model.driver);
            assert_eq!(state.tws_connected, Some(true), "{:?}", model.driver);
            assert!(state.dual_buttons.is_some(), "{:?}", model.driver);
            match model.driver {
                ModelDriver::A3936 => {
                    assert_eq!(state.touch_tone, Some(false));
                    assert_eq!(state.ldac_enabled(), Some(false));
                    assert_eq!(state.dual_connections, Some(true));
                }
                ModelDriver::A3952 => {
                    assert_eq!(state.touch_tone, Some(true));
                    assert_eq!(state.wearing_detection, Some(true));
                    assert_eq!(state.settings.wearing_tone, Some(false));
                    assert_eq!(state.ldac_enabled(), Some(false));
                }
                ModelDriver::A3968 => {
                    assert_eq!(state.touch_tone, Some(false));
                    assert_eq!(state.dual_connections, Some(true));
                    assert_eq!(state.settings.surround_sound, Some(true));
                }
                _ => unreachable!("dual-battery model"),
            }
            if model.dual_connections.is_some() {
                assert_eq!(peer_flags(&handle), Some(vec![true, true, false, false]));
                // The published list carries no address or name, only the opaque
                // identities and the connection flags.
                let debug = format!("{:?}", handle.dual_connections_peers());
                for needle in ["02:11:22:33:44:55", "2, 17, 34", "Synthetic"] {
                    assert!(!debug.contains(needle), "identifier leaked: {debug}");
                }
            } else {
                // The legacy A3952 registration never reads a peer list.
                assert_eq!(peer_flags(&handle), None);
            }
            handle.close().await.expect("release the link");
        }
    }

    // ------------------------------------------------------------------
    // LDAC
    // ------------------------------------------------------------------

    async fn confirm_ldac(model: Model) {
        let initial = with_flags(model, &[(model.ldac, false)]);
        let applied = with_flags(model, &[(model.ldac, true)]);
        let mut exchanges = boot(model, &initial, startup_peers());
        exchanges.extend([
            (state_request(), Some(state_reply(&initial))),
            (request(LDAC_COMMAND, &[1]), None),
            (
                request(LDAC_STATE_COMMAND, &[]),
                Some(inbound(LDAC_STATE_COMMAND, &[1])),
            ),
            (state_request(), Some(state_reply(&applied))),
        ]);
        let handle = SessionRunner::start(Replay(exchanges), target());
        ready(&handle).await;
        let CommandOutcome::Applied(state) = handle
            .dispatch(SessionCommand::SetLdac(true))
            .expect("queue the LDAC write")
            .wait()
            .await
            .expect("confirm LDAC from the targeted and fresh bulk read-backs")
        else {
            panic!("expected an applied LDAC write");
        };
        assert_eq!(state.ldac_enabled(), Some(true), "{:?}", model.driver);
        assert_eq!(state.settings.ldac, Some(true), "{:?}", model.driver);
        handle.close().await.expect("release the link");
    }

    #[tokio::test(start_paused = true)]
    async fn confirms_a3936_ldac_from_targeted_and_bulk_read_backs() {
        confirm_ldac(A3936).await;
    }

    #[tokio::test(start_paused = true)]
    async fn confirms_a3952_ldac_from_targeted_and_bulk_read_backs() {
        confirm_ldac(A3952).await;
    }

    #[tokio::test(start_paused = true)]
    async fn refuses_a3936_ldac_when_the_fresh_connected_byte_is_unknown() {
        let initial = body(A3936);
        let mut unknown = initial.clone();
        unknown[1] = 2;
        let mut exchanges = boot(A3936, &initial, startup_peers());
        exchanges.extend([(state_request(), Some(state_reply(&unknown)))]);
        let handle = SessionRunner::start(Replay(exchanges), target());
        ready(&handle).await;
        assert_eq!(
            handle
                .dispatch(SessionCommand::SetLdac(true))
                .expect("queue LDAC while the initial status is confirmed")
                .wait()
                .await,
            Err(CommandError::Model(ModelError::LdacUnavailable))
        );
        handle.close().await.expect("no LDAC frame was sent");
    }

    #[tokio::test(start_paused = true)]
    async fn refuses_a3952_ldac_with_one_earbud() {
        let initial = with_bytes(A3952, &[(1, 0)]);
        let handle = SessionRunner::start(Replay(boot(A3952, &initial, Bytes::new())), target());
        ready(&handle).await;
        // The admission rule reads the reported connected byte, so the command
        // never enters the queue.
        assert_eq!(
            handle.dispatch(SessionCommand::SetLdac(true)).err(),
            Some(DispatchError::LdacUnavailable)
        );
        handle.close().await.expect("no LDAC frame was sent");
    }

    #[tokio::test(start_paused = true)]
    async fn refuses_the_a3968_ldac_write_before_any_frame() {
        // The legacy A3968 registration has no LDAC module and its state carries
        // no flag, so the session refuses the command before transmission.
        let handle =
            SessionRunner::start(Replay(boot(A3968, &body(A3968), startup_peers())), target());
        ready(&handle).await;
        assert_eq!(
            handle
                .dispatch(SessionCommand::SetLdac(true))
                .expect("the command reaches validation")
                .wait()
                .await,
            Err(CommandError::Model(ModelError::InvalidLdacWrite))
        );
        handle.close().await.expect("no LDAC frame was sent");
    }

    // ------------------------------------------------------------------
    // Touch tone, wearing detection and wearing tone
    // ------------------------------------------------------------------

    async fn confirm_flag_write(
        model: Model,
        offset: Option<usize>,
        command: [u8; 2],
        enabled: bool,
    ) {
        let offset = offset.expect("model reports the flag");
        let initial = with_bytes(model, &[(offset, 0)]);
        let applied = with_bytes(model, &[(offset, u8::from(enabled))]);
        let mut exchanges = boot(model, &initial, startup_peers());
        if command == TOUCH_TONE_COMMAND || command == WEARING_DETECTION_COMMAND {
            exchanges.extend([
                (state_request(), Some(state_reply(&initial))),
                (
                    request(command, &[u8::from(enabled)]),
                    Some(acknowledgement(command)),
                ),
                (state_request(), Some(state_reply(&applied))),
            ]);
        } else {
            // The wearing tone is a state-read confirmed flag: the legacy driver
            // sends it without waiting for a response.
            exchanges.extend([
                (state_request(), Some(state_reply(&initial))),
                (request(command, &[u8::from(enabled)]), None),
                (state_request(), Some(state_reply(&applied))),
            ]);
        }
        let handle = SessionRunner::start(Replay(exchanges), target());
        ready(&handle).await;
        let command = match command {
            c if c == TOUCH_TONE_COMMAND => SessionCommand::SetTouchTone(enabled),
            c if c == WEARING_DETECTION_COMMAND => SessionCommand::SetWearingDetection(enabled),
            _ => SessionCommand::SetWearingTone(enabled),
        };
        let CommandOutcome::Applied(state) = handle
            .dispatch(command)
            .expect("queue the flag write")
            .wait()
            .await
            .expect("confirm the flag from its state read-back")
        else {
            panic!("expected an applied flag write");
        };
        let observed = match command {
            SessionCommand::SetTouchTone(_) => state.touch_tone,
            SessionCommand::SetWearingDetection(_) => state.wearing_detection,
            _ => state.settings.wearing_tone,
        };
        assert_eq!(observed, Some(enabled), "{:?}", model.driver);
    }

    #[tokio::test(start_paused = true)]
    async fn confirms_the_a3936_touch_tone_write() {
        confirm_flag_write(A3936, A3936.touch_tone, TOUCH_TONE_COMMAND, true).await;
    }

    #[tokio::test(start_paused = true)]
    async fn confirms_the_a3952_touch_tone_write() {
        confirm_flag_write(A3952, A3952.touch_tone, TOUCH_TONE_COMMAND, false).await;
    }

    #[tokio::test(start_paused = true)]
    async fn confirms_the_a3968_touch_tone_write() {
        confirm_flag_write(A3968, A3968.touch_tone, TOUCH_TONE_COMMAND, true).await;
    }

    #[tokio::test(start_paused = true)]
    async fn confirms_the_a3952_wearing_detection_and_tone_writes() {
        confirm_flag_write(
            A3952,
            A3952.wearing_detection,
            WEARING_DETECTION_COMMAND,
            false,
        )
        .await;
        confirm_flag_write(A3952, A3952.wearing_tone, WEARING_TONE_COMMAND, true).await;
    }

    #[tokio::test(start_paused = true)]
    async fn refuses_wearing_flags_on_models_without_the_legacy_registration() {
        for model in [A3936, A3968] {
            let handle =
                SessionRunner::start(Replay(boot(model, &body(model), startup_peers())), target());
            ready(&handle).await;
            for command in [
                SessionCommand::SetWearingDetection(false),
                SessionCommand::SetWearingTone(false),
            ] {
                let result = handle
                    .dispatch(command)
                    .expect("the command reaches validation")
                    .wait()
                    .await;
                assert!(
                    matches!(result, Err(CommandError::Model(_))),
                    "{:?} {command:?}: {result:?}",
                    model.driver
                );
            }
            handle.close().await.expect("no wearing frame was sent");
        }
    }

    // ------------------------------------------------------------------
    // Button reset
    // ------------------------------------------------------------------

    async fn confirm_reset(model: Model) {
        let initial = body(model);
        let mut exchanges = boot(model, &initial, startup_peers());
        exchanges.extend([
            (state_request(), Some(state_reply(&initial))),
            (
                request(RESET_BUTTONS_COMMAND, &[]),
                Some(acknowledgement(RESET_BUTTONS_COMMAND)),
            ),
            (state_request(), Some(state_reply(&initial))),
        ]);
        let handle = SessionRunner::start(Replay(exchanges), target());
        ready(&handle).await;
        let CommandOutcome::Accepted(state) = handle
            .dispatch(SessionCommand::ResetButtons)
            .expect("queue the reset")
            .wait()
            .await
            .expect("the device acknowledged the reset")
        else {
            panic!("only the device acknowledgement accepts the reset");
        };
        assert!(state.dual_buttons.is_some(), "{:?}", model.driver);
        handle.close().await.expect("release the link");
    }

    #[tokio::test(start_paused = true)]
    async fn confirms_the_a3936_button_reset_only_by_acknowledgement() {
        confirm_reset(A3936).await;
    }

    #[tokio::test(start_paused = true)]
    async fn confirms_the_a3952_button_reset_only_by_acknowledgement() {
        confirm_reset(A3952).await;
    }

    #[tokio::test(start_paused = true)]
    async fn leaves_a_missed_a3936_reset_unconfirmed() {
        let initial = body(A3936);
        let mut exchanges = boot(A3936, &initial, startup_peers());
        exchanges.extend([
            (state_request(), Some(state_reply(&initial))),
            (request(RESET_BUTTONS_COMMAND, &[]), None),
        ]);
        let handle = SessionRunner::start(Replay(exchanges), target());
        ready(&handle).await;
        assert!(matches!(
            handle
                .dispatch(SessionCommand::ResetButtons)
                .expect("queue the reset")
                .wait()
                .await,
            Err(CommandError::Unconfirmed(_))
        ));
        handle
            .close()
            .await
            .expect("a state read never confirms the reset");
    }

    #[tokio::test(start_paused = true)]
    async fn refuses_the_a3968_reset_before_any_frame() {
        let handle =
            SessionRunner::start(Replay(boot(A3968, &body(A3968), startup_peers())), target());
        ready(&handle).await;
        assert_eq!(
            handle
                .dispatch(SessionCommand::ResetButtons)
                .expect("the command reaches validation")
                .wait()
                .await,
            Err(CommandError::Model(ModelError::InvalidButtonReset))
        );
        handle.close().await.expect("no reset frame was sent");
    }

    // ------------------------------------------------------------------
    // Multipoint
    // ------------------------------------------------------------------

    async fn confirm_multipoint_toggle(model: Model) {
        let dual = model.dual_connections.expect("model reports multipoint");
        let enabled = with_flags(model, &[(Some(dual), true)]);
        let disabled = with_flags(model, &[(Some(dual), false)]);
        let mut exchanges = boot(model, &enabled, startup_peers());
        exchanges.extend([
            (state_request(), Some(state_reply(&enabled))),
            (
                request(DUAL_CONNECTIONS_COMMAND, &[0]),
                Some(acknowledgement(DUAL_CONNECTIONS_COMMAND)),
            ),
            (state_request(), Some(state_reply(&disabled))),
            (state_request(), Some(state_reply(&disabled))),
            (
                request(DUAL_CONNECTIONS_COMMAND, &[1]),
                Some(acknowledgement(DUAL_CONNECTIONS_COMMAND)),
            ),
            (state_request(), Some(state_reply(&enabled))),
            (
                peer_request(),
                Some(single_peer_page(&[(0, true), (1, false)])),
            ),
        ]);
        let handle = SessionRunner::start(Replay(exchanges), target());
        ready(&handle).await;
        assert_eq!(peer_flags(&handle), Some(vec![true, true, false, false]));
        for (requested, flags) in [(false, None), (true, Some(vec![true, false]))] {
            let CommandOutcome::Applied(state) = handle
                .dispatch(SessionCommand::SetDualConnections(requested))
                .expect("queue the multipoint toggle")
                .wait()
                .await
                .expect("confirm the toggle")
            else {
                panic!("expected an applied multipoint toggle");
            };
            assert_eq!(
                state.dual_connections,
                Some(requested),
                "{:?}",
                model.driver
            );
            assert_eq!(peer_flags(&handle), flags, "{:?}", model.driver);
        }
        handle.close().await.expect("release the link");
    }

    #[tokio::test(start_paused = true)]
    async fn confirms_the_a3936_multipoint_enable_and_disable() {
        confirm_multipoint_toggle(A3936).await;
    }

    #[tokio::test(start_paused = true)]
    async fn confirms_the_a3968_multipoint_enable_and_disable() {
        confirm_multipoint_toggle(A3968).await;
    }

    #[tokio::test(start_paused = true)]
    async fn refuses_a3952_multipoint_before_the_frame() {
        let handle =
            SessionRunner::start(Replay(boot(A3952, &body(A3952), Bytes::new())), target());
        ready(&handle).await;
        assert_eq!(
            handle
                .dispatch(SessionCommand::SetDualConnections(true))
                .expect("the command reaches validation")
                .wait()
                .await,
            Err(CommandError::Model(ModelError::InvalidDualConnectionsWrite))
        );
        handle.close().await.expect("no multipoint frame was sent");
    }

    async fn confirm_peer_operations(model: Model) {
        let addresses = peer_addresses();
        let mut exchanges = boot(model, &body(model), startup_peers());
        // The pre-read of the connect decision shows one active source.
        exchanges.extend([
            (
                peer_request(),
                Some(peer_pages([true, false, false, false])),
            ),
            (request(CONNECT_PEER_COMMAND, &addresses[2]), None),
            (
                peer_request(),
                Some(single_peer_page(&[
                    (0, true),
                    (1, false),
                    (2, true),
                    (3, false),
                ])),
            ),
            // The pre-read of the disconnect decision shows the connected source.
            (
                peer_request(),
                Some(single_peer_page(&[
                    (0, true),
                    (1, false),
                    (2, true),
                    (3, false),
                ])),
            ),
            (request(DISCONNECT_PEER_COMMAND, &addresses[2]), None),
            (
                peer_request(),
                Some(single_peer_page(&[
                    (0, true),
                    (1, false),
                    (2, false),
                    (3, false),
                ])),
            ),
            // Forget is acknowledged, but only the independent fresh list confirms
            // the removal of the same opaque identity.
            (
                request(FORGET_PEER_COMMAND, &addresses[1]),
                Some(acknowledgement(FORGET_PEER_COMMAND)),
            ),
            (
                peer_request(),
                Some(single_peer_page(&[(0, true), (2, false), (3, false)])),
            ),
        ]);
        let handle = SessionRunner::start(Replay(exchanges), target());
        ready(&handle).await;
        let target_peer = peer_handle_id(&handle, 2);
        let forgotten = peer_handle_id(&handle, 1);

        let CommandOutcome::Applied(_) = handle
            .dispatch(SessionCommand::ConnectPeer { id: target_peer })
            .expect("queue the connect")
            .wait()
            .await
            .expect("confirm the connect from a fresh list")
        else {
            panic!("expected an applied connect");
        };
        assert_eq!(peer_flags(&handle), Some(vec![true, false, true, false]));

        let CommandOutcome::Applied(_) = handle
            .dispatch(SessionCommand::DisconnectPeer { id: target_peer })
            .expect("queue the disconnect")
            .wait()
            .await
            .expect("confirm the disconnect from a fresh list")
        else {
            panic!("expected an applied disconnect");
        };
        assert_eq!(peer_flags(&handle), Some(vec![true, false, false, false]));

        let CommandOutcome::Applied(_) = handle
            .dispatch(SessionCommand::ForgetPeer { id: forgotten })
            .expect("queue the forget")
            .wait()
            .await
            .expect("confirm the removal from the fresh identities")
        else {
            panic!("expected an applied forget");
        };
        assert_eq!(peer_flags(&handle), Some(vec![true, false, false]));
        handle.close().await.expect("release the link");
    }

    #[tokio::test(start_paused = true)]
    async fn confirms_the_a3936_peer_operations_from_fresh_lists() {
        confirm_peer_operations(A3936).await;
    }

    #[tokio::test(start_paused = true)]
    async fn confirms_the_a3968_peer_operations_from_fresh_lists() {
        confirm_peer_operations(A3968).await;
    }

    #[tokio::test(start_paused = true)]
    async fn rejects_a3936_connect_when_the_fresh_list_has_two_active_sources() {
        let mut exchanges = boot(A3936, &body(A3936), startup_peers());
        exchanges.push_back((peer_request(), Some(peer_pages([true, true, false, false]))));
        let handle = SessionRunner::start(Replay(exchanges), target());
        ready(&handle).await;
        let target_peer = peer_handle_id(&handle, 2);
        assert_eq!(
            handle
                .dispatch(SessionCommand::ConnectPeer { id: target_peer })
                .expect("queue the limited connect")
                .wait()
                .await,
            Err(CommandError::TooManyConnectedPeers)
        );
        handle.close().await.expect("no connect frame was sent");
    }

    #[tokio::test(start_paused = true)]
    async fn reports_a_vanished_a3936_connect_target_as_a_changed_list() {
        let mut exchanges = boot(A3936, &body(A3936), startup_peers());
        exchanges.push_back((
            peer_request(),
            Some(single_peer_page(&[(0, true), (1, false), (3, false)])),
        ));
        let handle = SessionRunner::start(Replay(exchanges), target());
        ready(&handle).await;
        let target_peer = peer_handle_id(&handle, 2);
        assert_eq!(
            handle
                .dispatch(SessionCommand::ConnectPeer { id: target_peer })
                .expect("queue the connect")
                .wait()
                .await,
            Err(CommandError::PeerListChanged)
        );
        handle.close().await.expect("no connect frame was sent");
    }

    #[tokio::test(start_paused = true)]
    async fn an_incomplete_a3968_list_never_confirms_disconnect() {
        let mut exchanges = boot(A3968, &body(A3968), startup_peers());
        exchanges.extend([
            (
                peer_request(),
                Some(peer_pages([true, false, false, false])),
            ),
            (request(DISCONNECT_PEER_COMMAND, &peer_addresses()[0]), None),
            // Only the first page of a two-page list arrives before the shared
            // deadline; a partial list must not confirm the action.
            (
                peer_request(),
                Some(peer_page(2, 1, &[(0, false), (1, true)])),
            ),
        ]);
        let handle = SessionRunner::start(Replay(exchanges), target());
        ready(&handle).await;
        let first = peer_handle_id(&handle, 0);
        assert!(matches!(
            handle
                .dispatch(SessionCommand::DisconnectPeer { id: first })
                .expect("queue the disconnect")
                .wait()
                .await,
            Err(CommandError::Unconfirmed(_))
        ));
        assert_eq!(peer_flags(&handle), None);
        handle.close().await.expect("release the link");
    }

    // ------------------------------------------------------------------
    // ANC / transparency sub-mode transitions
    // ------------------------------------------------------------------

    async fn confirm_sound_mode_steps(
        model: Model,
        initial_block: [u8; 6],
        command: SessionCommand,
        steps: &[[u8; 6]],
        final_block: [u8; 6],
    ) {
        let initial = with_sound_modes(model, initial_block);
        let applied = with_sound_modes(model, final_block);
        let mut exchanges = boot(model, &initial, startup_peers());
        exchanges.push_back((state_request(), Some(state_reply(&initial))));
        for step in steps {
            exchanges.push_back((
                request(SOUND_MODE_COMMAND, step),
                Some(acknowledgement(SOUND_MODE_COMMAND)),
            ));
        }
        exchanges.push_back((state_request(), Some(state_reply(&applied))));
        let handle = SessionRunner::start(Replay(exchanges), target());
        ready(&handle).await;
        let CommandOutcome::Applied(_) = handle
            .dispatch(command)
            .expect("queue the sub-mode change")
            .wait()
            .await
            .expect("confirm the sub-mode from the fresh block")
        else {
            panic!("expected an applied sub-mode change");
        };
        handle.close().await.expect("release the link");
    }

    #[tokio::test(start_paused = true)]
    async fn confirms_the_a3952_ordered_transparency_migration() {
        // The recorded block is [Normal, manual 3 / adaptive 0, FullyTransparent,
        // Manual, wind detected, unknown 1]. The legacy requirement tree enters
        // the transparency ambient mode, changes the sub-mode, and returns to the
        // measured ambient mode.
        confirm_sound_mode_steps(
            A3952,
            [0x02, 0x30, 0x00, 0x00, 0x01, 0x01],
            SessionCommand::SetTransparencyMode(TransparencyMode::VocalMode),
            &[
                [0x01, 0x30, 0x00, 0x00, 0x01, 0x01],
                [0x01, 0x30, 0x01, 0x00, 0x01, 0x01],
                [0x02, 0x30, 0x01, 0x00, 0x01, 0x01],
            ],
            [0x02, 0x30, 0x01, 0x00, 0x01, 0x01],
        )
        .await;
    }

    #[tokio::test(start_paused = true)]
    async fn confirms_the_a3952_single_step_submode_writes() {
        confirm_sound_mode_steps(
            A3952,
            [0x02, 0x30, 0x00, 0x00, 0x01, 0x01],
            SessionCommand::SetExtendedManualNoiseCanceling(1),
            &[
                [0x00, 0x30, 0x00, 0x00, 0x01, 0x01],
                [0x00, 0x10, 0x00, 0x00, 0x01, 0x01],
                [0x02, 0x10, 0x00, 0x00, 0x01, 0x01],
            ],
            [0x02, 0x10, 0x00, 0x00, 0x01, 0x01],
        )
        .await;
        confirm_sound_mode_steps(
            A3952,
            [0x02, 0x30, 0x00, 0x00, 0x01, 0x01],
            SessionCommand::SetExtendedNoiseCancelingMode(NoiseCancelingMode::Adaptive),
            &[
                [0x00, 0x30, 0x00, 0x00, 0x01, 0x01],
                [0x00, 0x30, 0x00, 0x01, 0x01, 0x01],
                [0x02, 0x30, 0x00, 0x01, 0x01, 0x01],
            ],
            [0x02, 0x30, 0x00, 0x01, 0x01, 0x01],
        )
        .await;
        confirm_sound_mode_steps(
            A3952,
            [0x02, 0x30, 0x00, 0x00, 0x01, 0x01],
            SessionCommand::SetExtendedWindNoiseSuppression(false),
            &[
                [0x01, 0x30, 0x00, 0x00, 0x01, 0x01],
                [0x01, 0x30, 0x00, 0x00, 0x00, 0x01],
                [0x02, 0x30, 0x00, 0x00, 0x00, 0x01],
            ],
            [0x02, 0x30, 0x00, 0x00, 0x00, 0x01],
        )
        .await;
    }

    #[tokio::test(start_paused = true)]
    async fn confirms_the_a3936_and_a3968_single_frame_submode_writes() {
        confirm_sound_mode_steps(
            A3936,
            [0x02, 0x30, 0x00, 0x01, 0x00, 0x00],
            SessionCommand::SetTransparencyMode(TransparencyMode::VocalMode),
            &[[0x02, 0x30, 0x01, 0x01, 0x00, 0x00]],
            [0x02, 0x30, 0x01, 0x01, 0x00, 0x00],
        )
        .await;
        confirm_sound_mode_steps(
            A3968,
            [0x00, 0x32, 0x01, 0x00, 0x00, 0xff],
            SessionCommand::SetExtendedNoiseCancelingMode(NoiseCancelingMode::Adaptive),
            &[[0x00, 0x32, 0x01, 0x01, 0x00, 0xff]],
            [0x00, 0x32, 0x01, 0x01, 0x00, 0xff],
        )
        .await;
    }

    #[tokio::test(start_paused = true)]
    async fn preserves_unknown_neighbouring_bytes_of_the_single_frame_models() {
        // An unrecognized noise-canceling byte and unexposed tail byte of the
        // A3936 are echoed exactly; only the requested manual level changes.
        confirm_sound_mode_steps(
            A3936,
            [0x02, 0x3f, 0x00, 0x09, 0x00, 0xaa],
            SessionCommand::SetExtendedManualNoiseCanceling(1),
            &[[0x02, 0x1f, 0x00, 0x09, 0x00, 0xaa]],
            [0x02, 0x1f, 0x00, 0x09, 0x00, 0xaa],
        )
        .await;
        // The A3968 writer fixes the unexposed last byte at FF.
        confirm_sound_mode_steps(
            A3968,
            [0x00, 0x32, 0x01, 0x00, 0x00, 0x12],
            SessionCommand::SetExtendedManualNoiseCanceling(2),
            &[[0x00, 0x22, 0x01, 0x00, 0x00, 0xff]],
            [0x00, 0x22, 0x01, 0x00, 0x00, 0xff],
        )
        .await;
    }

    #[tokio::test(start_paused = true)]
    async fn refuses_an_a3952_transition_with_an_unknown_control_byte() {
        use openscl4_models::ModelError;
        // The transparency byte is outside the documented values; the legacy
        // parser would silently default it, so the ordered migration refuses the
        // change before any frame instead of normalizing a neighbour.
        let initial = with_sound_modes(A3952, [0x02, 0x30, 0x05, 0x00, 0x01, 0x01]);
        let handle = SessionRunner::start(Replay(boot(A3952, &initial, Bytes::new())), target());
        ready(&handle).await;
        assert_eq!(
            handle
                .dispatch(SessionCommand::SetExtendedManualNoiseCanceling(1))
                .expect("the command reaches validation")
                .wait()
                .await,
            Err(CommandError::Model(ModelError::UnknownSoundModeField(
                "transparency mode"
            )))
        );
        handle.close().await.expect("no sub-mode frame was sent");
    }

    #[tokio::test(start_paused = true)]
    async fn a_changed_neighbour_never_confirms_the_a3952_submode_write() {
        let initial_block = [0x02, 0x30, 0x00, 0x00, 0x01, 0x01];
        let initial = with_sound_modes(A3952, initial_block);
        // The ordered migration enters the noise-canceling ambient mode first.
        // The final read-back reports the changed manual level but a different
        // preserved tail byte from the block the ordered path echoed from the
        // pre-read, so it is not the requested final block.
        let changed = with_sound_modes(A3952, [0x02, 0x10, 0x00, 0x00, 0x01, 0x02]);
        let mut exchanges = boot(A3952, &initial, Bytes::new());
        exchanges.extend([
            (state_request(), Some(state_reply(&initial))),
            (
                request(SOUND_MODE_COMMAND, &[0x00, 0x30, 0x00, 0x00, 0x01, 0x01]),
                Some(acknowledgement(SOUND_MODE_COMMAND)),
            ),
            (
                request(SOUND_MODE_COMMAND, &[0x00, 0x10, 0x00, 0x00, 0x01, 0x01]),
                Some(acknowledgement(SOUND_MODE_COMMAND)),
            ),
            (
                request(SOUND_MODE_COMMAND, &[0x02, 0x10, 0x00, 0x00, 0x01, 0x01]),
                Some(acknowledgement(SOUND_MODE_COMMAND)),
            ),
        ]);
        // The mismatch is retried until the read-back deadline.
        exchanges.extend(
            std::iter::repeat_with(|| (state_request(), Some(state_reply(&changed)))).take(15),
        );
        let handle = SessionRunner::start(Replay(exchanges), target());
        ready(&handle).await;
        assert!(matches!(
            handle
                .dispatch(SessionCommand::SetExtendedManualNoiseCanceling(1))
                .expect("queue the sub-mode change")
                .wait()
                .await,
            Err(CommandError::ExtendedSoundModeMismatch { .. })
        ));
        handle.close().await.expect("release the link");
    }

    #[tokio::test(start_paused = true)]
    async fn refuses_unregistered_submodes_before_any_frame() {
        for model in MODELS {
            let handle =
                SessionRunner::start(Replay(boot(model, &body(model), startup_peers())), target());
            ready(&handle).await;
            for command in [
                SessionCommand::SetTransportationMode(openscl4_models::TransportationMode::Plane),
                SessionCommand::SetExtendedManualNoiseCanceling(4),
                SessionCommand::SetEnvironmentDetection(true),
            ] {
                let result = handle
                    .dispatch(command)
                    .expect("the command reaches validation")
                    .wait()
                    .await;
                assert!(
                    matches!(result, Err(CommandError::Model(_))),
                    "{:?} {command:?}: {result:?}",
                    model.driver
                );
            }
            handle.close().await.expect("no sub-mode frame was sent");
        }
    }

    // ------------------------------------------------------------------
    // A3952 equalizer without HearID (03 86)
    // ------------------------------------------------------------------

    const SMALL_SPEAKERS: EqualizerSetting = EqualizerSetting {
        preset_id: 0x0012,
        volume_adjustments: [40, 30, 10, 0, -20, -30, -40, -40, 0, -120],
    };
    const SMALL_SPEAKERS_BANDS: [u8; 10] =
        [0xa0, 0x96, 0x82, 0x78, 0x64, 0x5a, 0x50, 0x50, 0x78, 0x00];
    /// The fixed `03 86` body derived independently from the legacy
    /// `SetEqualizerAndCustomHearId::body` no-hear-id branch: the requested
    /// curve for both channels, the absent marker in every hear-id field, a zero
    /// timestamp, the state's hear-id type and the legacy DRC block.
    const A3952_EQUALIZER_WITHOUT_HEAR_ID: [u8; 90] = [
        0x12, 0x00, 0xa0, 0x96, 0x82, 0x78, 0x64, 0x5a, 0x50, 0x50, 0x78, 0x00, 0xa0, 0x96, 0x82,
        0x78, 0x64, 0x5a, 0x50, 0x50, 0x78, 0x00, 0xff, 0xff, 0x00, 0xff, 0xff, 0xff, 0xff, 0xff,
        0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff,
        0x00, 0x00, 0x00, 0x00, 0x00, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff,
        0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x7b, 0x7a, 0x78, 0x79, 0x76,
        0x76, 0x75, 0x74, 0x78, 0x00, 0x7b, 0x7a, 0x78, 0x79, 0x76, 0x76, 0x75, 0x74, 0x78, 0x00,
    ];

    #[tokio::test(start_paused = true)]
    async fn confirms_the_a3952_no_hear_id_equalizer_write() {
        let preset = A3952.equalizer_preset;
        // The age-range byte is the absent marker, so the legacy builder selects
        // the `03 86` format.
        let mut initial = body(A3952);
        initial[54] = u8::MAX;
        let mut applied = initial.clone();
        applied[preset..preset + 2].copy_from_slice(&SMALL_SPEAKERS.preset_id.to_le_bytes());
        applied[preset + 2..preset + 2 + SMALL_SPEAKERS_BANDS.len()]
            .copy_from_slice(&SMALL_SPEAKERS_BANDS);
        applied
            [preset + 2 + SMALL_SPEAKERS_BANDS.len()..preset + 2 + 2 * SMALL_SPEAKERS_BANDS.len()]
            .copy_from_slice(&SMALL_SPEAKERS_BANDS);
        let mut exchanges = boot(A3952, &initial, Bytes::new());
        exchanges.extend([
            (state_request(), Some(state_reply(&initial))),
            (
                request(
                    EQUALIZER_WITHOUT_HEAR_ID_COMMAND,
                    &A3952_EQUALIZER_WITHOUT_HEAR_ID,
                ),
                Some(acknowledgement(EQUALIZER_WITHOUT_HEAR_ID_COMMAND)),
            ),
            (state_request(), Some(state_reply(&applied))),
        ]);
        let handle = SessionRunner::start(Replay(exchanges), target());
        ready(&handle).await;
        let CommandOutcome::Applied(state) = handle
            .dispatch(SessionCommand::ApplyQuickPreset(QuickPresetValues {
                equalizer: Some(SMALL_SPEAKERS),
                ..Default::default()
            }))
            .expect("queue the equalizer write")
            .wait()
            .await
            .expect("confirm the 03 86 write from both channels")
        else {
            panic!("expected an applied equalizer write");
        };
        assert_eq!(state.equalizer_left, Some(SMALL_SPEAKERS));
        assert_eq!(state.equalizer_right, Some(SMALL_SPEAKERS));
        handle.close().await.expect("release the link");
    }

    #[tokio::test(start_paused = true)]
    async fn rejects_the_a3952_no_hear_id_write_when_the_read_back_keeps_one_channel() {
        let preset = A3952.equalizer_preset;
        let mut initial = body(A3952);
        initial[54] = u8::MAX;
        let mut partial = initial.clone();
        partial[preset..preset + 2].copy_from_slice(&SMALL_SPEAKERS.preset_id.to_le_bytes());
        partial[preset + 2..preset + 2 + SMALL_SPEAKERS_BANDS.len()]
            .copy_from_slice(&SMALL_SPEAKERS_BANDS);
        let mut exchanges = boot(A3952, &initial, Bytes::new());
        exchanges.extend([
            (state_request(), Some(state_reply(&initial))),
            (
                request(
                    EQUALIZER_WITHOUT_HEAR_ID_COMMAND,
                    &A3952_EQUALIZER_WITHOUT_HEAR_ID,
                ),
                Some(acknowledgement(EQUALIZER_WITHOUT_HEAR_ID_COMMAND)),
            ),
        ]);
        // The read-back deadline is 1500 ms and each retry waits 100 ms.
        exchanges.extend(
            std::iter::repeat_with(|| (state_request(), Some(state_reply(&partial)))).take(15),
        );
        let handle = SessionRunner::start(Replay(exchanges), target());
        ready(&handle).await;
        assert!(matches!(
            handle
                .dispatch(SessionCommand::ApplyQuickPreset(QuickPresetValues {
                    equalizer: Some(SMALL_SPEAKERS),
                    ..Default::default()
                }))
                .expect("queue the equalizer write")
                .wait()
                .await,
            Err(CommandError::Unconfirmed(_)) | Err(CommandError::PresetMismatch { .. })
        ));
        handle.close().await.expect("release the link");
    }

    // ------------------------------------------------------------------
    // A3968 surround sound
    // ------------------------------------------------------------------

    #[tokio::test(start_paused = true)]
    async fn confirms_the_a3968_surround_sound_write() {
        let offset = A3968.surrounding.expect("the model reports the flag");
        let mut initial = body(A3968);
        initial[offset] = 1;
        let mut applied = initial.clone();
        applied[offset] = 0;
        let mut exchanges = boot(A3968, &initial, startup_peers());
        exchanges.extend([
            (state_request(), Some(state_reply(&initial))),
            (
                request(SURROUND_SOUND_COMMAND, &[0]),
                Some(acknowledgement(SURROUND_SOUND_COMMAND)),
            ),
            (state_request(), Some(state_reply(&applied))),
        ]);
        let handle = SessionRunner::start(Replay(exchanges), target());
        ready(&handle).await;
        let CommandOutcome::Applied(state) = handle
            .dispatch(SessionCommand::SetSurroundSound(false))
            .expect("queue the surround-sound write")
            .wait()
            .await
            .expect("confirm the surround-sound flag from its state read-back")
        else {
            panic!("expected an applied surround-sound write");
        };
        assert_eq!(state.settings.surround_sound, Some(false));
        handle.close().await.expect("release the link");
    }

    #[tokio::test(start_paused = true)]
    async fn refuses_the_surround_sound_write_on_models_without_the_registration() {
        for model in [A3936, A3952] {
            let handle =
                SessionRunner::start(Replay(boot(model, &body(model), startup_peers())), target());
            ready(&handle).await;
            assert_eq!(
                handle
                    .dispatch(SessionCommand::SetSurroundSound(true))
                    .expect("the command reaches validation")
                    .wait()
                    .await,
                Err(CommandError::Model(ModelError::InvalidSurroundSoundWrite))
            );
            handle.close().await.expect("no surround frame was sent");
        }
    }
}

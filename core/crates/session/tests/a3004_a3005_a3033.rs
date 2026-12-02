#![forbid(unsafe_code)]

#[cfg(test)]
#[path = "support/capture_replay.rs"]
mod capture_replay;

#[cfg(test)]
mod tests {
    use std::{
        collections::VecDeque,
        fs,
        sync::{Arc, Mutex},
        time::Duration,
    };

    use async_trait::async_trait;
    use bytes::Bytes;
    use openscl4_models::{AutoPowerOff, AutoPowerOffSetting, ModelError};
    use openscl4_protocol::{Direction, encode_frame};
    use openscl4_session::{
        CommandError, CommandOutcome, ConnectionState, DeviceState, DispatchError,
        EqualizerSetting, IoStage, ModelDriver, PeerId, PendingCommand, QuickPresetValues,
        SessionCommand, SessionError, SessionHandle, SessionRunner, SoundMode,
    };
    use openscl4_transport::{
        ConnectTarget, LinkRx, LinkTx, RedactedMac, TransportError, TransportLink,
        TransportProvider,
    };
    use openscl4_transport_mock::{VirtualA3004, VirtualA3005, VirtualA3033};

    use super::capture_replay::Replay;

    // Reference wire opcodes from the legacy fixtures and packet builders.
    const IDENTITY_COMMAND: [u8; 2] = [0x01, 0x05];
    const STATE_COMMAND: [u8; 2] = [0x01, 0x01];
    const SOUND_MODE_COMMAND: [u8; 2] = [0x06, 0x81];
    const EQUALIZER_WITH_DRC_COMMAND: [u8; 2] = [0x02, 0x83];
    const EIGHT_BAND_EQUALIZER_COMMAND: [u8; 2] = [0x02, 0x81];
    const AUTO_POWER_OFF_COMMAND: [u8; 2] = [0x01, 0x86];
    const DUAL_CONNECTIONS_COMMAND: [u8; 2] = [0x0b, 0x84];
    const DUAL_CONNECTIONS_PEERS_COMMAND: [u8; 2] = [0x0b, 0x01];
    const DUAL_CONNECTIONS_DISCONNECT_COMMAND: [u8; 2] = [0x0b, 0x81];
    const DUAL_CONNECTIONS_CONNECT_COMMAND: [u8; 2] = [0x0b, 0x82];
    const DUAL_CONNECTIONS_FORGET_COMMAND: [u8; 2] = [0x0b, 0x83];
    const WEARING_DETECTION_COMMAND: [u8; 2] = [0x01, 0x81];

    const A3004_STATE: &[u8] = include_bytes!("../../../data/a3004-pilot-state.bin");
    const A3005_STATE: &[u8] = include_bytes!("../../../data/a3005-pilot-state.bin");
    const A3033_STATE: &[u8] = include_bytes!("../../../data/a3033-pilot-state.bin");
    /// The two fixed `0B 01` pages derived from the legacy page container.
    const A3005_PEERS_PAGE_1: &[u8] = include_bytes!("../../../data/a3005-peers-page-1.bin");
    const A3005_PEERS_PAGE_2: &[u8] = include_bytes!("../../../data/a3005-peers-page-2.bin");
    /// The fixed `0B 01` re-read after forgetting the second peer.
    const A3005_PEERS_AFTER_FORGET: &[u8] =
        include_bytes!("../../../data/a3005-peers-after-forget.bin");
    /// Body offset of the A3005 dual-connections enabled flag.
    const A3005_DUAL_CONNECTIONS: usize = 41;

    /// Synthetic peer identifiers carried by the two fixed pages. Neither the
    /// published list nor a diagnostic export may retain them.
    const PEER_MAC_ADDRESSES: [[u8; 6]; 3] = [
        [0x02, 0x11, 0x22, 0x33, 0x44, 0x55],
        [0x02, 0x11, 0x22, 0x33, 0x44, 0x66],
        [0x02, 0x11, 0x22, 0x33, 0x44, 0x77],
    ];
    const PEER_NAMES: [&str; 3] = [
        "Synthetic Peer One",
        "Synthetic Peer Two",
        "Synthetic Peer Three",
    ];

    /// The legacy `set_equalizer_with_drc` curve with the family defaults in the
    /// last two bands, as published in
    /// `core/data/a3004-a3005-a3033-reference.json`.
    const DRC_CURVE: EqualizerSetting = EqualizerSetting {
        preset_id: 0xfefe,
        volume_adjustments: [-60, 60, 23, 120, 22, -120, -4, 16, 0, -120],
    };
    /// The ten-band write body from the legacy DRC builder: curve, then DRC.
    const DRC_WRITE_BODY: [u8; 22] = [
        0xfe, 0xfe, 0x3c, 0xb4, 0x8f, 0xf0, 0x8e, 0x00, 0x74, 0x88, 0x78, 0x00, 0x6d, 0x86, 0x70,
        0x88, 0x7b, 0x66, 0x7e, 0x79, 0x78, 0x00,
    ];
    /// The legacy `set_equalizer` example curve and its eight-band body.
    const EIGHT_BAND_CURVE: EqualizerSetting = EqualizerSetting {
        preset_id: 0xfefe,
        volume_adjustments: [-60, 60, 23, 40, 22, 60, -4, 16, 0, 0],
    };
    const EIGHT_BAND_WRITE_BODY: [u8; 10] =
        [0xfe, 0xfe, 0x3c, 0xb4, 0x8f, 0xa0, 0x8e, 0xb4, 0x74, 0x88];

    #[tokio::test(start_paused = true)]
    async fn reads_the_reference_state_for_each_public_code() {
        let (handle, frames) = start(VirtualA3004);
        let state = ready(&handle).await;
        assert_eq!(state.model, ModelDriver::A3004);
        assert_eq!(state.sound_mode, Some(SoundMode::NoiseCanceling));
        assert_eq!(state.battery.device, Some(80));
        assert_eq!(
            state.firmware_device.map(|firmware| firmware.to_string()),
            Some("00.26".to_owned())
        );
        assert_eq!(
            state.equalizer,
            Some(EqualizerSetting {
                preset_id: 0xfefe,
                volume_adjustments: [0; 10],
            })
        );
        assert_eq!(state.auto_power_off, None);
        handle.close().await.expect("close virtual link");
        assert_eq!(
            commands(&frames),
            vec![[0x01, 0x05], [0x01, 0x01]],
            "state-only discovery sends one identity probe and one state read"
        );

        let (handle, _) = start(VirtualA3005);
        let state = ready(&handle).await;
        assert_eq!(state.model, ModelDriver::A3005);
        assert_eq!(state.sound_mode, None);
        assert_eq!(state.battery.device, Some(80));
        assert_eq!(
            state.firmware_device.map(|firmware| firmware.to_string()),
            Some("01.21".to_owned())
        );
        assert_eq!(state.dual_connections, Some(true));
        assert_eq!(
            state.auto_power_off,
            Some(AutoPowerOff {
                enabled: true,
                duration: 1,
            })
        );
        assert_eq!(
            handle
                .dual_connections_peers()
                .as_deref()
                .map(|peers| peers.iter().map(|peer| peer.connected).collect::<Vec<_>>()),
            Some(vec![true, false, false]),
            "the virtual A3005 replays the fixed peer pages as a masked list"
        );
        handle.close().await.expect("close virtual link");

        let (handle, _) = start(VirtualA3033);
        let state = ready(&handle).await;
        assert_eq!(state.model, ModelDriver::A3033);
        assert_eq!(state.sound_mode, None);
        assert_eq!(state.battery.device, Some(80));
        assert_eq!(
            state.firmware_device.map(|firmware| firmware.to_string()),
            Some("01.21".to_owned())
        );
        assert_eq!(state.wearing_detection, Some(true));
        handle.close().await.expect("close virtual link");
    }

    #[tokio::test(start_paused = true)]
    async fn confirms_the_a3004_ambient_mode_cycle_from_preset_replies() {
        let initial = state_body(A3004_STATE).to_vec();
        let initial_reply = inbound(&initial);
        let normal = state_with(&initial, 35, &[2]);
        let normal_reply = inbound(&normal);
        let replay = Replay(VecDeque::from([
            (request(IDENTITY_COMMAND, &[]), None),
            (request(STATE_COMMAND, &[]), Some(initial_reply.clone())),
            (request(STATE_COMMAND, &[]), Some(initial_reply)),
            (request(SOUND_MODE_COMMAND, &[2, 0x3f, 0x02, 0xff]), None),
            (request(STATE_COMMAND, &[]), Some(normal_reply.clone())),
            (request(STATE_COMMAND, &[]), Some(normal_reply)),
            (request(SOUND_MODE_COMMAND, &[0, 0x3f, 0x02, 0xff]), None),
            (request(STATE_COMMAND, &[]), Some(inbound(&initial))),
        ]));
        let handle = SessionRunner::start(replay, target());
        let initial_state = ready(&handle).await;
        assert_eq!(initial_state.sound_mode, Some(SoundMode::NoiseCanceling));

        let changed = wait(
            handle
                .dispatch(SessionCommand::SetAmbientSoundMode(SoundMode::Normal))
                .expect("queue normal"),
        )
        .await
        .expect("confirm normal");
        assert_eq!(changed.sound_mode, Some(SoundMode::Normal));
        assert_eq!(changed.equalizer, initial_state.equalizer);
        assert_eq!(
            changed.a3004_sound_mode_write(SoundMode::Normal),
            Ok([2, 0x3f, 0x02, 0xff])
        );

        let restored = wait(
            handle
                .dispatch(SessionCommand::SetAmbientSoundMode(
                    SoundMode::NoiseCanceling,
                ))
                .expect("queue noise canceling"),
        )
        .await
        .expect("confirm noise canceling");
        assert_eq!(restored.sound_mode, Some(SoundMode::NoiseCanceling));
        assert_eq!(ready(&handle).await, restored);
        handle.close().await.expect("close virtual link");
    }

    #[tokio::test(start_paused = true)]
    async fn confirms_the_a3004_ten_band_curve_from_preset_replies() {
        let initial = state_body(A3004_STATE).to_vec();
        let after = state_with_ten_band_curve(&initial);
        let replay = Replay(VecDeque::from([
            (request(IDENTITY_COMMAND, &[]), None),
            (request(STATE_COMMAND, &[]), Some(inbound(&initial))),
            (request(STATE_COMMAND, &[]), Some(inbound(&initial))),
            (request(EQUALIZER_WITH_DRC_COMMAND, &DRC_WRITE_BODY), None),
            (request(STATE_COMMAND, &[]), Some(inbound(&after))),
        ]));
        let handle = SessionRunner::start(replay, target());
        let initial_state = ready(&handle).await;
        assert_eq!(
            initial_state.equalizer,
            Some(EqualizerSetting {
                preset_id: 0xfefe,
                volume_adjustments: [0; 10],
            })
        );

        let applied = wait(
            handle
                .dispatch(SessionCommand::ApplyQuickPreset(QuickPresetValues {
                    equalizer: Some(DRC_CURVE),
                    ..Default::default()
                }))
                .expect("queue the curve"),
        )
        .await
        .expect("confirm the curve");
        assert_eq!(applied.equalizer, Some(DRC_CURVE));
        handle.close().await.expect("close virtual link");
    }

    #[tokio::test(start_paused = true)]
    async fn confirms_a3005_auto_power_off_and_dual_connections() {
        let initial = state_body(A3005_STATE).to_vec();
        let auto_off = state_with(&initial, 46, &[0, 1]);
        let auto_120 = state_with(&initial, 46, &[1, 3]);
        let dual_off = state_with(&auto_120, 41, &[0]);
        let replay = Replay(VecDeque::from([
            (request(IDENTITY_COMMAND, &[]), None),
            (request(STATE_COMMAND, &[]), Some(inbound(&initial))),
            (
                request(DUAL_CONNECTIONS_PEERS_COMMAND, &[]),
                Some(inbound_command(DUAL_CONNECTIONS_PEERS_COMMAND, &[1, 1])),
            ),
            (request(STATE_COMMAND, &[]), Some(inbound(&initial))),
            (request(AUTO_POWER_OFF_COMMAND, &[0, 1]), None),
            (request(STATE_COMMAND, &[]), Some(inbound(&auto_off))),
            (request(STATE_COMMAND, &[]), Some(inbound(&auto_off))),
            (request(AUTO_POWER_OFF_COMMAND, &[1, 3]), None),
            (request(STATE_COMMAND, &[]), Some(inbound(&auto_120))),
            (request(STATE_COMMAND, &[]), Some(inbound(&auto_120))),
            (request(DUAL_CONNECTIONS_COMMAND, &[0]), None),
            (request(STATE_COMMAND, &[]), Some(inbound(&dual_off))),
            (request(STATE_COMMAND, &[]), Some(inbound(&dual_off))),
            (request(DUAL_CONNECTIONS_COMMAND, &[1]), None),
            (request(STATE_COMMAND, &[]), Some(inbound(&initial))),
            (
                request(DUAL_CONNECTIONS_PEERS_COMMAND, &[]),
                Some(inbound_command(DUAL_CONNECTIONS_PEERS_COMMAND, &[1, 1])),
            ),
        ]));
        let handle = SessionRunner::start(replay, target());
        let initial_state = ready(&handle).await;
        assert_eq!(initial_state.dual_connections, Some(true));
        assert_eq!(
            initial_state.auto_power_off,
            Some(AutoPowerOff {
                enabled: true,
                duration: 1,
            })
        );

        let disabled = wait(
            handle
                .dispatch(SessionCommand::SetAutoPowerOff(
                    AutoPowerOffSetting::Disabled,
                ))
                .expect("queue disable"),
        )
        .await
        .expect("confirm disable");
        assert_eq!(
            disabled.auto_power_off,
            Some(AutoPowerOff {
                enabled: false,
                duration: 1,
            })
        );

        let enabled = wait(
            handle
                .dispatch(SessionCommand::SetAutoPowerOff(
                    AutoPowerOffSetting::Enabled(3),
                ))
                .expect("queue enable"),
        )
        .await
        .expect("confirm enable");
        assert_eq!(
            enabled.auto_power_off,
            Some(AutoPowerOff {
                enabled: true,
                duration: 3,
            })
        );

        let dual_disabled = wait(
            handle
                .dispatch(SessionCommand::SetDualConnections(false))
                .expect("queue dual connections off"),
        )
        .await
        .expect("confirm dual connections off");
        assert_eq!(dual_disabled.dual_connections, Some(false));

        let dual_enabled = wait(
            handle
                .dispatch(SessionCommand::SetDualConnections(true))
                .expect("queue dual connections on"),
        )
        .await
        .expect("confirm dual connections on");
        assert_eq!(dual_enabled.dual_connections, Some(true));
        assert_eq!(
            handle
                .dual_connections_peers()
                .as_deref()
                .map(|peers| peers.iter().map(|peer| peer.connected).collect::<Vec<_>>()),
            Some(Vec::new()),
            "the confirmed enable reads the list of the new multipoint session"
        );
        handle.close().await.expect("close virtual link");
    }

    #[tokio::test(start_paused = true)]
    async fn confirms_the_a3005_ten_band_curve_from_preset_replies() {
        let initial = state_body(A3005_STATE).to_vec();
        let after = state_with_ten_band_curve(&initial);
        let replay = Replay(VecDeque::from([
            (request(IDENTITY_COMMAND, &[]), None),
            (request(STATE_COMMAND, &[]), Some(inbound(&initial))),
            (
                request(DUAL_CONNECTIONS_PEERS_COMMAND, &[]),
                Some(inbound_command(DUAL_CONNECTIONS_PEERS_COMMAND, &[1, 1])),
            ),
            (request(STATE_COMMAND, &[]), Some(inbound(&initial))),
            (request(EQUALIZER_WITH_DRC_COMMAND, &DRC_WRITE_BODY), None),
            (request(STATE_COMMAND, &[]), Some(inbound(&after))),
        ]));
        let handle = SessionRunner::start(replay, target());
        ready(&handle).await;

        let applied = wait(
            handle
                .dispatch(SessionCommand::ApplyQuickPreset(QuickPresetValues {
                    equalizer: Some(DRC_CURVE),
                    ..Default::default()
                }))
                .expect("queue the curve"),
        )
        .await
        .expect("confirm the curve");
        assert_eq!(applied.equalizer, Some(DRC_CURVE));
        assert_eq!(applied.dual_connections, Some(true));
        handle.close().await.expect("close virtual link");
    }

    #[tokio::test(start_paused = true)]
    async fn reads_the_a3005_dual_connections_peer_list_and_masks_identifiers() {
        let initial = state_body(A3005_STATE).to_vec();
        let replay = Replay(VecDeque::from([
            (request(IDENTITY_COMMAND, &[]), None),
            (request(STATE_COMMAND, &[]), Some(inbound(&initial))),
            (
                request(DUAL_CONNECTIONS_PEERS_COMMAND, &[]),
                Some(peer_pages()),
            ),
        ]));
        let (handle, frames) = start(replay);
        let state = ready(&handle).await;
        assert_eq!(state.dual_connections, Some(true));

        let peers = handle
            .dual_connections_peers()
            .expect("the enabled flag starts the conditional peer read");
        assert_eq!(
            peers.iter().map(|peer| peer.connected).collect::<Vec<_>>(),
            [true, false, false],
            "both fixed pages assemble into one ordered, masked list"
        );
        // Every published peer has its own opaque identity, so a command can
        // address one entry without referring to its position.
        assert_ne!(peers[0].id, peers[1].id);
        assert_ne!(peers[1].id, peers[2].id);
        assert_eq!(
            commands(&frames),
            vec![[0x01, 0x05], [0x01, 0x01], DUAL_CONNECTIONS_PEERS_COMMAND],
            "the peer list is read once, only for a model that reports it"
        );

        // The published list keeps no address or name from the fixed pages.
        let rendered = format!("{peers:?}").to_ascii_lowercase();
        for address in PEER_MAC_ADDRESSES {
            assert!(
                !rendered.contains(&hex_identifier(&address)),
                "published peer list kept its address"
            );
        }
        for name in PEER_NAMES {
            assert!(
                !rendered.contains(&name.to_ascii_lowercase()),
                "published peer list kept its name"
            );
        }
        handle.close().await.expect("close virtual link");
    }

    #[tokio::test(start_paused = true)]
    async fn skips_the_a3005_peer_list_read_when_dual_connections_are_disabled() {
        let mut initial = state_body(A3005_STATE).to_vec();
        initial[A3005_DUAL_CONNECTIONS] = 0;
        let replay = Replay(VecDeque::from([
            (request(IDENTITY_COMMAND, &[]), None),
            (request(STATE_COMMAND, &[]), Some(inbound(&initial))),
        ]));
        let (handle, frames) = start(replay);
        let state = ready(&handle).await;
        assert_eq!(state.dual_connections, Some(false));
        assert_eq!(
            handle.dual_connections_peers(),
            None,
            "a disabled flag never starts the peer read"
        );
        assert_eq!(
            commands(&frames),
            vec![[0x01, 0x05], [0x01, 0x01]],
            "no peer-list request without the enabled flag"
        );
        handle.close().await.expect("close virtual link");
    }

    #[tokio::test(start_paused = true)]
    async fn collects_a3005_peer_pages_that_arrive_out_of_order() {
        let initial = state_body(A3005_STATE).to_vec();
        let replay = Replay(VecDeque::from([
            (request(IDENTITY_COMMAND, &[]), None),
            (request(STATE_COMMAND, &[]), Some(inbound(&initial))),
            (
                request(DUAL_CONNECTIONS_PEERS_COMMAND, &[]),
                Some(reversed_peer_pages()),
            ),
        ]));
        let (handle, _) = start(replay);
        let state = ready(&handle).await;
        assert_eq!(state.dual_connections, Some(true));
        assert_eq!(
            peer_flags(&handle),
            Some(vec![true, false, false]),
            "a page that arrives before an earlier page is kept and the list \
             is published in device order"
        );
        handle.close().await.expect("close virtual link");
    }

    #[tokio::test(start_paused = true)]
    async fn a_confirmed_a3005_disable_discards_the_peer_list() {
        let initial = state_body(A3005_STATE).to_vec();
        let disabled = state_with(&initial, A3005_DUAL_CONNECTIONS, &[0]);
        let replay = Replay(VecDeque::from([
            (request(IDENTITY_COMMAND, &[]), None),
            (request(STATE_COMMAND, &[]), Some(inbound(&initial))),
            (
                request(DUAL_CONNECTIONS_PEERS_COMMAND, &[]),
                Some(peer_pages()),
            ),
            (request(STATE_COMMAND, &[]), Some(inbound(&initial))),
            (request(DUAL_CONNECTIONS_COMMAND, &[0]), None),
            (request(STATE_COMMAND, &[]), Some(inbound(&disabled))),
        ]));
        let (handle, frames) = start(replay);
        ready(&handle).await;
        assert!(
            handle.dual_connections_peers().is_some(),
            "the startup read publishes a list while multipoint is enabled"
        );

        let applied = wait(
            handle
                .dispatch(SessionCommand::SetDualConnections(false))
                .expect("queue dual connections off"),
        )
        .await
        .expect("confirm dual connections off");
        assert_eq!(applied.dual_connections, Some(false));
        assert_eq!(
            handle.dual_connections_peers(),
            None,
            "a confirmed disable leaves no peer list of the ended multipoint session"
        );
        assert_eq!(
            commands(&frames),
            vec![
                IDENTITY_COMMAND,
                STATE_COMMAND,
                DUAL_CONNECTIONS_PEERS_COMMAND,
                STATE_COMMAND,
                DUAL_CONNECTIONS_COMMAND,
                STATE_COMMAND,
            ],
            "a confirmed disable neither reads nor keeps a peer list"
        );
        handle.close().await.expect("close virtual link");
    }

    #[tokio::test(start_paused = true)]
    async fn a_confirmed_a3005_enable_reads_the_peer_list_again() {
        let mut disabled = state_body(A3005_STATE).to_vec();
        disabled[A3005_DUAL_CONNECTIONS] = 0;
        let enabled = state_with(&disabled, A3005_DUAL_CONNECTIONS, &[1]);
        let replay = Replay(VecDeque::from([
            (request(IDENTITY_COMMAND, &[]), None),
            (request(STATE_COMMAND, &[]), Some(inbound(&disabled))),
            (request(STATE_COMMAND, &[]), Some(inbound(&disabled))),
            (request(DUAL_CONNECTIONS_COMMAND, &[1]), None),
            (request(STATE_COMMAND, &[]), Some(inbound(&enabled))),
            (
                request(DUAL_CONNECTIONS_PEERS_COMMAND, &[]),
                Some(peer_pages()),
            ),
        ]));
        let (handle, frames) = start(replay);
        let state = ready(&handle).await;
        assert_eq!(state.dual_connections, Some(false));
        assert_eq!(
            handle.dual_connections_peers(),
            None,
            "a disabled start never reads a peer list"
        );

        let applied = wait(
            handle
                .dispatch(SessionCommand::SetDualConnections(true))
                .expect("queue dual connections on"),
        )
        .await
        .expect("confirm dual connections on");
        assert_eq!(applied.dual_connections, Some(true));
        assert_eq!(
            peer_flags(&handle),
            Some(vec![true, false, false]),
            "a confirmed enable reads the list of the new multipoint session \
             before the write completes"
        );
        assert_eq!(
            commands(&frames),
            vec![
                IDENTITY_COMMAND,
                STATE_COMMAND,
                STATE_COMMAND,
                DUAL_CONNECTIONS_COMMAND,
                STATE_COMMAND,
                DUAL_CONNECTIONS_PEERS_COMMAND,
            ],
            "the confirmed enable starts exactly one new peer-list read"
        );
        handle.close().await.expect("close virtual link");
    }

    #[tokio::test(start_paused = true)]
    async fn a_missing_a3005_peer_page_still_completes_a_confirmed_enable() {
        let mut disabled = state_body(A3005_STATE).to_vec();
        disabled[A3005_DUAL_CONNECTIONS] = 0;
        let enabled = state_with(&disabled, A3005_DUAL_CONNECTIONS, &[1]);
        let replay = Replay(VecDeque::from([
            (request(IDENTITY_COMMAND, &[]), None),
            (request(STATE_COMMAND, &[]), Some(inbound(&disabled))),
            (request(STATE_COMMAND, &[]), Some(inbound(&disabled))),
            (request(DUAL_CONNECTIONS_COMMAND, &[1]), None),
            (request(STATE_COMMAND, &[]), Some(inbound(&enabled))),
            (
                request(DUAL_CONNECTIONS_PEERS_COMMAND, &[]),
                // The first of two pages arrives, the second never does.
                Some(Bytes::from_static(A3005_PEERS_PAGE_1)),
            ),
        ]));
        let (handle, _) = start(replay);
        ready(&handle).await;

        let applied = wait(
            handle
                .dispatch(SessionCommand::SetDualConnections(true))
                .expect("queue dual connections on"),
        )
        .await
        .expect("an incomplete refresh read must not withhold the confirmed write");
        assert_eq!(applied.dual_connections, Some(true));
        assert_eq!(
            handle.dual_connections_peers(),
            None,
            "a partial page sequence still publishes no list"
        );
        handle.close().await.expect("close virtual link");
    }

    #[tokio::test(start_paused = true)]
    async fn an_incomplete_a3005_peer_page_sequence_publishes_no_list() {
        let initial = state_body(A3005_STATE).to_vec();
        let replay = Replay(VecDeque::from([
            (request(IDENTITY_COMMAND, &[]), None),
            (request(STATE_COMMAND, &[]), Some(inbound(&initial))),
            (
                request(DUAL_CONNECTIONS_PEERS_COMMAND, &[]),
                // The first of two pages arrives, the second never does.
                Some(Bytes::from_static(A3005_PEERS_PAGE_1)),
            ),
        ]));
        let (handle, frames) = start(replay);
        // The identity fallback holds one reply timeout, and the partial page
        // sequence waits the legacy multi-response deadline (5 s) before the
        // list is abandoned.
        let state = ready_by(&handle, Duration::from_secs(7)).await;
        assert_eq!(state.dual_connections, Some(true));
        assert_eq!(
            handle.dual_connections_peers(),
            None,
            "a partial page sequence must not become the confirmed list"
        );
        assert_eq!(
            commands(&frames),
            vec![[0x01, 0x05], [0x01, 0x01], DUAL_CONNECTIONS_PEERS_COMMAND]
        );
        handle.close().await.expect("close virtual link");
    }

    /// The fixed legacy `dual_connections_forget` frame for the second peer of
    /// the fixture list. The address is the synthetic one from the page, not a
    /// value computed by the code under test.
    const A3005_FORGET_FRAME: [u8; 16] = [
        0x08, 0xee, 0x00, 0x00, 0x00, 0x0b, 0x83, 0x10, 0x00, 0x02, 0x11, 0x22, 0x33, 0x44, 0x66,
        0xa6,
    ];
    /// The empty-body `0B 83` acknowledgement of the legacy reply path.
    const A3005_FORGET_ACK: [u8; 10] = [0x09, 0xff, 0x00, 0x00, 0x01, 0x0b, 0x83, 0x0a, 0x00, 0xa1];

    fn forget_frame() -> Bytes {
        Bytes::from_static(&A3005_FORGET_FRAME)
    }

    fn forget_ack() -> Bytes {
        Bytes::from_static(&A3005_FORGET_ACK)
    }

    fn after_forget_page() -> Bytes {
        Bytes::from_static(A3005_PEERS_AFTER_FORGET)
    }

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

    /// An opaque identity of a peer this session never confirmed.
    fn unlisted_peer_id() -> PeerId {
        let page = openscl4_models::decode_dual_connections_page(&[
            1, 1, 0x28, 1, 0x02, 0x11, 0x22, 0x33, 0x44, 0x99,
        ])
        .expect("a synthetic page with an unlisted peer");
        page.peers()[0].id
    }

    #[tokio::test(start_paused = true)]
    async fn forgets_the_a3005_peer_by_its_identity_and_confirms_it_from_a_fresh_list() {
        let initial = state_body(A3005_STATE).to_vec();
        let replay = Replay(VecDeque::from([
            (request(IDENTITY_COMMAND, &[]), None),
            (request(STATE_COMMAND, &[]), Some(inbound(&initial))),
            (
                request(DUAL_CONNECTIONS_PEERS_COMMAND, &[]),
                Some(peer_pages()),
            ),
            (forget_frame(), Some(forget_ack())),
            (
                request(DUAL_CONNECTIONS_PEERS_COMMAND, &[]),
                Some(after_forget_page()),
            ),
        ]));
        let (handle, frames) = start(replay);
        let state = ready(&handle).await;
        assert_eq!(state.dual_connections, Some(true));
        assert_eq!(peer_flags(&handle), Some(vec![true, false, false]));
        let second = peer_id(&handle, 1);

        let applied = wait(
            handle
                .dispatch(SessionCommand::ForgetPeer { id: second })
                .expect("queue the forget"),
        )
        .await
        .expect("the re-read list confirms the removal");
        assert_eq!(applied.dual_connections, Some(true));
        assert_eq!(
            peer_flags(&handle),
            Some(vec![true, false]),
            "the fresh list publishes the remaining peers in device order"
        );
        assert_eq!(
            count(&frames, &forget_frame()),
            1,
            "the legacy `0B 83` frame carries the synthetic address of the second peer"
        );
        assert_eq!(
            commands(&frames),
            vec![
                IDENTITY_COMMAND,
                STATE_COMMAND,
                DUAL_CONNECTIONS_PEERS_COMMAND,
                DUAL_CONNECTIONS_FORGET_COMMAND,
                DUAL_CONNECTIONS_PEERS_COMMAND,
            ],
            "the device response is followed by an independent list read"
        );
        // The published list keeps no address or name of the fixed pages.
        let rendered = format!("{:?}", handle.dual_connections_peers());
        for address in PEER_MAC_ADDRESSES {
            assert!(
                !rendered
                    .to_ascii_lowercase()
                    .contains(&hex_identifier(&address)),
                "published peer list kept its address"
            );
        }
        for name in PEER_NAMES {
            assert!(
                !rendered.contains(name),
                "published peer list kept its name"
            );
        }
        handle.close().await.expect("close virtual link");
    }

    #[tokio::test(start_paused = true)]
    async fn forget_is_confirmed_when_the_device_acknowledgement_is_missing() {
        let initial = state_body(A3005_STATE).to_vec();
        let replay = Replay(VecDeque::from([
            (request(IDENTITY_COMMAND, &[]), None),
            (request(STATE_COMMAND, &[]), Some(inbound(&initial))),
            (
                request(DUAL_CONNECTIONS_PEERS_COMMAND, &[]),
                Some(peer_pages()),
            ),
            // The device never answers the forget command.
            (forget_frame(), None),
            (
                request(DUAL_CONNECTIONS_PEERS_COMMAND, &[]),
                Some(after_forget_page()),
            ),
        ]));
        let (handle, frames) = start(replay);
        ready(&handle).await;
        let second = peer_id(&handle, 1);

        let applied = wait(
            handle
                .dispatch(SessionCommand::ForgetPeer { id: second })
                .expect("queue the forget"),
        )
        .await
        .expect("a missing acknowledgement is replaced by the independent list read");
        assert_eq!(applied.dual_connections, Some(true));
        assert_eq!(peer_flags(&handle), Some(vec![true, false]));
        assert_eq!(count(&frames, &forget_frame()), 1);
        handle.close().await.expect("close virtual link");
    }

    #[tokio::test(start_paused = true)]
    async fn forget_reports_a_mismatch_when_the_peer_is_still_listed() {
        let initial = state_body(A3005_STATE).to_vec();
        let replay = Replay(VecDeque::from([
            (request(IDENTITY_COMMAND, &[]), None),
            (request(STATE_COMMAND, &[]), Some(inbound(&initial))),
            (
                request(DUAL_CONNECTIONS_PEERS_COMMAND, &[]),
                Some(peer_pages()),
            ),
            (forget_frame(), Some(forget_ack())),
            // The re-read still carries every fixed peer.
            (
                request(DUAL_CONNECTIONS_PEERS_COMMAND, &[]),
                Some(peer_pages()),
            ),
        ]));
        let (handle, _) = start(replay);
        ready(&handle).await;
        let second = peer_id(&handle, 1);

        assert_eq!(
            wait(
                handle
                    .dispatch(SessionCommand::ForgetPeer { id: second })
                    .expect("queue the forget"),
            )
            .await,
            Err(CommandError::PeerListMismatch {
                position: 1,
                expected: 2,
                observed: 3,
            }),
            "a list that still holds the peer does not confirm the removal"
        );
        assert_eq!(
            peer_flags(&handle),
            Some(vec![true, false, false]),
            "the device's re-read list stays the source of truth"
        );
        handle.close().await.expect("close virtual link");
    }

    #[tokio::test(start_paused = true)]
    async fn forget_reports_a_mismatch_when_a_different_peer_is_listed() {
        // Removing position one and then reading a list that only holds the
        // first and the forgotten peer must not confirm: both published flags
        // are `true, false`, so only the retained identifiers distinguish them.
        let initial = state_body(A3005_STATE).to_vec();
        let mut wrong_body = vec![1, 1];
        wrong_body.extend_from_slice(&A3005_PEERS_PAGE_1[11..A3005_PEERS_PAGE_1.len() - 1]);
        let replay = Replay(VecDeque::from([
            (request(IDENTITY_COMMAND, &[]), None),
            (request(STATE_COMMAND, &[]), Some(inbound(&initial))),
            (
                request(DUAL_CONNECTIONS_PEERS_COMMAND, &[]),
                Some(peer_pages()),
            ),
            (forget_frame(), Some(forget_ack())),
            (
                request(DUAL_CONNECTIONS_PEERS_COMMAND, &[]),
                Some(inbound_command(DUAL_CONNECTIONS_PEERS_COMMAND, &wrong_body)),
            ),
        ]));
        let (handle, _) = start(replay);
        ready(&handle).await;
        let second = peer_id(&handle, 1);

        assert_eq!(
            wait(
                handle
                    .dispatch(SessionCommand::ForgetPeer { id: second })
                    .expect("queue the forget"),
            )
            .await,
            Err(CommandError::PeerListMismatch {
                position: 1,
                expected: 2,
                observed: 2,
            }),
            "a list with the same flags but a different peer does not confirm the removal"
        );
        assert_eq!(
            peer_flags(&handle),
            Some(vec![true, false]),
            "the device's re-read list is published without confirming the request"
        );
        handle.close().await.expect("close virtual link");
    }

    #[tokio::test(start_paused = true)]
    async fn forget_is_unconfirmed_when_the_list_cannot_be_re_read() {
        let initial = state_body(A3005_STATE).to_vec();
        let replay = Replay(VecDeque::from([
            (request(IDENTITY_COMMAND, &[]), None),
            (request(STATE_COMMAND, &[]), Some(inbound(&initial))),
            (
                request(DUAL_CONNECTIONS_PEERS_COMMAND, &[]),
                Some(peer_pages()),
            ),
            (forget_frame(), Some(forget_ack())),
            // The first of two pages arrives, the second never does.
            (
                request(DUAL_CONNECTIONS_PEERS_COMMAND, &[]),
                Some(Bytes::from_static(A3005_PEERS_PAGE_1)),
            ),
        ]));
        let (handle, _) = start(replay);
        ready(&handle).await;
        let second = peer_id(&handle, 1);

        assert_eq!(
            wait(
                handle
                    .dispatch(SessionCommand::ForgetPeer { id: second })
                    .expect("queue the forget"),
            )
            .await,
            Err(CommandError::Unconfirmed(SessionError::Timeout(
                IoStage::Receive
            ))),
            "an incomplete re-read leaves the action unconfirmed"
        );
        assert_eq!(
            handle.dual_connections_peers(),
            None,
            "an incomplete re-read publishes no list"
        );
        handle.close().await.expect("close virtual link");
    }

    #[tokio::test(start_paused = true)]
    async fn peer_actions_are_rejected_before_transmission_without_a_confirmed_list() {
        let mut initial = state_body(A3005_STATE).to_vec();
        initial[A3005_DUAL_CONNECTIONS] = 0;
        let replay = Replay(VecDeque::from([
            (request(IDENTITY_COMMAND, &[]), None),
            (request(STATE_COMMAND, &[]), Some(inbound(&initial))),
        ]));
        let (handle, frames) = start(replay);
        ready(&handle).await;

        // Every peer action addresses an identity of a published list, and a
        // state that does not enable multipoint never publishes one.
        for command in [
            SessionCommand::ForgetPeer {
                id: unlisted_peer_id(),
            },
            SessionCommand::ConnectPeer {
                id: unlisted_peer_id(),
            },
            SessionCommand::DisconnectPeer {
                id: unlisted_peer_id(),
            },
        ] {
            assert_eq!(
                handle.dispatch(command).err(),
                Some(DispatchError::PeerListUnavailable),
                "a peer action needs a confirmed list"
            );
        }
        assert!(
            !commands(&frames)
                .iter()
                .any(|command| matches!(command, [0x0b, 0x81..=0x83])),
            "a rejected peer action sends no frame"
        );
        handle.close().await.expect("close virtual link");
    }

    #[tokio::test(start_paused = true)]
    async fn peer_actions_with_an_unlisted_identity_are_rejected_before_transmission() {
        assert_eq!(DUAL_CONNECTIONS_DISCONNECT_COMMAND, [0x0b, 0x81]);
        assert_eq!(DUAL_CONNECTIONS_CONNECT_COMMAND, [0x0b, 0x82]);
        let initial = state_body(A3005_STATE).to_vec();
        let replay = Replay(VecDeque::from([
            (request(IDENTITY_COMMAND, &[]), None),
            (request(STATE_COMMAND, &[]), Some(inbound(&initial))),
            (
                request(DUAL_CONNECTIONS_PEERS_COMMAND, &[]),
                Some(peer_pages()),
            ),
        ]));
        let (handle, frames) = start(replay);
        ready(&handle).await;

        // The contract addresses a peer by its opaque identity, so an identity
        // outside the confirmed list is rejected before any frame.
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
                "the identity must name an entry of the confirmed list"
            );
        }
        assert!(
            !commands(&frames)
                .iter()
                .any(|command| matches!(command, [0x0b, 0x81..=0x83])),
            "neither peer action reaches the transport"
        );
        handle.close().await.expect("close virtual link");
    }

    #[tokio::test(start_paused = true)]
    async fn a_forget_with_an_unlisted_peer_id_is_rejected() {
        let initial = state_body(A3005_STATE).to_vec();
        let replay = Replay(VecDeque::from([
            (request(IDENTITY_COMMAND, &[]), None),
            (request(STATE_COMMAND, &[]), Some(inbound(&initial))),
            (
                request(DUAL_CONNECTIONS_PEERS_COMMAND, &[]),
                Some(peer_pages()),
            ),
        ]));
        let (handle, frames) = start(replay);
        ready(&handle).await;
        let unlisted = unlisted_peer_id();
        assert_eq!(
            handle
                .dispatch(SessionCommand::ForgetPeer { id: unlisted })
                .err(),
            Some(DispatchError::PeerNotFound),
            "the identity must name an entry of the confirmed list"
        );
        assert_eq!(
            count(&frames, &forget_frame()),
            0,
            "a rejected identity sends no forget frame"
        );
        handle.close().await.expect("close virtual link");
    }

    #[tokio::test(start_paused = true)]
    async fn exports_the_a3005_forget_frame_with_a_masked_peer_address() {
        let directory = tempfile::tempdir().expect("local export directory");
        let path = directory.path().join("a3005-forget.zip");
        let initial = state_body(A3005_STATE).to_vec();
        let replay = Replay(VecDeque::from([
            (request(IDENTITY_COMMAND, &[]), None),
            (request(STATE_COMMAND, &[]), Some(inbound(&initial))),
            (
                request(DUAL_CONNECTIONS_PEERS_COMMAND, &[]),
                Some(peer_pages()),
            ),
            (forget_frame(), Some(forget_ack())),
            (
                request(DUAL_CONNECTIONS_PEERS_COMMAND, &[]),
                Some(after_forget_page()),
            ),
        ]));
        let (handle, _) = start(replay);
        handle.set_frame_capture_enabled(true);
        ready(&handle).await;
        let second = peer_id(&handle, 1);
        wait(
            handle
                .dispatch(SessionCommand::ForgetPeer { id: second })
                .expect("queue the forget"),
        )
        .await
        .expect("confirm the forget");
        handle.set_frame_capture_enabled(false);
        handle.close().await.expect("close virtual link");
        handle
            .export_diagnostics(&path)
            .await
            .expect("export the captured forget frame");

        let archive = fs::read(&path).expect("read generated archive");
        let records = capture_records(&archive);
        let outbound = records
            .iter()
            .find(|record| {
                record.contains("\"direction\":\"outbound\"")
                    && record.contains("\"command\":[11,131]")
            })
            .expect("captured forget request");
        assert!(
            outbound.contains("\"outcome\":\"sanitized\""),
            "the forget frame is sanitized: {outbound}"
        );
        assert!(
            outbound.contains("08ee0000000b83100000000000000094"),
            "the six address bytes of the forget body are cleared: {outbound}"
        );
        for address in PEER_MAC_ADDRESSES {
            assert_identifier_absent(&archive, &address);
        }
        for name in PEER_NAMES {
            assert_identifier_absent(&archive, name.as_bytes());
        }
    }

    #[tokio::test(start_paused = true)]
    async fn exports_the_a3005_peer_pages_as_metadata_without_identifiers() {
        let directory = tempfile::tempdir().expect("local export directory");
        let path = directory.path().join("a3005-peers.zip");
        let initial = state_body(A3005_STATE).to_vec();
        let replay = Replay(VecDeque::from([
            (request(IDENTITY_COMMAND, &[]), None),
            (request(STATE_COMMAND, &[]), Some(inbound(&initial))),
            (
                request(DUAL_CONNECTIONS_PEERS_COMMAND, &[]),
                Some(peer_pages()),
            ),
        ]));
        let (handle, _) = start(replay);
        handle.set_frame_capture_enabled(true);
        let view = handle.confirmed_view().await.expect("confirmed state");
        let peers = handle
            .dual_connections_peers()
            .expect("the peer list was read");
        handle.set_frame_capture_enabled(false);
        handle.close().await.expect("close virtual link");
        handle
            .export_diagnostics(&path)
            .await
            .expect("export the captured peer pages");

        let archive = fs::read(&path).expect("read generated archive");
        let records = capture_records(&archive);
        let inbound_pages: Vec<&String> = records
            .iter()
            .filter(|record| {
                record.contains("\"direction\":\"inbound\"")
                    && record.contains("\"command\":[11,1]")
            })
            .collect();
        assert_eq!(inbound_pages.len(), 2, "both fixed pages were captured");
        for page in inbound_pages {
            assert!(
                page.contains("\"outcome\":\"metadata_only\""),
                "peer page keeps metadata only: {page}"
            );
            assert!(
                !page.contains("\"frame_hex\""),
                "peer page body was serialized: {page}"
            );
        }
        let outbound_request = records
            .iter()
            .find(|record| {
                record.contains("\"direction\":\"outbound\"")
                    && record.contains("\"command\":[11,1]")
            })
            .expect("captured peer-list request");
        assert!(outbound_request.contains("\"outcome\":\"sanitized\""));

        for address in PEER_MAC_ADDRESSES {
            assert_identifier_absent(&archive, &address);
        }
        for name in PEER_NAMES {
            assert_identifier_absent(&archive, name.as_bytes());
        }
        let rendered = format!("{view:?}{peers:?}");
        for address in PEER_MAC_ADDRESSES {
            assert!(
                !rendered
                    .to_ascii_lowercase()
                    .contains(&hex_identifier(&address)),
                "published state or peer list kept a peer address"
            );
        }
        for name in PEER_NAMES {
            assert!(
                !rendered.contains(name),
                "published state or peer list kept a peer name"
            );
        }
    }

    #[tokio::test(start_paused = true)]
    async fn confirms_a3033_wearing_detection_and_the_eight_band_curve() {
        let initial = state_body(A3033_STATE).to_vec();
        let wearing_off = state_with(&initial, 33, &[0]);
        let eight_band = state_with_eight_band_curve(&initial);
        let replay = Replay(VecDeque::from([
            (request(IDENTITY_COMMAND, &[]), None),
            (request(STATE_COMMAND, &[]), Some(inbound(&initial))),
            (request(STATE_COMMAND, &[]), Some(inbound(&initial))),
            (request(WEARING_DETECTION_COMMAND, &[0]), None),
            (request(STATE_COMMAND, &[]), Some(inbound(&wearing_off))),
            (request(STATE_COMMAND, &[]), Some(inbound(&wearing_off))),
            (request(WEARING_DETECTION_COMMAND, &[1]), None),
            (request(STATE_COMMAND, &[]), Some(inbound(&initial))),
            (request(STATE_COMMAND, &[]), Some(inbound(&initial))),
            (
                request(EIGHT_BAND_EQUALIZER_COMMAND, &EIGHT_BAND_WRITE_BODY),
                None,
            ),
            (request(STATE_COMMAND, &[]), Some(inbound(&eight_band))),
        ]));
        let handle = SessionRunner::start(replay, target());
        let initial_state = ready(&handle).await;
        assert_eq!(initial_state.wearing_detection, Some(true));

        let disabled = wait(
            handle
                .dispatch(SessionCommand::SetWearingDetection(false))
                .expect("queue wearing detection off"),
        )
        .await
        .expect("confirm wearing detection off");
        assert_eq!(disabled.wearing_detection, Some(false));

        let enabled = wait(
            handle
                .dispatch(SessionCommand::SetWearingDetection(true))
                .expect("queue wearing detection on"),
        )
        .await
        .expect("confirm wearing detection on");
        assert_eq!(enabled.wearing_detection, Some(true));

        let applied = wait(
            handle
                .dispatch(SessionCommand::ApplyQuickPreset(QuickPresetValues {
                    equalizer: Some(EIGHT_BAND_CURVE),
                    ..Default::default()
                }))
                .expect("queue the curve"),
        )
        .await
        .expect("confirm the curve");
        assert_eq!(applied.equalizer, Some(EIGHT_BAND_CURVE));
        handle.close().await.expect("close virtual link");
    }

    #[tokio::test(start_paused = true)]
    async fn rejects_writes_that_the_model_does_not_support_before_transmission() {
        let replay = Replay(VecDeque::from([
            (request(IDENTITY_COMMAND, &[]), None),
            (
                request(STATE_COMMAND, &[]),
                Some(inbound(state_body(A3005_STATE))),
            ),
            (
                request(DUAL_CONNECTIONS_PEERS_COMMAND, &[]),
                Some(inbound_command(DUAL_CONNECTIONS_PEERS_COMMAND, &[1, 1])),
            ),
        ]));
        let handle = SessionRunner::start(replay, target());
        ready(&handle).await;
        for (command, expected) in [
            (
                SessionCommand::SetAmbientSoundMode(SoundMode::Normal),
                ModelError::InvalidSoundModeWrite,
            ),
            (
                SessionCommand::SetWearingDetection(false),
                ModelError::InvalidWearingDetectionWrite,
            ),
        ] {
            assert_eq!(
                wait(handle.dispatch(command).expect("queue the typed rejection")).await,
                Err(CommandError::Model(expected))
            );
        }
        handle.close().await.expect("close virtual link");

        let replay = Replay(VecDeque::from([
            (request(IDENTITY_COMMAND, &[]), None),
            (
                request(STATE_COMMAND, &[]),
                Some(inbound(state_body(A3004_STATE))),
            ),
        ]));
        let handle = SessionRunner::start(replay, target());
        ready(&handle).await;
        for (command, expected) in [
            (
                SessionCommand::SetAutoPowerOff(AutoPowerOffSetting::Disabled),
                ModelError::InvalidAutoPowerOffWrite,
            ),
            (
                SessionCommand::SetDualConnections(false),
                ModelError::InvalidDualConnectionsWrite,
            ),
        ] {
            assert_eq!(
                wait(handle.dispatch(command).expect("queue the typed rejection")).await,
                Err(CommandError::Model(expected))
            );
        }
        handle.close().await.expect("close virtual link");

        let replay = Replay(VecDeque::from([
            (request(IDENTITY_COMMAND, &[]), None),
            (
                request(STATE_COMMAND, &[]),
                Some(inbound(state_body(A3033_STATE))),
            ),
        ]));
        let handle = SessionRunner::start(replay, target());
        ready(&handle).await;
        assert_eq!(
            wait(
                handle
                    .dispatch(SessionCommand::SetDualConnections(false))
                    .expect("queue the typed rejection")
            )
            .await,
            Err(CommandError::Model(ModelError::InvalidDualConnectionsWrite))
        );
        handle.close().await.expect("close virtual link");
    }

    #[tokio::test(start_paused = true)]
    async fn an_unchanged_flag_does_not_confirm_the_a3005_dual_connections_write() {
        let (handle, frames) = start(StaticState {
            body: state_body(A3005_STATE).to_vec(),
            ack_command: DUAL_CONNECTIONS_COMMAND,
        });
        ready(&handle).await;
        let result = wait(
            handle
                .dispatch(SessionCommand::SetDualConnections(false))
                .expect("queue dual connections off"),
        )
        .await;
        assert_eq!(
            result,
            Err(CommandError::DualConnectionsMismatch {
                requested: false,
                observed: Some(true),
            })
        );
        assert_eq!(
            count(&frames, &request(DUAL_CONNECTIONS_COMMAND, &[0])),
            1,
            "the disable write was attempted once"
        );
        handle.close().await.expect("close virtual link");
    }

    #[tokio::test(start_paused = true)]
    async fn an_unchanged_flag_does_not_confirm_the_a3033_wearing_detection_write() {
        let (handle, frames) = start(StaticState {
            body: state_body(A3033_STATE).to_vec(),
            ack_command: WEARING_DETECTION_COMMAND,
        });
        ready(&handle).await;
        let result = wait(
            handle
                .dispatch(SessionCommand::SetWearingDetection(false))
                .expect("queue wearing detection off"),
        )
        .await;
        assert_eq!(
            result,
            Err(CommandError::WearingDetectionMismatch {
                requested: false,
                observed: Some(true),
            })
        );
        assert_eq!(
            count(&frames, &request(WEARING_DETECTION_COMMAND, &[0])),
            1,
            "the disable write was attempted once"
        );
        handle.close().await.expect("close virtual link");
    }

    #[tokio::test(start_paused = true)]
    async fn a3004_has_no_wearing_detection_or_dual_connections_commands() {
        let (handle, _) = start(VirtualA3004);
        ready(&handle).await;
        for (command, expected) in [
            (
                SessionCommand::SetWearingDetection(false),
                ModelError::InvalidWearingDetectionWrite,
            ),
            (
                SessionCommand::SetDualConnections(false),
                ModelError::InvalidDualConnectionsWrite,
            ),
        ] {
            assert_eq!(
                wait(handle.dispatch(command).expect("queue the typed rejection")).await,
                Err(CommandError::Model(expected))
            );
        }
        handle.close().await.expect("close virtual link");
    }

    /// Mutation of the published reference body, used for the read-back replies.
    fn state_with(body: &[u8], offset: usize, data: &[u8]) -> Vec<u8> {
        let mut state = body.to_vec();
        state[offset..offset + data.len()].copy_from_slice(data);
        state
    }

    fn state_with_ten_band_curve(body: &[u8]) -> Vec<u8> {
        let mut state = body.to_vec();
        state[23..25].copy_from_slice(&DRC_CURVE.preset_id.to_le_bytes());
        state[25..35].copy_from_slice(&DRC_WRITE_BODY[2..12]);
        state
    }

    fn state_with_eight_band_curve(body: &[u8]) -> Vec<u8> {
        let mut state = body.to_vec();
        state[2..4].copy_from_slice(&EIGHT_BAND_CURVE.preset_id.to_le_bytes());
        state[4..12].copy_from_slice(&EIGHT_BAND_WRITE_BODY[2..10]);
        state
    }

    fn state_body(fixture: &[u8]) -> &[u8] {
        assert_eq!(fixture[5..7], STATE_COMMAND);
        &fixture[9..fixture.len() - 1]
    }

    /// Both fixed peer pages as one transport chunk; the decoder splits them.
    fn peer_pages() -> Bytes {
        let mut pages = A3005_PEERS_PAGE_1.to_vec();
        pages.extend_from_slice(A3005_PEERS_PAGE_2);
        Bytes::from(pages)
    }

    /// Both fixed peer pages in reverse page order as one transport chunk.
    fn reversed_peer_pages() -> Bytes {
        let mut pages = A3005_PEERS_PAGE_2.to_vec();
        pages.extend_from_slice(A3005_PEERS_PAGE_1);
        Bytes::from(pages)
    }

    fn target() -> ConnectTarget {
        ConnectTarget {
            service: None,
            mac: RedactedMac::from_octets([0; 6]),
        }
    }

    fn request(command: [u8; 2], body: &[u8]) -> Bytes {
        encode_frame(Direction::Outbound, command, body).expect("outbound frame")
    }

    fn inbound(body: &[u8]) -> Bytes {
        inbound_command(STATE_COMMAND, body)
    }

    fn inbound_command(command: [u8; 2], body: &[u8]) -> Bytes {
        encode_frame(Direction::Inbound, command, body).expect("inbound frame")
    }

    async fn ready(handle: &SessionHandle) -> DeviceState {
        ready_by(handle, Duration::from_secs(3)).await
    }

    /// Waits for the confirmed state with an explicit virtual-time deadline.
    async fn ready_by(handle: &SessionHandle, deadline: Duration) -> DeviceState {
        let view = tokio::time::timeout(deadline, handle.confirmed_view())
            .await
            .expect("sync deadline")
            .expect("confirmed state");
        let ConnectionState::Ready(state) = view.connection else {
            panic!("expected a confirmed state");
        };
        state
    }

    /// Waits for a command and returns the state its outcome confirms.
    async fn wait(pending: PendingCommand) -> Result<DeviceState, CommandError> {
        tokio::time::timeout(Duration::from_secs(10), pending.wait())
            .await
            .expect("command deadline")
            .map(|outcome| match outcome {
                CommandOutcome::Applied(state) | CommandOutcome::Accepted(state) => state,
                other => panic!("expected an applied state write, got {other:?}"),
            })
    }

    fn commands(frames: &Arc<Mutex<Vec<Vec<u8>>>>) -> Vec<[u8; 2]> {
        frames
            .lock()
            .expect("request trace")
            .iter()
            .filter_map(|frame| frame.get(5..7)?.try_into().ok())
            .collect()
    }

    fn count(frames: &Arc<Mutex<Vec<Vec<u8>>>>, expected: &Bytes) -> usize {
        frames
            .lock()
            .expect("request trace")
            .iter()
            .filter(|frame| frame.as_slice() == expected.as_ref())
            .count()
    }

    /// Extracts the compact JSONL records stored in the diagnostic archive.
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

    /// Asserts neither the raw bytes nor their lowercase hex form are in `bytes`.
    fn assert_identifier_absent(bytes: &[u8], identifier: &[u8]) {
        assert!(
            !bytes
                .windows(identifier.len())
                .any(|window| window == identifier),
            "raw peer identifier leaked: {}",
            String::from_utf8_lossy(identifier)
        );
        let hex = hex_identifier(identifier);
        let lower = bytes.to_ascii_lowercase();
        assert!(
            !lower
                .windows(hex.len())
                .any(|window| window.eq_ignore_ascii_case(hex.as_bytes())),
            "hex peer identifier leaked: {hex}"
        );
    }

    fn hex_identifier(identifier: &[u8]) -> String {
        identifier
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect()
    }

    fn start<P: TransportProvider>(provider: P) -> (SessionHandle, Arc<Mutex<Vec<Vec<u8>>>>) {
        let frames = Arc::new(Mutex::new(Vec::new()));
        let handle = SessionRunner::start(
            Recording {
                inner: provider,
                frames: Arc::clone(&frames),
            },
            target(),
        );
        (handle, frames)
    }

    struct Recording<P> {
        inner: P,
        frames: Arc<Mutex<Vec<Vec<u8>>>>,
    }

    #[async_trait]
    impl<P: TransportProvider> TransportProvider for Recording<P> {
        async fn connect(
            &self,
            target: &ConnectTarget,
        ) -> Result<Box<dyn TransportLink>, TransportError> {
            let (tx, rx) = self.inner.connect(target).await?.split();
            Ok(Box::new(RecordingLink {
                tx: RecordingTx {
                    inner: tx,
                    frames: Arc::clone(&self.frames),
                },
                rx,
            }))
        }
    }

    struct RecordingLink {
        tx: RecordingTx,
        rx: Box<dyn LinkRx>,
    }

    impl TransportLink for RecordingLink {
        fn split(self: Box<Self>) -> (Box<dyn LinkTx>, Box<dyn LinkRx>) {
            (Box::new(self.tx), self.rx)
        }
    }

    struct RecordingTx {
        inner: Box<dyn LinkTx>,
        frames: Arc<Mutex<Vec<Vec<u8>>>>,
    }

    #[async_trait]
    impl LinkTx for RecordingTx {
        async fn send(&mut self, request: Bytes) -> Result<(), TransportError> {
            self.frames
                .lock()
                .expect("request trace")
                .push(request.to_vec());
            self.inner.send(request).await
        }

        async fn close(&mut self) {
            self.inner.close().await;
        }
    }

    /// A responder that acknowledges one write command and keeps its initial state.
    struct StaticState {
        body: Vec<u8>,
        ack_command: [u8; 2],
    }

    #[async_trait]
    impl TransportProvider for StaticState {
        async fn connect(
            &self,
            _target: &ConnectTarget,
        ) -> Result<Box<dyn TransportLink>, TransportError> {
            Ok(Box::new(StaticLink {
                decoder: openscl4_protocol::FrameDecoder::default(),
                body: Arc::new(self.body.clone()),
                ack_command: self.ack_command,
            }))
        }
    }

    struct StaticLink {
        decoder: openscl4_protocol::FrameDecoder,
        body: Arc<Vec<u8>>,
        ack_command: [u8; 2],
    }

    impl TransportLink for StaticLink {
        fn split(self: Box<Self>) -> (Box<dyn LinkTx>, Box<dyn LinkRx>) {
            let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
            (
                Box::new(StaticTx {
                    decoder: self.decoder,
                    body: self.body,
                    ack_command: self.ack_command,
                    replies: tx,
                }),
                Box::new(StaticRx(rx)),
            )
        }
    }

    struct StaticTx {
        decoder: openscl4_protocol::FrameDecoder,
        body: Arc<Vec<u8>>,
        ack_command: [u8; 2],
        replies: tokio::sync::mpsc::UnboundedSender<Bytes>,
    }

    #[async_trait]
    impl LinkTx for StaticTx {
        async fn send(&mut self, request: Bytes) -> Result<(), TransportError> {
            self.decoder.push(&request);
            while let Ok(Some(frame)) = self.decoder.next_frame() {
                let body: &[u8] = if frame.command == STATE_COMMAND && frame.body.is_empty() {
                    self.body.as_slice()
                } else if frame.command == DUAL_CONNECTIONS_PEERS_COMMAND && frame.body.is_empty() {
                    // The kept state reports multipoint enabled, so the startup
                    // peer read needs one empty fixed page to complete.
                    &[1, 1]
                } else if frame.command == self.ack_command {
                    &[]
                } else {
                    continue;
                };
                let reply = encode_frame(Direction::Inbound, frame.command, body)
                    .map_err(|_| TransportError::Closed)?;
                self.replies
                    .send(reply)
                    .map_err(|_| TransportError::Closed)?;
            }
            Ok(())
        }

        async fn close(&mut self) {}
    }

    struct StaticRx(tokio::sync::mpsc::UnboundedReceiver<Bytes>);

    #[async_trait]
    impl LinkRx for StaticRx {
        async fn recv(&mut self) -> Result<Bytes, TransportError> {
            self.0.recv().await.ok_or(TransportError::Closed)
        }
    }
}

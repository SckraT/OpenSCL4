#![forbid(unsafe_code)]

#[cfg(test)]
#[path = "support/capture_replay.rs"]
mod capture_replay;

#[cfg(test)]
#[path = "support/fixed_device.rs"]
#[allow(dead_code)]
mod fixed_device;

#[cfg(test)]
#[path = "support/scripted_device.rs"]
mod scripted_device;

#[cfg(test)]
mod tests {
    use std::{
        collections::VecDeque,
        sync::{Arc, Mutex},
        time::Duration,
    };

    use async_trait::async_trait;
    use bytes::Bytes;
    use openscl4_models::{
        BUTTON_ENABLED_COMMAND, Button, ButtonAction, EQUALIZER_WITHOUT_HEAR_ID_COMMAND,
        EqualizerSetting, Gesture, LDAC_COMMAND, ModelError, TOUCH_TONE_COMMAND,
        WEARING_DETECTION_COMMAND,
    };
    use openscl4_protocol::{Direction, FrameDecoder, encode_frame};
    use openscl4_session::{
        CommandError, CommandOutcome, CommandResult, ConnectionState, DeviceState, DispatchError,
        IoStage, ModelDriver, PendingCommand, PresetFieldMismatch, QuickPresetValues,
        ReconnectPolicy, SessionCommand, SessionError, SessionHandle, SessionRunner, SoundMode,
        UnidentifiedReason, UnidentifiedState,
    };
    use openscl4_transport::{
        ConnectTarget, LinkRx, LinkTx, RedactedMac, TransportError, TransportLink,
        TransportProvider,
    };
    use openscl4_transport_mock::{VirtualA3909, VirtualA3926, VirtualA3930, VirtualA3951};

    use super::capture_replay::Replay;
    use super::scripted_device::{Frames, LinkScript, Reply, ScriptedDevice};

    // Reference wire opcodes from the legacy drivers and packet builders.
    const IDENTITY_COMMAND: [u8; 2] = [0x01, 0x05];
    const STATE_COMMAND: [u8; 2] = [0x01, 0x01];
    const LDAC_STATE_COMMAND: [u8; 2] = [0x01, 0x7f];
    const SOUND_MODE_COMMAND: [u8; 2] = [0x06, 0x81];
    const EQUALIZER_COMMAND: [u8; 2] = [0x03, 0x87];
    const BUTTON_CONFIGURATION_COMMAND: [u8; 2] = [0x04, 0x81];
    const BUTTON_RESET_COMMAND: [u8; 2] = [0x04, 0x82];

    const A3909_IDENTITY: &[u8] = include_bytes!("../../../data/a3909-identity.bin");
    const A3909_STATE: &[u8] = include_bytes!("../../../data/a3909-state.bin");
    const A3926_IDENTITY: &[u8] = include_bytes!("../../../data/a3926-identity.bin");
    const A3926_STATE: &[u8] = include_bytes!("../../../data/a3926-state.bin");
    const A3930_IDENTITY: &[u8] = include_bytes!("../../../data/a3930-identity.bin");
    const A3930_STATE: &[u8] = include_bytes!("../../../data/a3930-state.bin");
    const A3930_LDAC: &[u8] = include_bytes!("../../../data/a3930-ldac.bin");
    const A3951_IDENTITY: &[u8] = include_bytes!("../../../data/a3951-identity.bin");
    const A3951_STATE: &[u8] = include_bytes!("../../../data/a3951-state.bin");
    const A3951_LDAC: &[u8] = include_bytes!("../../../data/a3951-ldac.bin");

    /// The legacy signature curve: preset 0 and eight `0x78` band bytes.
    const SIGNATURE_CURVE: EqualizerSetting = EqualizerSetting {
        preset_id: 0,
        volume_adjustments: [0; 10],
    };

    /// Preset 1 (`Acoustic`) of the legacy A3909 preset table, in tenths of a decibel.
    const A3909_ACOUSTIC: EqualizerSetting = EqualizerSetting {
        preset_id: 1,
        volume_adjustments: [40, 10, 20, 20, 40, 40, 40, 20, 0, 0],
    };

    /// The legacy `set_equalizer` body for `A3909_ACOUSTIC`: preset id and the two
    /// eight-band channels in the A3909 whole-decibel scale (`value + 12`).
    const A3909_ACOUSTIC_WRITE: &[u8] = &[
        0x01, 0x00, // preset
        0x10, 0x0d, 0x0e, 0x0e, 0x10, 0x10, 0x10, 0x0e, // first channel
        0x10, 0x0d, 0x0e, 0x0e, 0x10, 0x10, 0x10, 0x0e, // second channel
    ];

    /// The A3909 write command of the legacy `set_equalizer` builder.
    const A3909_EQUALIZER_COMMAND: [u8; 2] = [0x02, 0x81];

    /// Two custom curves share the same preset id reported by the fixture.
    const A3909_CUSTOM_CURVE: EqualizerSetting = EqualizerSetting {
        preset_id: 0xfefe,
        volume_adjustments: [-60, -30, 0, 30, 60, -10, 10, 20, 0, 0],
    };
    const A3909_FLAT_CUSTOM_CURVE: EqualizerSetting = EqualizerSetting {
        preset_id: 0xfefe,
        volume_adjustments: [0; 10],
    };

    // Independent wire bodies from the legacy A3909 whole-dB format. Each
    // channel encodes the eight visible bands with a +12 offset.
    const A3909_CUSTOM_WRITE: &[u8] = &[
        0xfe, 0xfe, 0x06, 0x09, 0x0c, 0x0f, 0x12, 0x0b, 0x0d, 0x0e, 0x06, 0x09, 0x0c, 0x0f, 0x12,
        0x0b, 0x0d, 0x0e,
    ];
    const A3909_FLAT_CUSTOM_WRITE: &[u8] = &[
        0xfe, 0xfe, 0x0c, 0x0c, 0x0c, 0x0c, 0x0c, 0x0c, 0x0c, 0x0c, 0x0c, 0x0c, 0x0c, 0x0c, 0x0c,
        0x0c, 0x0c, 0x0c,
    ];

    /// The legacy `SetEqualizerAndCustomHearId` `03 86` body for the signature
    /// curve when the state reports the absent age range.
    const GOLDEN_NO_HEAR_ID_BODY: [u8; 74] = [
        0x00, 0x00, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78,
        0x78, 0x78, 0x78, 0xff, 0xff, 0x00, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff,
        0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x00, 0x00, 0x00, 0x00, 0x00, 0xff, 0xff, 0xff,
        0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x78, 0x78,
        0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78,
    ];

    /// Legacy `03 87` body for the signature curve on each fixture state.
    const A3926_SIGNATURE_WRITE: &[u8] = &[
        0x00, 0x00, 0x00, 0x00, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78,
        0x78, 0x78, 0x78, 0x78, 0x78, 0x01, 0x02, 0x00, 0x00, 0x3c, 0x78, 0xb4, 0xf0, 0xfe, 0x6c,
        0x84, 0x79, 0x7a, 0x7b, 0x7c, 0x7d, 0x7e, 0x7f, 0x80, 0x00, 0x00, 0x00, 0x00, 0x00, 0xff,
        0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff,
        0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78,
        0x78,
    ];
    const A3930_SIGNATURE_WRITE: &[u8] = &[
        0x00, 0x00, 0x03, 0x00, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78,
        0x78, 0x78, 0x78, 0x78, 0x78, 0x01, 0x02, 0x00, 0x46, 0x50, 0x5a, 0x64, 0x6e, 0x78, 0x82,
        0x8c, 0x96, 0xa0, 0xaa, 0xb4, 0xbe, 0xc8, 0xd2, 0xdc, 0x01, 0x02, 0x03, 0x04, 0x02, 0x14,
        0x28, 0x3c, 0x50, 0x64, 0x78, 0x8c, 0xa0, 0x5a, 0x64, 0x6e, 0x78, 0x82, 0x8c, 0x96, 0xa0,
        0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78,
        0x78,
    ];
    const A3951_SIGNATURE_WRITE: &[u8] = &[
        0x00, 0x00, 0x02, 0x00, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78,
        0x78, 0x78, 0x78, 0x78, 0x78, 0x02, 0x03, 0x00, 0x3c, 0x50, 0x64, 0x78, 0x8c, 0xa0, 0xb4,
        0xc8, 0x6e, 0x78, 0x82, 0x8c, 0x96, 0xa0, 0xaa, 0xb4, 0x01, 0x02, 0x03, 0x04, 0x01, 0x1e,
        0x32, 0x46, 0x5a, 0x6e, 0x82, 0x96, 0xaa, 0x50, 0x5a, 0x64, 0x6e, 0x78, 0x82, 0x8c, 0x96,
        0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78,
        0x78,
    ];

    #[tokio::test(start_paused = true)]
    async fn reads_the_family_snapshots_from_its_separate_reads() {
        let cases = [
            (
                FamilyCase {
                    provider: FamilyProvider::A3909,
                    model: ModelDriver::A3909,
                    commands: vec![[0x01, 0x05], [0x01, 0x01]],
                },
                FamilyExpectation {
                    firmware_left: Some("01.28"),
                    firmware_right: Some("01.28"),
                    left: None,
                    right: Some(100),
                    equalizer: Some(EqualizerSetting {
                        preset_id: 0xfefe,
                        volume_adjustments: [0; 10],
                    }),
                    sound_mode: None,
                    ldac: None,
                    tws_connected: Some(false),
                },
            ),
            (
                FamilyCase {
                    provider: FamilyProvider::A3926,
                    model: ModelDriver::A3926,
                    commands: vec![[0x01, 0x05], [0x01, 0x01]],
                },
                FamilyExpectation {
                    firmware_left: Some("01.60"),
                    firmware_right: Some("01.60"),
                    left: Some(60),
                    right: Some(80),
                    equalizer: Some(EqualizerSetting {
                        preset_id: 0xfefe,
                        volume_adjustments: [-60, -30, 0, 30, 60, -10, 10, 20, 0, 0],
                    }),
                    sound_mode: None,
                    ldac: None,
                    tws_connected: Some(true),
                },
            ),
            (
                FamilyCase {
                    provider: FamilyProvider::A3930,
                    model: ModelDriver::A3930,
                    commands: vec![[0x01, 0x05], [0x01, 0x7f], [0x01, 0x01]],
                },
                FamilyExpectation {
                    firmware_left: Some("01.70"),
                    firmware_right: Some("01.70"),
                    left: Some(80),
                    right: Some(100),
                    equalizer: Some(EqualizerSetting {
                        preset_id: 0xfefe,
                        volume_adjustments: [-120, -90, -60, -30, 0, 30, 60, 90, 0, 0],
                    }),
                    sound_mode: Some(SoundMode::Normal),
                    ldac: Some(false),
                    tws_connected: Some(true),
                },
            ),
            (
                FamilyCase {
                    provider: FamilyProvider::A3951,
                    model: ModelDriver::A3951,
                    commands: vec![[0x01, 0x05], [0x01, 0x7f], [0x01, 0x01]],
                },
                FamilyExpectation {
                    firmware_left: Some("01.80"),
                    firmware_right: Some("01.80"),
                    left: Some(100),
                    right: Some(40),
                    equalizer: Some(EqualizerSetting {
                        preset_id: 0xfefe,
                        volume_adjustments: [-100, -50, 0, 50, 100, -20, 20, 40, 0, 0],
                    }),
                    sound_mode: Some(SoundMode::Normal),
                    ldac: Some(true),
                    tws_connected: Some(true),
                },
            ),
        ];

        for (case, expectation) in cases {
            let (handle, frames) = start(case.provider);
            let state = ready(&handle).await;
            assert_eq!(state.model, case.model);
            assert_eq!(
                state.firmware_left.map(|version| version.to_string()),
                expectation.firmware_left.map(str::to_owned),
                "{:?}",
                case.model
            );
            assert_eq!(
                state.firmware_right.map(|version| version.to_string()),
                expectation.firmware_right.map(str::to_owned),
                "{:?}",
                case.model
            );
            assert_eq!(state.battery.left, expectation.left, "{:?}", case.model);
            assert_eq!(state.battery.right, expectation.right, "{:?}", case.model);
            assert_eq!(state.battery.device, None);
            assert_eq!(state.equalizer, expectation.equalizer, "{:?}", case.model);
            assert_eq!(
                state.equalizer_left, expectation.equalizer,
                "{:?}",
                case.model
            );
            assert_eq!(
                state.equalizer_right, expectation.equalizer,
                "{:?}",
                case.model
            );
            assert_eq!(
                state.tws_connected, expectation.tws_connected,
                "{:?}",
                case.model
            );
            assert_eq!(state.sound_mode, expectation.sound_mode, "{:?}", case.model);
            assert_eq!(state.ldac, expectation.ldac, "{:?}", case.model);
            assert_eq!(state.gaming_mode, None);
            assert_eq!(state.auto_power_off, None);
            handle.close().await.expect("close virtual link");

            let commands: Vec<[u8; 2]> = frames
                .lock()
                .expect("request trace")
                .iter()
                .filter_map(|frame| command(frame))
                .collect();
            assert_eq!(commands, case.commands, "{:?}", case.model);
        }
    }

    #[tokio::test(start_paused = true)]
    async fn confirms_the_ambient_mode_cycle_from_read_back_replies() {
        // A3930: Normal -> Transparency -> Normal.
        let initial = body(A3930_STATE, STATE_COMMAND);
        let transparent = {
            let mut body = initial.to_vec();
            body[77] = 1;
            Body::into_frame(body)
        };
        let replay = Replay(VecDeque::from([
            (
                request(IDENTITY_COMMAND, &[]),
                Some(inbound_frame(A3930_IDENTITY)),
            ),
            (
                request(LDAC_STATE_COMMAND, &[]),
                Some(inbound_frame(A3930_LDAC)),
            ),
            (
                request(STATE_COMMAND, &[]),
                Some(inbound_frame(A3930_STATE)),
            ),
            (
                request(STATE_COMMAND, &[]),
                Some(inbound_frame(A3930_STATE)),
            ),
            (
                request(SOUND_MODE_COMMAND, &[1, 0, 0, 0]),
                Some(inbound_ack(SOUND_MODE_COMMAND)),
            ),
            (request(STATE_COMMAND, &[]), Some(transparent.clone())),
            (request(STATE_COMMAND, &[]), Some(transparent)),
            (
                request(SOUND_MODE_COMMAND, &[2, 0, 0, 0]),
                Some(inbound_ack(SOUND_MODE_COMMAND)),
            ),
            (
                request(STATE_COMMAND, &[]),
                Some(inbound_frame(A3930_STATE)),
            ),
        ]));
        let handle = SessionRunner::start(replay, target());
        let snapshot = ready(&handle).await;
        assert_eq!(snapshot.sound_mode, Some(SoundMode::Normal));
        assert_eq!(snapshot.ldac, Some(false));
        assert_eq!(
            snapshot.firmware_left.map(|f| f.to_string()),
            Some("01.70".into())
        );

        let CommandOutcome::Applied(changed) = wait(
            handle
                .dispatch(SessionCommand::SetAmbientSoundMode(SoundMode::Transparency))
                .expect("queue transparency"),
        )
        .await
        .expect("confirm transparency") else {
            panic!("expected an applied command outcome");
        };
        assert_eq!(changed.sound_mode, Some(SoundMode::Transparency));
        assert_eq!(changed.firmware_left, snapshot.firmware_left);
        assert_eq!(changed.ldac, snapshot.ldac);

        let CommandOutcome::Applied(restored) = wait(
            handle
                .dispatch(SessionCommand::SetAmbientSoundMode(SoundMode::Normal))
                .expect("queue normal"),
        )
        .await
        .expect("confirm normal") else {
            panic!("expected an applied command outcome");
        };
        assert_eq!(restored.sound_mode, Some(SoundMode::Normal));
        assert_eq!(restored.equalizer, snapshot.equalizer);
        assert_eq!(ready(&handle).await, restored);
        handle.close().await.expect("close virtual link");

        // A3951: Normal -> NoiseCanceling -> Normal, keeping the transparency
        // and custom fields of the fresh state.
        let initial = body(A3951_STATE, STATE_COMMAND);
        let noise_canceling = {
            let mut body = initial.to_vec();
            body[77] = 0;
            Body::into_frame(body)
        };
        let replay = Replay(VecDeque::from([
            (
                request(IDENTITY_COMMAND, &[]),
                Some(inbound_frame(A3951_IDENTITY)),
            ),
            (
                request(LDAC_STATE_COMMAND, &[]),
                Some(inbound_frame(A3951_LDAC)),
            ),
            (
                request(STATE_COMMAND, &[]),
                Some(inbound_frame(A3951_STATE)),
            ),
            (
                request(STATE_COMMAND, &[]),
                Some(inbound_frame(A3951_STATE)),
            ),
            (
                request(SOUND_MODE_COMMAND, &[0, 0, 1, 0]),
                Some(inbound_ack(SOUND_MODE_COMMAND)),
            ),
            (request(STATE_COMMAND, &[]), Some(noise_canceling.clone())),
            (request(STATE_COMMAND, &[]), Some(noise_canceling)),
            (
                request(SOUND_MODE_COMMAND, &[2, 0, 1, 0]),
                Some(inbound_ack(SOUND_MODE_COMMAND)),
            ),
            (
                request(STATE_COMMAND, &[]),
                Some(inbound_frame(A3951_STATE)),
            ),
        ]));
        let handle = SessionRunner::start(replay, target());
        let snapshot = ready(&handle).await;
        assert_eq!(snapshot.sound_mode, Some(SoundMode::Normal));
        assert_eq!(snapshot.ldac, Some(true));

        let CommandOutcome::Applied(changed) = wait(
            handle
                .dispatch(SessionCommand::SetAmbientSoundMode(
                    SoundMode::NoiseCanceling,
                ))
                .expect("queue noise canceling"),
        )
        .await
        .expect("confirm noise canceling") else {
            panic!("expected an applied command outcome");
        };
        assert_eq!(changed.sound_mode, Some(SoundMode::NoiseCanceling));
        assert_eq!(changed.ldac, snapshot.ldac);

        let CommandOutcome::Applied(restored) = wait(
            handle
                .dispatch(SessionCommand::SetAmbientSoundMode(SoundMode::Normal))
                .expect("queue normal"),
        )
        .await
        .expect("confirm normal") else {
            panic!("expected an applied command outcome");
        };
        assert_eq!(restored.sound_mode, Some(SoundMode::Normal));
        assert_eq!(restored.equalizer, snapshot.equalizer);
        handle.close().await.expect("close virtual link");
    }

    #[tokio::test(start_paused = true)]
    async fn confirms_the_family_equalizer_write_from_read_back_replies() {
        struct Case {
            model: ModelDriver,
            identity: &'static [u8],
            state: &'static [u8],
            ldac: Option<&'static [u8]>,
            write: &'static [u8],
        }
        let cases = [
            Case {
                model: ModelDriver::A3926,
                identity: A3926_IDENTITY,
                state: A3926_STATE,
                ldac: None,
                write: A3926_SIGNATURE_WRITE,
            },
            Case {
                model: ModelDriver::A3930,
                identity: A3930_IDENTITY,
                state: A3930_STATE,
                ldac: Some(A3930_LDAC),
                write: A3930_SIGNATURE_WRITE,
            },
            Case {
                model: ModelDriver::A3951,
                identity: A3951_IDENTITY,
                state: A3951_STATE,
                ldac: Some(A3951_LDAC),
                write: A3951_SIGNATURE_WRITE,
            },
        ];

        for case in cases {
            let initial_body = body(case.state, STATE_COMMAND);
            let signature_body = {
                let mut body = initial_body.to_vec();
                body[6..8].copy_from_slice(&[0, 0]);
                body[8..24].fill(0x78);
                body
            };
            let mut exchanges = VecDeque::from([
                (
                    request(IDENTITY_COMMAND, &[]),
                    Some(inbound_frame(case.identity)),
                ),
                (request(STATE_COMMAND, &[]), Some(inbound_frame(case.state))),
                (request(STATE_COMMAND, &[]), Some(inbound_frame(case.state))),
                (
                    request(EQUALIZER_COMMAND, case.write),
                    Some(inbound_ack(EQUALIZER_COMMAND)),
                ),
                (
                    request(STATE_COMMAND, &[]),
                    Some(Body::into_frame(signature_body)),
                ),
            ]);
            if let Some(ldac) = case.ldac {
                exchanges.insert(
                    1,
                    (request(LDAC_STATE_COMMAND, &[]), Some(inbound_frame(ldac))),
                );
            }
            let handle = SessionRunner::start(Replay(exchanges), target());
            let initial = ready(&handle).await;
            assert_eq!(initial.model, case.model);
            assert_ne!(initial.equalizer, Some(SIGNATURE_CURVE));

            let CommandOutcome::Applied(applied) = wait(
                handle
                    .dispatch(SessionCommand::ApplyQuickPreset(QuickPresetValues {
                        equalizer: Some(SIGNATURE_CURVE),
                        ..QuickPresetValues::default()
                    }))
                    .expect("queue the signature curve"),
            )
            .await
            .expect("confirm the signature curve") else {
                panic!("expected an applied command outcome");
            };
            assert_eq!(applied.equalizer, Some(SIGNATURE_CURVE), "{:?}", case.model);
            assert_eq!(
                applied.equalizer_left,
                Some(SIGNATURE_CURVE),
                "{:?} first channel",
                case.model
            );
            assert_eq!(
                applied.equalizer_right,
                Some(SIGNATURE_CURVE),
                "{:?} second channel",
                case.model
            );
            assert_eq!(
                initial.tws_connected,
                Some(true),
                "{:?} admits the write only with both earbuds connected",
                case.model
            );
            assert!(initial.equalizer_write_available(), "{:?}", case.model);
            assert_eq!(applied.firmware_left, initial.firmware_left);
            assert_eq!(applied.ldac, initial.ldac);
            assert_eq!(ready(&handle).await, applied);
            handle.close().await.expect("close virtual link");
        }
    }

    #[tokio::test(start_paused = true)]
    async fn a_disconnected_earbud_rejects_the_family_equalizer_before_transmission() {
        struct Case {
            model: ModelDriver,
            identity: &'static [u8],
            state: &'static [u8],
            ldac: Option<&'static [u8]>,
        }
        let cases = [
            Case {
                model: ModelDriver::A3926,
                identity: A3926_IDENTITY,
                state: A3926_STATE,
                ldac: None,
            },
            Case {
                model: ModelDriver::A3930,
                identity: A3930_IDENTITY,
                state: A3930_STATE,
                ldac: Some(A3930_LDAC),
            },
            Case {
                model: ModelDriver::A3951,
                identity: A3951_IDENTITY,
                state: A3951_STATE,
                ldac: Some(A3951_LDAC),
            },
        ];
        for case in cases {
            let mut exchanges = VecDeque::from([
                (
                    request(IDENTITY_COMMAND, &[]),
                    Some(inbound_frame(case.identity)),
                ),
                (
                    request(STATE_COMMAND, &[]),
                    Some(Body::into_frame(family_state_body(case.state, false))),
                ),
            ]);
            if let Some(ldac) = case.ldac {
                exchanges.insert(
                    1,
                    (request(LDAC_STATE_COMMAND, &[]), Some(inbound_frame(ldac))),
                );
            }
            let (handle, frames) = start(Replay(exchanges));
            let initial = ready(&handle).await;
            assert_eq!(initial.model, case.model);
            assert_eq!(initial.tws_connected, Some(false), "{:?}", case.model);
            assert!(!initial.equalizer_write_available(), "{:?}", case.model);

            let result = handle.dispatch(SessionCommand::ApplyQuickPreset(QuickPresetValues {
                equalizer: Some(SIGNATURE_CURVE),
                ..QuickPresetValues::default()
            }));
            assert_eq!(
                result.err(),
                Some(DispatchError::EqualizerUnavailable),
                "{:?}",
                case.model
            );
            assert_eq!(
                count_command(&frames, EQUALIZER_COMMAND),
                0,
                "{:?} must not carry an equalizer frame",
                case.model
            );
            handle.close().await.expect("close virtual link");
        }
    }

    #[tokio::test(start_paused = true)]
    async fn a_tws_disconnect_after_acceptance_keeps_the_equalizer_write_off_the_wire() {
        let replay = Replay(VecDeque::from([
            (
                request(IDENTITY_COMMAND, &[]),
                Some(inbound_frame(A3926_IDENTITY)),
            ),
            (
                request(STATE_COMMAND, &[]),
                Some(Body::into_frame(family_state_body(A3926_STATE, true))),
            ),
            (
                request(STATE_COMMAND, &[]),
                Some(Body::into_frame(family_state_body(A3926_STATE, false))),
            ),
        ]));
        let (handle, frames) = start(replay);
        let initial = ready(&handle).await;
        assert_eq!(initial.tws_connected, Some(true));

        let pending = handle
            .dispatch(SessionCommand::ApplyQuickPreset(QuickPresetValues {
                equalizer: Some(SIGNATURE_CURVE),
                ..QuickPresetValues::default()
            }))
            .expect("the connected snapshot admits the write");
        let result = wait(pending).await;
        assert_eq!(
            result,
            Err(CommandError::Model(ModelError::EqualizerUnavailable)),
            "the fresh disconnected snapshot must reject the write"
        );
        assert_eq!(
            count_command(&frames, EQUALIZER_COMMAND),
            0,
            "the write must not reach the transport"
        );
        assert_eq!(ready(&handle).await.tws_connected, Some(false));
        handle.close().await.expect("close virtual link");
    }

    #[tokio::test(start_paused = true)]
    async fn a_missing_second_channel_rejects_the_family_equalizer() {
        let mut state = family_state_body(A3926_STATE, true);
        state[16..24].fill(0xff);
        let replay = Replay(VecDeque::from([
            (
                request(IDENTITY_COMMAND, &[]),
                Some(inbound_frame(A3926_IDENTITY)),
            ),
            (request(STATE_COMMAND, &[]), Some(Body::into_frame(state))),
        ]));
        let (handle, frames) = start(replay);
        let initial = ready(&handle).await;
        assert_eq!(initial.equalizer_right, None);
        assert_eq!(
            handle
                .dispatch(SessionCommand::ApplyQuickPreset(QuickPresetValues {
                    equalizer: Some(SIGNATURE_CURVE),
                    ..QuickPresetValues::default()
                }))
                .err(),
            Some(DispatchError::EqualizerUnavailable)
        );
        assert_eq!(count_command(&frames, EQUALIZER_COMMAND), 0);
        handle.close().await.expect("close virtual link");
    }

    #[tokio::test(start_paused = true)]
    async fn a_partial_stereo_read_back_does_not_confirm_the_equalizer_write() {
        // The read-back carries the requested curve on the first channel and the
        // previous curve on the second: that must not be reported as applied.
        let mut partial = body(A3926_STATE, STATE_COMMAND).to_vec();
        partial[6..8].copy_from_slice(&0u16.to_le_bytes());
        partial[8..16].fill(0x78);
        let partial_frame = encode_frame(Direction::Inbound, STATE_COMMAND, &partial)
            .expect("inbound partial state");
        let state: &'static [u8] = Box::leak(partial_frame.to_vec().into_boxed_slice());
        let (handle, frames) = start_static(state, A3926_IDENTITY, EQUALIZER_COMMAND);
        let initial = ready(&handle).await;
        assert_eq!(initial.tws_connected, Some(true));
        assert_eq!(initial.equalizer_left, Some(SIGNATURE_CURVE));
        assert_ne!(initial.equalizer_right, Some(SIGNATURE_CURVE));

        let result = wait(
            handle
                .dispatch(SessionCommand::ApplyQuickPreset(QuickPresetValues {
                    equalizer: Some(SIGNATURE_CURVE),
                    ..QuickPresetValues::default()
                }))
                .expect("queue the signature curve"),
        )
        .await;
        assert!(
            matches!(
                result,
                Err(CommandError::PresetMismatch {
                    field: PresetFieldMismatch::Equalizer {
                        requested: SIGNATURE_CURVE,
                        ..
                    },
                    ..
                })
            ),
            "a first-channel-only match must not confirm the write: {result:?}"
        );
        assert_eq!(
            count_command(&frames, EQUALIZER_COMMAND),
            1,
            "the write reached the device once and was not confirmed"
        );
        let published = ready(&handle).await;
        assert_eq!(published.equalizer_left, Some(SIGNATURE_CURVE));
        assert_ne!(
            published.equalizer_right,
            Some(SIGNATURE_CURVE),
            "the second channel was never confirmed"
        );
        handle.close().await.expect("close virtual link");
    }

    #[tokio::test(start_paused = true)]
    async fn confirms_the_a3909_preset_equalizer_write() {
        let mut applied_body = body(A3909_STATE, STATE_COMMAND).to_vec();
        applied_body[6..8].copy_from_slice(&A3909_ACOUSTIC.preset_id.to_le_bytes());
        let replay = Replay(VecDeque::from([
            (
                request(IDENTITY_COMMAND, &[]),
                Some(inbound_frame(A3909_IDENTITY)),
            ),
            (
                request(STATE_COMMAND, &[]),
                Some(inbound_frame(A3909_STATE)),
            ),
            (
                request(STATE_COMMAND, &[]),
                Some(inbound_frame(A3909_STATE)),
            ),
            (
                request(A3909_EQUALIZER_COMMAND, A3909_ACOUSTIC_WRITE),
                Some(inbound_ack(A3909_EQUALIZER_COMMAND)),
            ),
            (
                request(STATE_COMMAND, &[]),
                Some(Body::into_frame(applied_body)),
            ),
        ]));
        let handle = SessionRunner::start(replay, target());
        let initial = ready(&handle).await;
        assert_eq!(initial.model, ModelDriver::A3909);
        // The captured A3909 state reports one earbud disconnected, but the
        // legacy driver has no TWS gate for this preset equalizer.
        assert_eq!(initial.tws_connected, Some(false));
        assert!(initial.equalizer_write_available());

        let CommandOutcome::Applied(applied) = wait(
            handle
                .dispatch(SessionCommand::ApplyQuickPreset(QuickPresetValues {
                    equalizer: Some(A3909_ACOUSTIC),
                    ..QuickPresetValues::default()
                }))
                .expect("queue the A3909 preset"),
        )
        .await
        .expect("confirm the A3909 preset") else {
            panic!("expected an applied command outcome");
        };
        assert_eq!(applied.equalizer, Some(A3909_ACOUSTIC));
        assert_eq!(applied.equalizer_left, Some(A3909_ACOUSTIC));
        assert_eq!(applied.equalizer_right, Some(A3909_ACOUSTIC));
        handle.close().await.expect("close virtual link");
    }

    #[tokio::test(start_paused = true)]
    async fn accepts_two_a3909_custom_curves_without_claiming_band_read_back() {
        let state_read = || {
            (
                request(STATE_COMMAND, &[]),
                Some(inbound_frame(A3909_STATE)),
            )
        };
        let replay = Replay(VecDeque::from([
            (
                request(IDENTITY_COMMAND, &[]),
                Some(inbound_frame(A3909_IDENTITY)),
            ),
            state_read(),
            state_read(),
            (
                request(A3909_EQUALIZER_COMMAND, A3909_CUSTOM_WRITE),
                Some(inbound_ack(A3909_EQUALIZER_COMMAND)),
            ),
            state_read(),
            (
                request(A3909_EQUALIZER_COMMAND, A3909_FLAT_CUSTOM_WRITE),
                Some(inbound_ack(A3909_EQUALIZER_COMMAND)),
            ),
        ]));
        let handle = SessionRunner::start(replay, target());
        let initial = ready(&handle).await;
        assert_eq!(initial.equalizer, Some(A3909_FLAT_CUSTOM_CURVE));

        for setting in [A3909_CUSTOM_CURVE, A3909_FLAT_CUSTOM_CURVE] {
            let pending = handle
                .dispatch(SessionCommand::ApplyQuickPreset(QuickPresetValues {
                    equalizer: Some(setting),
                    ..QuickPresetValues::default()
                }))
                .expect("queue the A3909 custom curve");
            assert_eq!(wait(pending).await, Ok(CommandOutcome::Accepted(initial)));
            assert_eq!(ready(&handle).await, initial);
        }
        handle.close().await.expect("close virtual link");
    }

    #[tokio::test(start_paused = true)]
    async fn a3909_custom_write_requires_a_matching_empty_acknowledgement() {
        for reply in [
            None,
            Some(inbound_ack(BUTTON_CONFIGURATION_COMMAND)),
            Some(inbound_flag(A3909_EQUALIZER_COMMAND, &[1])),
            Some(inbound_frame(A3909_STATE)),
        ] {
            let replay = Replay(VecDeque::from([
                (
                    request(IDENTITY_COMMAND, &[]),
                    Some(inbound_frame(A3909_IDENTITY)),
                ),
                (
                    request(STATE_COMMAND, &[]),
                    Some(inbound_frame(A3909_STATE)),
                ),
                (
                    request(STATE_COMMAND, &[]),
                    Some(inbound_frame(A3909_STATE)),
                ),
                (request(A3909_EQUALIZER_COMMAND, A3909_CUSTOM_WRITE), reply),
            ]));
            let handle = SessionRunner::start(replay, target());
            let initial = ready(&handle).await;
            let pending = handle
                .dispatch(SessionCommand::ApplyQuickPreset(QuickPresetValues {
                    equalizer: Some(A3909_CUSTOM_CURVE),
                    ..QuickPresetValues::default()
                }))
                .expect("queue the A3909 custom curve");

            assert_eq!(
                wait(pending).await,
                Err(CommandError::Unconfirmed(SessionError::Timeout(
                    IoStage::Receive,
                )))
            );
            assert_eq!(ready(&handle).await, initial);
            handle.close().await.expect("close virtual link");
        }
    }

    #[tokio::test(start_paused = true)]
    async fn sends_a_live_a3909_custom_curve_without_publishing_requested_gains() {
        let replay = Replay(VecDeque::from([
            (
                request(IDENTITY_COMMAND, &[]),
                Some(inbound_frame(A3909_IDENTITY)),
            ),
            (
                request(STATE_COMMAND, &[]),
                Some(inbound_frame(A3909_STATE)),
            ),
            (
                request(STATE_COMMAND, &[]),
                Some(inbound_frame(A3909_STATE)),
            ),
            (
                request(A3909_EQUALIZER_COMMAND, A3909_CUSTOM_WRITE),
                Some(inbound_ack(A3909_EQUALIZER_COMMAND)),
            ),
        ]));
        let (handle, frames) = start(replay);
        let initial = ready(&handle).await;
        handle
            .set_eq_live(A3909_CUSTOM_CURVE)
            .expect("publish the A3909 custom curve");
        tokio::time::sleep(Duration::from_secs(1)).await;

        assert_eq!(
            count(
                &frames,
                &request(A3909_EQUALIZER_COMMAND, A3909_CUSTOM_WRITE)
            ),
            1
        );
        assert_eq!(ready(&handle).await, initial);
        handle.close().await.expect("close virtual link");
    }

    #[tokio::test(start_paused = true)]
    async fn an_a3909_custom_curve_eof_after_send_keeps_the_original_disconnected_contract() {
        let state = inbound_frame(A3909_STATE);
        let provider = ScriptedDevice::new(vec![LinkScript::new(
            Some(inbound_frame(A3909_IDENTITY)),
            vec![Reply::now(state.clone()), Reply::now(state)],
            vec![None],
        )]);
        let frames = provider.frames();
        let handle = SessionRunner::start(provider.clone(), target());
        let initial = ready(&handle).await;

        let pending = handle
            .dispatch(quick_equalizer(A3909_CUSTOM_CURVE))
            .expect("queue the A3909 custom curve");
        tokio::time::sleep(Duration::from_millis(100)).await;
        assert_eq!(equalizer_send_count(&frames), 1);
        provider.fail_connection();

        assert_eq!(wait(pending).await, Err(CommandError::Disconnected));
        let view = handle.subscribe();
        let view = view.borrow();
        assert_eq!(
            view.connection,
            ConnectionState::Failed(SessionError::Transport {
                stage: IoStage::Receive,
                error: TransportError::Disconnected,
            })
        );
        assert_eq!(
            view.last_confirmed,
            Some(initial),
            "the sent A3909 custom curve is not published as confirmed by the failed link"
        );
        drop(view);
        tokio::time::sleep(Duration::from_secs(2)).await;
        assert_eq!(
            equalizer_send_count(&frames),
            1,
            "the A3909 custom curve is never replayed automatically after EOF"
        );
        let _ = handle.close().await;
    }

    #[tokio::test(start_paused = true)]
    async fn an_a3909_live_curve_eof_after_send_does_not_publish_or_replay() {
        let state = inbound_frame(A3909_STATE);
        let provider = ScriptedDevice::new(vec![LinkScript::new(
            Some(inbound_frame(A3909_IDENTITY)),
            vec![Reply::now(state.clone()), Reply::now(state)],
            vec![None],
        )]);
        let frames = provider.frames();
        let handle = SessionRunner::start(provider.clone(), target());
        let initial = ready(&handle).await;

        handle
            .set_eq_live(A3909_CUSTOM_CURVE)
            .expect("publish the A3909 live curve");
        tokio::time::sleep(Duration::from_millis(300)).await;
        assert_eq!(equalizer_send_count(&frames), 1);
        provider.fail_connection();

        let mut view = handle.subscribe();
        let failed = tokio::time::timeout(
            Duration::from_secs(2),
            view.wait_for(|view| matches!(view.connection, ConnectionState::Failed(_))),
        )
        .await
        .expect("the EOF is observed")
        .expect("the view is published");
        assert_eq!(
            failed.connection,
            ConnectionState::Failed(SessionError::Transport {
                stage: IoStage::Receive,
                error: TransportError::Disconnected,
            })
        );
        assert_eq!(
            failed.last_confirmed,
            Some(initial),
            "the coalesced live value never becomes a confirmed device state"
        );
        drop(failed);
        drop(view);
        tokio::time::sleep(Duration::from_secs(2)).await;
        assert_eq!(
            equalizer_send_count(&frames),
            1,
            "the live value is not replayed automatically after EOF"
        );
        let _ = handle.close().await;
    }

    /// The empty `02 81` acknowledgement carries no request ID. An
    /// acknowledgement that arrives after the first custom write timed out must
    /// not confirm a later custom curve of the same command.
    #[tokio::test(start_paused = true)]
    async fn a_late_a3909_custom_eq_ack_does_not_confirm_the_next_curve() {
        let state = inbound_frame(A3909_STATE);
        let provider = ScriptedDevice::new(vec![LinkScript::new(
            Some(inbound_frame(A3909_IDENTITY)),
            vec![
                Reply::now(state.clone()),
                Reply::now(state.clone()),
                Reply::now(state),
            ],
            vec![
                Some(Reply::after(
                    Duration::from_millis(1800),
                    inbound_ack(A3909_EQUALIZER_COMMAND),
                )),
                None,
            ],
        )]);
        let frames = provider.frames();
        let handle = SessionRunner::start(provider, target());
        ready(&handle).await;

        assert_eq!(
            wait(
                handle
                    .dispatch(quick_equalizer(A3909_CUSTOM_CURVE))
                    .expect("queue the first curve")
            )
            .await,
            Err(CommandError::Unconfirmed(SessionError::Timeout(
                IoStage::Receive
            )))
        );
        assert_eq!(
            wait(
                handle
                    .dispatch(quick_equalizer(A3909_FLAT_CUSTOM_CURVE))
                    .expect("queue the second curve")
            )
            .await,
            Err(CommandError::AcknowledgementAmbiguous {
                command: A3909_EQUALIZER_COMMAND
            })
        );
        assert_eq!(
            equalizer_send_count(&frames),
            1,
            "the ambiguous write is refused before its frame"
        );
        handle.close().await.expect("close the scripted link");
    }

    /// A factory preset confirmed by read-back after its acknowledgement timed
    /// out still leaves that acknowledgement outstanding; it must not confirm a
    /// later custom curve that uses the same `02 81` command.
    #[tokio::test(start_paused = true)]
    async fn a_late_a3909_preset_ack_does_not_confirm_the_next_custom_curve() {
        let state = inbound_frame(A3909_STATE);
        let preset_state = a3909_state_with_preset(1);
        let provider = ScriptedDevice::new(vec![LinkScript::new(
            Some(inbound_frame(A3909_IDENTITY)),
            vec![
                Reply::now(state.clone()),
                Reply::now(state),
                Reply::now(preset_state.clone()),
                Reply::now(preset_state),
            ],
            vec![
                Some(Reply::after(
                    Duration::from_millis(1800),
                    inbound_ack(A3909_EQUALIZER_COMMAND),
                )),
                None,
            ],
        )]);
        let frames = provider.frames();
        let handle = SessionRunner::start(provider, target());
        ready(&handle).await;

        let preset = wait(
            handle
                .dispatch(quick_equalizer(A3909_ACOUSTIC))
                .expect("queue the factory preset"),
        )
        .await;
        let Ok(CommandOutcome::Applied(preset_state)) = preset else {
            panic!("the preset read-back did not confirm: {preset:?}");
        };
        assert_eq!(preset_state.equalizer, Some(A3909_ACOUSTIC));

        assert_eq!(
            wait(
                handle
                    .dispatch(quick_equalizer(A3909_CUSTOM_CURVE))
                    .expect("queue the custom curve")
            )
            .await,
            Err(CommandError::AcknowledgementAmbiguous {
                command: A3909_EQUALIZER_COMMAND
            })
        );
        assert_eq!(
            equalizer_send_count(&frames),
            1,
            "only the preset frame reached the device"
        );
        handle.close().await.expect("close the scripted link");
    }

    #[tokio::test(start_paused = true)]
    async fn a_late_a3909_eq_ack_preserves_the_next_factory_preset_deadline() {
        let state = inbound_frame(A3909_STATE);
        let provider = ScriptedDevice::new(vec![LinkScript::new(
            Some(inbound_frame(A3909_IDENTITY)),
            vec![
                Reply::now(state.clone()),
                Reply::now(state.clone()),
                Reply::now(state),
                Reply::now(a3909_state_with_preset(1)),
            ],
            vec![
                Some(Reply::after(
                    Duration::from_millis(1800),
                    inbound_ack(A3909_EQUALIZER_COMMAND),
                )),
                None,
            ],
        )]);
        let frames = provider.frames();
        let handle = SessionRunner::start(provider, target());
        ready(&handle).await;

        let custom = handle
            .dispatch(quick_equalizer(A3909_CUSTOM_CURVE))
            .expect("queue the custom curve");
        assert_eq!(
            wait(custom).await,
            Err(CommandError::Unconfirmed(SessionError::Timeout(
                IoStage::Receive,
            )))
        );
        let factory = handle
            .dispatch(quick_equalizer(A3909_ACOUSTIC))
            .expect("queue the factory preset");
        assert!(matches!(
            wait(factory).await,
            Ok(CommandOutcome::Applied(_))
        ));

        let sends = equalizer_sends(&frames);
        assert_eq!(sends.len(), 2);
        assert_eq!(sends[1].1, A3909_ACOUSTIC_WRITE);
        let read_back_at = frames
            .lock()
            .expect("recorded frames")
            .iter()
            .rev()
            .find_map(|(command, _, sent_at)| (*command == STATE_COMMAND).then_some(*sent_at))
            .expect("the factory preset requested a state read-back");
        let elapsed = read_back_at - sends[1].2;
        assert_eq!(
            elapsed,
            Duration::from_millis(1500),
            "read-back must start at the factory preset's ACK deadline"
        );
        handle.close().await.expect("close the scripted link");
    }

    /// The custom-preset selection shares the `02 81` command and is confirmed
    /// by reading the custom preset id. Its own late ACK must not confirm a
    /// later custom curve after the selection timed out waiting for that ACK.
    #[tokio::test(start_paused = true)]
    async fn a_late_a3909_custom_preset_selection_ack_does_not_confirm_the_next_curve() {
        let state = inbound_frame(A3909_STATE);
        let provider = ScriptedDevice::new(vec![LinkScript::new(
            Some(inbound_frame(A3909_IDENTITY)),
            vec![
                Reply::now(state.clone()),
                Reply::now(state.clone()),
                Reply::now(state.clone()),
                Reply::now(state),
            ],
            vec![
                Some(Reply::after(
                    Duration::from_millis(1800),
                    inbound_ack(A3909_EQUALIZER_COMMAND),
                )),
                None,
            ],
        )]);
        let frames = provider.frames();
        let handle = SessionRunner::start(provider, target());
        let initial = ready(&handle).await;

        let selection = wait(
            handle
                .dispatch(SessionCommand::SetA3909CustomPreset(
                    A3909_FLAT_CUSTOM_CURVE,
                ))
                .expect("queue the custom preset selection"),
        )
        .await;
        assert_eq!(
            selection,
            Ok(CommandOutcome::Applied(initial)),
            "the fresh read-back confirms only the custom preset id"
        );
        assert_eq!(
            wait(
                handle
                    .dispatch(quick_equalizer(A3909_CUSTOM_CURVE))
                    .expect("queue the next custom curve")
            )
            .await,
            Err(CommandError::AcknowledgementAmbiguous {
                command: A3909_EQUALIZER_COMMAND
            })
        );
        assert_eq!(
            equalizer_send_count(&frames),
            1,
            "the later custom curve is refused before its frame"
        );
        handle.close().await.expect("close the scripted link");
    }

    /// A new connection cannot receive the acknowledgement of a request sent on
    /// the old one, so a fresh session accepts a custom curve with its own ACK.
    #[tokio::test(start_paused = true)]
    async fn a_new_session_accepts_a_custom_curve_after_an_ambiguous_ack() {
        let state = inbound_frame(A3909_STATE);
        let first = ScriptedDevice::new(vec![LinkScript::new(
            Some(inbound_frame(A3909_IDENTITY)),
            vec![
                Reply::now(state.clone()),
                Reply::now(state.clone()),
                Reply::now(state.clone()),
            ],
            vec![
                Some(Reply::after(
                    Duration::from_millis(1800),
                    inbound_ack(A3909_EQUALIZER_COMMAND),
                )),
                None,
            ],
        )]);
        let first_handle = SessionRunner::start(first, target());
        ready(&first_handle).await;
        assert_eq!(
            wait(
                first_handle
                    .dispatch(quick_equalizer(A3909_CUSTOM_CURVE))
                    .expect("queue the first curve")
            )
            .await,
            Err(CommandError::Unconfirmed(SessionError::Timeout(
                IoStage::Receive
            )))
        );
        let second = ScriptedDevice::new(vec![LinkScript::new(
            Some(inbound_frame(A3909_IDENTITY)),
            vec![Reply::now(state.clone()), Reply::now(state.clone())],
            vec![Some(Reply::now(inbound_ack(A3909_EQUALIZER_COMMAND)))],
        )]);
        let frames = second.frames();
        let handle = SessionRunner::start(second, target());
        let initial = ready(&handle).await;

        assert_eq!(
            wait(
                handle
                    .dispatch(quick_equalizer(A3909_FLAT_CUSTOM_CURVE))
                    .expect("queue the curve on the new session")
            )
            .await,
            Ok(CommandOutcome::Accepted(initial))
        );
        assert_eq!(equalizer_send_count(&frames), 1);
        handle.close().await.expect("close the new session");
        first_handle.close().await.expect("close the old session");
    }

    /// The internal policy reopens the link in the same session; a new
    /// generation clears the ambiguity and its own acknowledgement is accepted.
    #[tokio::test(start_paused = true)]
    async fn an_internal_reconnect_clears_the_a3909_acknowledgement_ambiguity() {
        let state = inbound_frame(A3909_STATE);
        let provider = ScriptedDevice::new(vec![
            LinkScript::new(
                Some(inbound_frame(A3909_IDENTITY)),
                vec![Reply::now(state.clone()), Reply::now(state.clone())],
                vec![Some(Reply::after(
                    Duration::from_millis(1800),
                    inbound_ack(A3909_EQUALIZER_COMMAND),
                ))],
            ),
            LinkScript::new(
                Some(inbound_frame(A3909_IDENTITY)),
                vec![Reply::now(state.clone()), Reply::now(state)],
                vec![Some(Reply::now(inbound_ack(A3909_EQUALIZER_COMMAND)))],
            ),
        ]);
        let frames = provider.frames();
        let handle =
            SessionRunner::start_with_policy(provider.clone(), target(), ReconnectPolicy::Internal);
        let initial = ready(&handle).await;
        let generation = handle.subscribe().borrow().generation;
        assert_eq!(
            wait(
                handle
                    .dispatch(quick_equalizer(A3909_CUSTOM_CURVE))
                    .expect("queue the first curve")
            )
            .await,
            Err(CommandError::Unconfirmed(SessionError::Timeout(
                IoStage::Receive
            )))
        );
        provider.fail_connection();

        let mut view = handle.subscribe();
        tokio::time::timeout(
            Duration::from_secs(5),
            view.wait_for(|view| {
                matches!(view.connection, ConnectionState::Ready(_)) && view.generation > generation
            }),
        )
        .await
        .expect("reconnect deadline")
        .expect("reconnected view");
        assert_eq!(provider.connections(), 2);

        assert_eq!(
            wait(
                handle
                    .dispatch(quick_equalizer(A3909_FLAT_CUSTOM_CURVE))
                    .expect("queue the curve after the reconnect")
            )
            .await,
            Ok(CommandOutcome::Accepted(initial))
        );
        assert_eq!(equalizer_send_count(&frames), 2);
        handle.close().await.expect("close the reconnected session");
    }

    /// A live value queued while the first pre-read is delayed keeps a full
    /// write interval after the first acknowledgement.
    #[tokio::test(start_paused = true)]
    async fn a3909_live_values_keep_the_interval_after_a_delayed_pre_read() {
        for submit_after_ms in [100, 550] {
            assert_live_equalizer_spacing_with_delayed_pre_read(submit_after_ms).await;
        }
    }

    async fn assert_live_equalizer_spacing_with_delayed_pre_read(submit_after_ms: u64) {
        let state = inbound_frame(A3909_STATE);
        let provider = ScriptedDevice::new(vec![LinkScript::new(
            Some(inbound_frame(A3909_IDENTITY)),
            vec![
                Reply::now(state.clone()),
                Reply::after(Duration::from_millis(500), state.clone()),
                Reply::now(state.clone()),
            ],
            vec![
                Some(Reply::now(inbound_ack(A3909_EQUALIZER_COMMAND))),
                Some(Reply::now(inbound_ack(A3909_EQUALIZER_COMMAND))),
            ],
        )]);
        let frames = provider.frames();
        let handle = SessionRunner::start(provider, target());
        ready(&handle).await;

        handle
            .set_eq_live(A3909_CUSTOM_CURVE)
            .expect("publish the first live value");
        tokio::time::sleep(Duration::from_millis(submit_after_ms)).await;
        handle
            .set_eq_live(A3909_FLAT_CUSTOM_CURVE)
            .expect("publish the second live value");
        tokio::time::sleep(Duration::from_millis(2000)).await;

        let sends = equalizer_sends(&frames);
        assert_eq!(sends.len(), 2, "both live values were written");
        assert_eq!(sends[0].1, A3909_CUSTOM_WRITE);
        assert_eq!(sends[1].1, A3909_FLAT_CUSTOM_WRITE);
        let gap = sends[1].2 - sends[0].2;
        assert!(
            gap >= Duration::from_millis(80),
            "live writes keep at least one write interval when the second value arrives at {submit_after_ms}ms, got {gap:?}"
        );
        handle.close().await.expect("close the scripted link");
    }

    #[tokio::test(start_paused = true)]
    async fn ambiguous_a3909_live_acknowledgements_keep_the_preset_queued() {
        let state = inbound_frame(A3909_STATE);
        let provider = ScriptedDevice::new(vec![LinkScript::new(
            Some(inbound_frame(A3909_IDENTITY)),
            vec![
                Reply::now(state.clone()),
                Reply::now(state.clone()),
                Reply::now(state.clone()),
                Reply::now(state),
                Reply::now(a3909_state_with_preset(1)),
            ],
            vec![
                Some(Reply::after(
                    Duration::from_millis(1800),
                    inbound_ack(A3909_EQUALIZER_COMMAND),
                )),
                Some(Reply::after(
                    Duration::from_millis(400),
                    inbound_ack(A3909_EQUALIZER_COMMAND),
                )),
                Some(Reply::now(inbound_ack(A3909_EQUALIZER_COMMAND))),
            ],
        )]);
        let frames = provider.frames();
        let handle = SessionRunner::start(provider, target());
        ready(&handle).await;
        handle
            .set_eq_live(A3909_CUSTOM_CURVE)
            .expect("publish the first live value");
        tokio::time::sleep(Duration::from_millis(100)).await;
        handle
            .set_eq_live(A3909_FLAT_CUSTOM_CURVE)
            .expect("publish the second live value");
        tokio::time::sleep(Duration::from_millis(1650)).await;
        assert_eq!(equalizer_send_count(&frames), 2);

        let pending = handle
            .dispatch(quick_equalizer(A3909_ACOUSTIC))
            .expect("queue a factory preset behind the second live write");
        assert!(matches!(
            wait(pending).await,
            Ok(CommandOutcome::Applied(_))
        ));
        let sends = equalizer_sends(&frames);
        assert_eq!(sends.len(), 3);
        assert_eq!(sends[2].1, A3909_ACOUSTIC_WRITE);
        let gap = sends[2].2 - sends[1].2;
        assert!(
            gap >= Duration::from_millis(1500),
            "the ambiguous reply must leave the live write active until its deadline, got {gap:?}"
        );
        handle.close().await.expect("close the scripted link");
    }

    /// The same interval holds when the first live write's acknowledgement is
    /// lost: the next value waits a full interval after the failed write.
    #[tokio::test(start_paused = true)]
    async fn a3909_live_values_keep_the_interval_after_a_lost_ack() {
        let state = inbound_frame(A3909_STATE);
        let provider = ScriptedDevice::new(vec![LinkScript::new(
            Some(inbound_frame(A3909_IDENTITY)),
            vec![
                Reply::now(state.clone()),
                Reply::after(Duration::from_millis(500), state.clone()),
                Reply::now(state.clone()),
            ],
            vec![None, Some(Reply::now(inbound_ack(A3909_EQUALIZER_COMMAND)))],
        )]);
        let frames = provider.frames();
        let handle = SessionRunner::start(provider, target());
        ready(&handle).await;

        handle
            .set_eq_live(A3909_CUSTOM_CURVE)
            .expect("publish the first live value");
        tokio::time::sleep(Duration::from_millis(100)).await;
        handle
            .set_eq_live(A3909_FLAT_CUSTOM_CURVE)
            .expect("publish the second live value");
        tokio::time::sleep(Duration::from_millis(3500)).await;

        let sends = equalizer_sends(&frames);
        assert_eq!(
            sends.len(),
            2,
            "the queued live value continues after the timeout"
        );
        let gap = sends[1].2 - sends[0].2;
        assert!(
            gap >= Duration::from_millis(1580),
            "the next value waits the timeout and one write interval, got {gap:?}"
        );
        handle.close().await.expect("close the scripted link");
    }

    #[tokio::test(start_paused = true)]
    async fn writes_the_no_hear_id_variant_when_the_state_has_no_hear_id() {
        let mut state = family_state_body(A3926_STATE, true);
        state[6..8].copy_from_slice(&0u16.to_le_bytes());
        state[8..24].fill(0x78);
        state[25] = 0xff;
        let replay = Replay(VecDeque::from([
            (
                request(IDENTITY_COMMAND, &[]),
                Some(inbound_frame(A3926_IDENTITY)),
            ),
            (
                request(STATE_COMMAND, &[]),
                Some(Body::into_frame(state.clone())),
            ),
            (
                request(STATE_COMMAND, &[]),
                Some(Body::into_frame(state.clone())),
            ),
            (
                request(EQUALIZER_WITHOUT_HEAR_ID_COMMAND, &GOLDEN_NO_HEAR_ID_BODY),
                Some(inbound_ack(EQUALIZER_WITHOUT_HEAR_ID_COMMAND)),
            ),
            (request(STATE_COMMAND, &[]), Some(Body::into_frame(state))),
        ]));
        let handle = SessionRunner::start(replay, target());
        ready(&handle).await;
        let CommandOutcome::Applied(applied) = wait(
            handle
                .dispatch(SessionCommand::ApplyQuickPreset(QuickPresetValues {
                    equalizer: Some(SIGNATURE_CURVE),
                    ..QuickPresetValues::default()
                }))
                .expect("queue the signature curve"),
        )
        .await
        .expect("confirm the no-hear-id variant") else {
            panic!("expected an applied command outcome");
        };
        assert_eq!(applied.equalizer_left, Some(SIGNATURE_CURVE));
        assert_eq!(applied.equalizer_right, Some(SIGNATURE_CURVE));
        handle.close().await.expect("close virtual link");
    }

    #[tokio::test(start_paused = true)]
    async fn an_ack_without_a_changed_state_does_not_confirm_the_equalizer_write() {
        let fixture = A3926_STATE;
        let (handle, frames) = start_static(fixture, A3926_IDENTITY, EQUALIZER_COMMAND);
        let initial = ready(&handle).await;
        assert_eq!(
            initial.model,
            ModelDriver::A3926,
            "the static responder serves the A3926 identity"
        );

        let result = wait(
            handle
                .dispatch(SessionCommand::ApplyQuickPreset(QuickPresetValues {
                    equalizer: Some(SIGNATURE_CURVE),
                    ..QuickPresetValues::default()
                }))
                .expect("queue the signature curve"),
        )
        .await;
        assert_eq!(
            result,
            Err(CommandError::PresetMismatch {
                field: openscl4_session::PresetFieldMismatch::Equalizer {
                    requested: SIGNATURE_CURVE,
                    observed: initial.equalizer,
                },
                confirmed: Box::new(initial),
            })
        );
        assert_eq!(
            count(&frames, &request(EQUALIZER_COMMAND, A3926_SIGNATURE_WRITE)),
            1,
            "the write reached the device once and was not confirmed"
        );
        assert_eq!(ready(&handle).await, initial);
        handle.close().await.expect("close virtual link");
    }

    #[tokio::test(start_paused = true)]
    async fn rejects_unavailable_modes_and_equalizers_before_transmission() {
        // The A3930 offers no noise-canceling ambient mode.
        let replay = Replay(VecDeque::from([
            (
                request(IDENTITY_COMMAND, &[]),
                Some(inbound_frame(A3930_IDENTITY)),
            ),
            (
                request(LDAC_STATE_COMMAND, &[]),
                Some(inbound_frame(A3930_LDAC)),
            ),
            (
                request(STATE_COMMAND, &[]),
                Some(inbound_frame(A3930_STATE)),
            ),
        ]));
        let handle = SessionRunner::start(replay, target());
        ready(&handle).await;
        let result = wait(
            handle
                .dispatch(SessionCommand::SetAmbientSoundMode(
                    SoundMode::NoiseCanceling,
                ))
                .expect("queue the rejected mode"),
        )
        .await;
        assert_eq!(
            result,
            Err(CommandError::Model(ModelError::InvalidSoundModeWrite))
        );
        handle.close().await.expect("close virtual link");

        // The A3926 has no sound modes at all.
        let replay = Replay(VecDeque::from([
            (
                request(IDENTITY_COMMAND, &[]),
                Some(inbound_frame(A3926_IDENTITY)),
            ),
            (
                request(STATE_COMMAND, &[]),
                Some(inbound_frame(A3926_STATE)),
            ),
        ]));
        let handle = SessionRunner::start(replay, target());
        ready(&handle).await;
        let result = wait(
            handle
                .dispatch(SessionCommand::SetAmbientSoundMode(SoundMode::Normal))
                .expect("queue the rejected mode"),
        )
        .await;
        assert_eq!(
            result,
            Err(CommandError::Model(ModelError::InvalidSoundModeWrite))
        );
        handle.close().await.expect("close virtual link");

        // The A3909 wire format has whole-decibel steps.
        let mut fractional_curve = A3909_CUSTOM_CURVE;
        fractional_curve.volume_adjustments[0] = 5;
        let replay = Replay(VecDeque::from([
            (
                request(IDENTITY_COMMAND, &[]),
                Some(inbound_frame(A3909_IDENTITY)),
            ),
            (
                request(STATE_COMMAND, &[]),
                Some(inbound_frame(A3909_STATE)),
            ),
        ]));
        let handle = SessionRunner::start(replay, target());
        ready(&handle).await;
        assert_eq!(
            handle.set_eq_live(fractional_curve),
            Err(DispatchError::InvalidEqualizer)
        );
        let result = wait(
            handle
                .dispatch(SessionCommand::ApplyQuickPreset(QuickPresetValues {
                    equalizer: Some(fractional_curve),
                    ..QuickPresetValues::default()
                }))
                .expect("queue the fractional curve"),
        )
        .await;
        assert_eq!(
            result,
            Err(CommandError::Model(ModelError::InvalidEqualizerWrite))
        );
        handle.close().await.expect("close virtual link");
    }

    #[tokio::test(start_paused = true)]
    async fn an_unavailable_identity_leaves_the_family_read_only() {
        // The state reply names no model because the family has no serial in it.
        let replay = Replay(VecDeque::from([
            (request(IDENTITY_COMMAND, &[]), None),
            (
                request(STATE_COMMAND, &[]),
                Some(inbound_frame(A3930_STATE)),
            ),
        ]));
        let handle = SessionRunner::start(replay, target());
        let view = tokio::time::timeout(Duration::from_secs(5), handle.confirmed_view())
            .await
            .expect("identity and state deadline")
            .expect("read-only view");
        assert_eq!(
            view.connection,
            ConnectionState::Unidentified(UnidentifiedState {
                model: None,
                reason: UnidentifiedReason::UnknownIdentity,
            })
        );
        assert_eq!(
            handle
                .dispatch(SessionCommand::SetAmbientSoundMode(SoundMode::Transparency))
                .err(),
            Some(DispatchError::ReadOnly)
        );
        handle.close().await.expect("close the read-only link");
    }

    #[tokio::test(start_paused = true)]
    async fn a_state_outside_the_identified_model_layout_is_read_only() {
        // The identity names A3930, but the state is the 59-byte A3926 layout.
        let replay = Replay(VecDeque::from([
            (
                request(IDENTITY_COMMAND, &[]),
                Some(inbound_frame(A3930_IDENTITY)),
            ),
            (
                request(LDAC_STATE_COMMAND, &[]),
                Some(inbound_frame(A3930_LDAC)),
            ),
            (
                request(STATE_COMMAND, &[]),
                Some(inbound_frame(A3926_STATE)),
            ),
        ]));
        let handle = SessionRunner::start(replay, target());
        let view = tokio::time::timeout(Duration::from_secs(5), handle.confirmed_view())
            .await
            .expect("identity and state deadline")
            .expect("read-only view");
        assert_eq!(
            view.connection,
            ConnectionState::Unidentified(UnidentifiedState {
                model: Some(ModelDriver::A3930),
                reason: UnidentifiedReason::IncompatibleState,
            })
        );
        handle.close().await.expect("close the read-only link");
    }

    struct ButtonCase {
        model: ModelDriver,
        identity: &'static [u8],
        state: &'static [u8],
        ldac: Option<&'static [u8]>,
        button: Button,
        gesture: Gesture,
        action: u8,
        wire: [u8; 3],
        action_offset: usize,
    }

    #[tokio::test(start_paused = true)]
    async fn confirms_a_button_action_from_fixed_family_reference_frames() {
        let cases = [
            ButtonCase {
                model: ModelDriver::A3909,
                identity: A3909_IDENTITY,
                state: A3909_STATE,
                ldac: None,
                button: Button::Left,
                gesture: Gesture::Double,
                action: 2,
                wire: [0, 0, 2],
                action_offset: 31,
            },
            ButtonCase {
                model: ModelDriver::A3926,
                identity: A3926_IDENTITY,
                state: A3926_STATE,
                ldac: None,
                button: Button::Left,
                gesture: Gesture::Double,
                action: 3,
                wire: [0, 0, 3],
                action_offset: 48,
            },
            ButtonCase {
                model: ModelDriver::A3930,
                identity: A3930_IDENTITY,
                state: A3930_STATE,
                ldac: Some(A3930_LDAC),
                button: Button::Right,
                gesture: Gesture::Long,
                action: 6,
                wire: [1, 1, 6],
                action_offset: 72,
            },
            ButtonCase {
                model: ModelDriver::A3951,
                identity: A3951_IDENTITY,
                state: A3951_STATE,
                ldac: Some(A3951_LDAC),
                button: Button::Right,
                gesture: Gesture::Single,
                action: 5,
                wire: [1, 2, 5],
                action_offset: 76,
            },
        ];

        for case in cases {
            let initial = body(case.state, STATE_COMMAND);
            let mut applied_body = initial.clone();
            // The fixture reports action zero on every entry, so the state byte
            // of the written action equals the outgoing action byte.
            applied_body[case.action_offset] = case.wire[2];
            let mut exchanges = VecDeque::from([
                (
                    request(IDENTITY_COMMAND, &[]),
                    Some(inbound_frame(case.identity)),
                ),
                (request(STATE_COMMAND, &[]), Some(Body::into_frame(initial))),
                (
                    request(STATE_COMMAND, &[]),
                    Some(Body::into_frame(body(case.state, STATE_COMMAND))),
                ),
                (
                    request(BUTTON_CONFIGURATION_COMMAND, &case.wire),
                    Some(inbound_ack(BUTTON_CONFIGURATION_COMMAND)),
                ),
                (
                    request(STATE_COMMAND, &[]),
                    Some(Body::into_frame(applied_body)),
                ),
            ]);
            if let Some(ldac) = case.ldac {
                exchanges.insert(
                    1,
                    (request(LDAC_STATE_COMMAND, &[]), Some(inbound_frame(ldac))),
                );
            }
            let (handle, frames) = start(Replay(exchanges));
            let initial_state = ready(&handle).await;
            assert_eq!(initial_state.model, case.model);
            assert!(initial_state.buttons.is_some(), "{:?}", case.model);

            let CommandOutcome::Applied(applied) = wait(
                handle
                    .dispatch(SessionCommand::SetButtonAction {
                        button: case.button,
                        gesture: case.gesture,
                        action: Some(case.action),
                    })
                    .expect("queue the button action"),
            )
            .await
            .expect("confirm the button action") else {
                panic!("expected an applied command outcome");
            };
            let status = applied
                .buttons
                .expect("buttons")
                .status(case.button, case.gesture)
                .expect("button entry");
            assert_eq!(status.action(true), case.action, "{:?}", case.model);
            assert_eq!(
                count(&frames, &request(BUTTON_CONFIGURATION_COMMAND, &case.wire)),
                1,
                "{:?} must send the legacy side, button and action body",
                case.model
            );
            assert_eq!(ready(&handle).await, applied);
            handle.close().await.expect("close virtual link");
        }
    }

    #[tokio::test(start_paused = true)]
    async fn a_button_read_back_confirms_only_the_half_the_write_changed() {
        // The write is built from the connected pair (low half), and the pair
        // separates before the read-back.
        let initial = {
            let mut body = body(A3926_STATE, STATE_COMMAND);
            body[48] = 0x35; // left double: connected 5, disconnected 3
            body
        };
        let split = {
            let mut body = initial.clone();
            body[1] = 0; // the documented TWS connected flag
            body[48] = 0x15; // connected 5, disconnected 1: the requested action
            body
        };
        let states = leak_states(vec![
            leak(initial.clone()),
            leak(initial.clone()),
            leak(split),
        ]);
        let (handle, frames) = start_sequence(states, A3926_IDENTITY, BUTTON_CONFIGURATION_COMMAND);
        ready(&handle).await;
        let result = wait(
            handle
                .dispatch(SessionCommand::SetButtonAction {
                    button: Button::Left,
                    gesture: Gesture::Double,
                    action: Some(1),
                })
                .expect("queue the button action"),
        )
        .await;
        assert_eq!(
            result,
            Err(CommandError::ButtonActionMismatch {
                button: Button::Left,
                gesture: Gesture::Double,
                requested: Some(1),
                observed: Some(5),
            }),
            "the other TWS half already carries the requested action"
        );
        assert_eq!(
            count(
                &frames,
                &request(BUTTON_CONFIGURATION_COMMAND, &[0, 0, 0x31])
            ),
            1
        );
        handle.close().await.expect("close virtual link");

        // The read-back reports a changed TWS status, but the half the write
        // changed still carries the requested action, so the write is applied.
        let changed = {
            let mut body = initial.clone();
            body[1] = 0;
            body[48] = 0x31; // connected 1, disconnected 3
            body
        };
        let states = leak_states(vec![leak(initial.clone()), leak(initial), leak(changed)]);
        let (handle, _frames) =
            start_sequence(states, A3926_IDENTITY, BUTTON_CONFIGURATION_COMMAND);
        ready(&handle).await;
        let CommandOutcome::Applied(applied) = wait(
            handle
                .dispatch(SessionCommand::SetButtonAction {
                    button: Button::Left,
                    gesture: Gesture::Double,
                    action: Some(1),
                })
                .expect("queue the button action"),
        )
        .await
        .expect("the saved half confirms the write") else {
            panic!("expected an applied command outcome");
        };
        assert_eq!(applied.tws_connected, Some(false));
        handle.close().await.expect("close virtual link");
    }

    #[tokio::test(start_paused = true)]
    async fn confirms_the_a3951_touch_tone_and_wearing_detection_flags() {
        // The A3951 registers the touch-tone (`01 83`) and wearing-detection
        // (`01 81`) flag writes; a fresh `01 01` response confirms each from its
        // documented body offset.
        for (command, offset, value, session_command) in [
            (
                TOUCH_TONE_COMMAND,
                83usize,
                1u8,
                SessionCommand::SetTouchTone(true),
            ),
            (
                WEARING_DETECTION_COMMAND,
                82,
                0,
                SessionCommand::SetWearingDetection(false),
            ),
        ] {
            let initial = body(A3951_STATE, STATE_COMMAND);
            let mut applied = initial.clone();
            applied[offset] = value;
            let replay = Replay(VecDeque::from([
                (
                    request(IDENTITY_COMMAND, &[]),
                    Some(inbound_frame(A3951_IDENTITY)),
                ),
                (
                    request(LDAC_STATE_COMMAND, &[]),
                    Some(inbound_frame(A3951_LDAC)),
                ),
                (
                    request(STATE_COMMAND, &[]),
                    Some(Body::into_frame(initial.clone())),
                ),
                (request(STATE_COMMAND, &[]), Some(Body::into_frame(initial))),
                (request(command, &[value]), Some(inbound_ack(command))),
                (request(STATE_COMMAND, &[]), Some(Body::into_frame(applied))),
            ]));
            let (handle, frames) = start(replay);
            ready(&handle).await;
            let CommandOutcome::Applied(state) = wait(
                handle
                    .dispatch(session_command)
                    .expect("queue the flag write"),
            )
            .await
            .expect("the fresh state confirms the flag") else {
                panic!("a flag write is confirmed by a read-back")
            };
            assert_eq!(
                count(&frames, &request(command, &[value])),
                1,
                "the legacy one-byte flag body"
            );
            match command {
                TOUCH_TONE_COMMAND => assert_eq!(state.touch_tone, Some(true)),
                WEARING_DETECTION_COMMAND => {
                    assert_eq!(state.wearing_detection, Some(false));
                }
                _ => unreachable!("only the two flags are exercised"),
            }
            assert_eq!(ready(&handle).await, state);
            handle.close().await.expect("close virtual link");
        }
    }

    #[tokio::test(start_paused = true)]
    async fn confirms_the_a3951_ldac_write_with_the_targeted_read_and_fresh_state() {
        let initial = body(A3951_STATE, STATE_COMMAND);
        let replay = Replay(VecDeque::from([
            (
                request(IDENTITY_COMMAND, &[]),
                Some(inbound_frame(A3951_IDENTITY)),
            ),
            (
                request(LDAC_STATE_COMMAND, &[]),
                Some(inbound_frame(A3951_LDAC)),
            ),
            (
                request(STATE_COMMAND, &[]),
                Some(Body::into_frame(initial.clone())),
            ),
            (
                request(STATE_COMMAND, &[]),
                Some(Body::into_frame(initial.clone())),
            ),
            // The legacy flag write waits for no response.
            (request(LDAC_COMMAND, &[0]), None),
            // The dedicated `01 7F` read confirms the new flag; the fresh
            // `01 01` snapshot then completes the write.
            (
                request(LDAC_STATE_COMMAND, &[]),
                Some(inbound_flag(LDAC_STATE_COMMAND, &[0])),
            ),
            (request(STATE_COMMAND, &[]), Some(Body::into_frame(initial))),
        ]));
        let (handle, frames) = start(replay);
        ready(&handle).await;
        let CommandOutcome::Applied(state) = wait(
            handle
                .dispatch(SessionCommand::SetLdac(false))
                .expect("queue the LDAC flag"),
        )
        .await
        .expect("the targeted read and the fresh state confirm the flag") else {
            panic!("an LDAC write is confirmed by the dedicated read and a read-back")
        };
        assert_eq!(state.ldac, Some(false));
        assert_eq!(count_command(&frames, LDAC_COMMAND), 1);
        assert_eq!(
            count(&frames, &request(LDAC_COMMAND, &[0])),
            1,
            "the one-byte LDAC flag body"
        );
        // The connection's startup read and the confirming read are separate.
        assert_eq!(count_command(&frames, LDAC_STATE_COMMAND), 2);
        handle.close().await.expect("close virtual link");
    }

    #[tokio::test(start_paused = true)]
    async fn the_a3951_refuses_unrecognized_flag_bytes_before_the_frame() {
        for (offset, dispatch, error) in [
            (
                83usize,
                SessionCommand::SetTouchTone(true),
                DispatchError::TouchToneUnavailable,
            ),
            (
                82,
                SessionCommand::SetWearingDetection(true),
                DispatchError::WearingDetectionUnavailable,
            ),
        ] {
            let mut body = body(A3951_STATE, STATE_COMMAND);
            body[offset] = 2;
            let replay = Replay(VecDeque::from([
                (
                    request(IDENTITY_COMMAND, &[]),
                    Some(inbound_frame(A3951_IDENTITY)),
                ),
                (
                    request(LDAC_STATE_COMMAND, &[]),
                    Some(inbound_frame(A3951_LDAC)),
                ),
                (request(STATE_COMMAND, &[]), Some(Body::into_frame(body))),
            ]));
            let (handle, frames) = start(replay);
            ready(&handle).await;
            assert_eq!(
                handle.dispatch(dispatch).err(),
                Some(error),
                "byte at {offset}"
            );
            assert_eq!(count_command(&frames, TOUCH_TONE_COMMAND), 0);
            assert_eq!(count_command(&frames, WEARING_DETECTION_COMMAND), 0);
            handle.close().await.expect("close virtual link");
        }
    }

    #[tokio::test(start_paused = true)]
    async fn the_a3951_ldac_write_is_unavailable_with_one_earbud() {
        // The legacy `01 FF` flag is read-only while the earbuds report that they
        // are not connected to each other, so the command is refused before any
        // frame instead of writing a flag the contract cannot confirm.
        let mut disconnected = body(A3951_STATE, STATE_COMMAND);
        disconnected[1] = 0;
        let replay = Replay(VecDeque::from([
            (
                request(IDENTITY_COMMAND, &[]),
                Some(inbound_frame(A3951_IDENTITY)),
            ),
            (
                request(LDAC_STATE_COMMAND, &[]),
                Some(inbound_frame(A3951_LDAC)),
            ),
            (
                request(STATE_COMMAND, &[]),
                Some(Body::into_frame(disconnected)),
            ),
        ]));
        let (handle, frames) = start(replay);
        ready(&handle).await;
        assert_eq!(
            handle.dispatch(SessionCommand::SetLdac(true)).err(),
            Some(DispatchError::LdacUnavailable)
        );
        assert_eq!(count_command(&frames, LDAC_COMMAND), 0);
        handle.close().await.expect("close virtual link");
    }

    #[tokio::test(start_paused = true)]
    async fn reset_buttons_is_accepted_only_with_the_device_acknowledgement() {
        // The three registrations that add the reset module accept the action
        // only with the matching empty acknowledgement.
        for (model, identity, fixture, ldac) in [
            (ModelDriver::A3926, A3926_IDENTITY, A3926_STATE, None),
            (
                ModelDriver::A3930,
                A3930_IDENTITY,
                A3930_STATE,
                Some(A3930_LDAC),
            ),
            (
                ModelDriver::A3951,
                A3951_IDENTITY,
                A3951_STATE,
                Some(A3951_LDAC),
            ),
        ] {
            let state = body(fixture, STATE_COMMAND);
            let mut exchanges = VecDeque::from([
                (
                    request(IDENTITY_COMMAND, &[]),
                    Some(inbound_frame(identity)),
                ),
                (
                    request(STATE_COMMAND, &[]),
                    Some(Body::into_frame(state.clone())),
                ),
                (
                    request(STATE_COMMAND, &[]),
                    Some(Body::into_frame(state.clone())),
                ),
                (
                    request(BUTTON_RESET_COMMAND, &[]),
                    Some(inbound_ack(BUTTON_RESET_COMMAND)),
                ),
                (request(STATE_COMMAND, &[]), Some(Body::into_frame(state))),
            ]);
            if let Some(ldac) = ldac {
                exchanges.insert(
                    1,
                    (request(LDAC_STATE_COMMAND, &[]), Some(inbound_frame(ldac))),
                );
            }
            let (handle, frames) = start(Replay(exchanges));
            ready(&handle).await;
            let CommandOutcome::Accepted(applied) = wait(
                handle
                    .dispatch(SessionCommand::ResetButtons)
                    .expect("queue the reset"),
            )
            .await
            .expect("the acknowledgement accepts the reset") else {
                panic!("expected an accepted command outcome");
            };
            assert_eq!(applied.model, model);
            assert_eq!(applied.buttons, ready(&handle).await.buttons);
            assert_eq!(
                count(&frames, &request(BUTTON_RESET_COMMAND, &[])),
                1,
                "{model:?} sends the empty reset body"
            );
            handle.close().await.expect("close virtual link");
        }

        // A missed acknowledgement is never turned into success by the state
        // read that follows.
        let state = body(A3926_STATE, STATE_COMMAND);
        let replay = Replay(VecDeque::from([
            (
                request(IDENTITY_COMMAND, &[]),
                Some(inbound_frame(A3926_IDENTITY)),
            ),
            (
                request(STATE_COMMAND, &[]),
                Some(Body::into_frame(state.clone())),
            ),
            (
                request(STATE_COMMAND, &[]),
                Some(Body::into_frame(state.clone())),
            ),
            // A missed acknowledgement is not reconciled with a fallback read.
            (request(BUTTON_RESET_COMMAND, &[]), None),
        ]));
        let handle = SessionRunner::start(replay, target());
        ready(&handle).await;
        let result = wait(
            handle
                .dispatch(SessionCommand::ResetButtons)
                .expect("queue the reset"),
        )
        .await;
        assert_eq!(
            result,
            Err(CommandError::Unconfirmed(SessionError::Timeout(
                IoStage::Receive,
            )))
        );
        handle.close().await.expect("close virtual link");

        // The A3909 registers no reset module.
        let replay = Replay(VecDeque::from([
            (
                request(IDENTITY_COMMAND, &[]),
                Some(inbound_frame(A3909_IDENTITY)),
            ),
            (
                request(STATE_COMMAND, &[]),
                Some(Body::into_frame(body(A3909_STATE, STATE_COMMAND))),
            ),
        ]));
        let (handle, frames) = start(replay);
        ready(&handle).await;
        let result = wait(
            handle
                .dispatch(SessionCommand::ResetButtons)
                .expect("queue the reset"),
        )
        .await;
        assert_eq!(
            result,
            Err(CommandError::Model(ModelError::InvalidButtonReset))
        );
        assert_eq!(count_command(&frames, BUTTON_RESET_COMMAND), 0);
        handle.close().await.expect("close virtual link");
    }

    #[tokio::test(start_paused = true)]
    async fn refuses_unavailable_button_actions_before_the_frame() {
        // An action id outside the legacy table is rejected before a frame.
        let replay = Replay(VecDeque::from([
            (
                request(IDENTITY_COMMAND, &[]),
                Some(inbound_frame(A3926_IDENTITY)),
            ),
            (
                request(STATE_COMMAND, &[]),
                Some(Body::into_frame(body(A3926_STATE, STATE_COMMAND))),
            ),
        ]));
        let (handle, frames) = start(replay);
        ready(&handle).await;
        let result = wait(
            handle
                .dispatch(SessionCommand::SetButtonAction {
                    button: Button::Left,
                    gesture: Gesture::Double,
                    action: Some(7),
                })
                .expect("queue the rejected action"),
        )
        .await;
        assert_eq!(
            result,
            Err(CommandError::Model(ModelError::InvalidButtonWrite))
        );
        assert_eq!(
            count_command(&frames, BUTTON_CONFIGURATION_COMMAND),
            0,
            "no frame may carry a rejected action"
        );
        handle.close().await.expect("close virtual link");

        // A gesture the A3909 registration does not list is rejected as well.
        let replay = Replay(VecDeque::from([
            (
                request(IDENTITY_COMMAND, &[]),
                Some(inbound_frame(A3909_IDENTITY)),
            ),
            (
                request(STATE_COMMAND, &[]),
                Some(Body::into_frame(body(A3909_STATE, STATE_COMMAND))),
            ),
        ]));
        let (handle, frames) = start(replay);
        ready(&handle).await;
        let result = wait(
            handle
                .dispatch(SessionCommand::SetButtonAction {
                    button: Button::Left,
                    gesture: Gesture::Single,
                    action: Some(2),
                })
                .expect("queue the rejected gesture"),
        )
        .await;
        assert_eq!(
            result,
            Err(CommandError::Model(ModelError::InvalidButtonWrite))
        );
        assert_eq!(count_command(&frames, BUTTON_CONFIGURATION_COMMAND), 0);
        handle.close().await.expect("close virtual link");

        // The A3926 has no ambient-sound-mode action.
        let replay = Replay(VecDeque::from([
            (
                request(IDENTITY_COMMAND, &[]),
                Some(inbound_frame(A3930_IDENTITY)),
            ),
            (
                request(LDAC_STATE_COMMAND, &[]),
                Some(inbound_frame(A3930_LDAC)),
            ),
            (
                request(STATE_COMMAND, &[]),
                Some(Body::into_frame(body(A3930_STATE, STATE_COMMAND))),
            ),
        ]));
        let (handle, frames) = start(replay);
        ready(&handle).await;
        let result = wait(
            handle
                .dispatch(SessionCommand::SetButtonAction {
                    button: Button::Left,
                    gesture: Gesture::Double,
                    action: Some(4),
                })
                .expect("queue the rejected action"),
        )
        .await;
        assert_eq!(
            result,
            Err(CommandError::Model(ModelError::InvalidButtonWrite))
        );
        assert_eq!(count_command(&frames, BUTTON_CONFIGURATION_COMMAND), 0);
        handle.close().await.expect("close virtual link");
    }

    #[tokio::test(start_paused = true)]
    async fn enables_a_disabled_family_button_with_the_two_frame_sequence() {
        // The A3926 reports a per-button enabled flag before the action byte.
        // Enabling a disabled button is the legacy `04 81` action frame followed
        // by the `04 83` enabled flag; both frames plus a fresh read-back confirm
        // one session command.
        let mut disabled = body(A3926_STATE, STATE_COMMAND);
        disabled[47] = 0; // left double-press enabled flag
        let mut applied = disabled.clone();
        applied[47] = 1;
        applied[48] = 2; // left double-press connected action
        let replay = Replay(VecDeque::from([
            (
                request(IDENTITY_COMMAND, &[]),
                Some(inbound_frame(A3926_IDENTITY)),
            ),
            (
                request(STATE_COMMAND, &[]),
                Some(Body::into_frame(disabled.clone())),
            ),
            (
                request(STATE_COMMAND, &[]),
                Some(Body::into_frame(disabled.clone())),
            ),
            (
                request(BUTTON_CONFIGURATION_COMMAND, &[0, 0, 2]),
                Some(inbound_ack(BUTTON_CONFIGURATION_COMMAND)),
            ),
            (
                request(BUTTON_ENABLED_COMMAND, &[0, 0, 1]),
                Some(inbound_ack(BUTTON_ENABLED_COMMAND)),
            ),
            (request(STATE_COMMAND, &[]), Some(Body::into_frame(applied))),
        ]));
        let (handle, frames) = start(replay);
        ready(&handle).await;
        let CommandOutcome::Applied(state) = wait(
            handle
                .dispatch(SessionCommand::SetButtonAction {
                    button: Button::Left,
                    gesture: Gesture::Double,
                    action: Some(2),
                })
                .expect("the confirmed snapshot admits the write"),
        )
        .await
        .expect("both frames and the read-back confirm the write") else {
            panic!("a button write is confirmed by a read-back")
        };
        let status = state
            .buttons
            .expect("buttons")
            .status(Button::Left, Gesture::Double)
            .expect("button entry");
        assert_eq!(status.enabled(), Some(true));
        assert_eq!(status.action(true), 2);
        assert_eq!(
            count_command(&frames, BUTTON_CONFIGURATION_COMMAND),
            1,
            "the action frame is sent once"
        );
        assert_eq!(
            count_command(&frames, BUTTON_ENABLED_COMMAND),
            1,
            "the enabled frame follows the action frame"
        );
        assert_eq!(
            count(&frames, &request(BUTTON_ENABLED_COMMAND, &[0, 0, 1])),
            1,
            "the enabled frame carries the legacy side, button id and flag"
        );
        handle.close().await.expect("close virtual link");

        // The A3951 uses the same shared registration; its LDAC read runs before
        // the state read, so the sequence is byte-identical after it.
        let mut disabled = body(A3951_STATE, STATE_COMMAND);
        disabled[65] = 0; // left double-press enabled flag
        let mut applied = disabled.clone();
        applied[65] = 1;
        applied[66] = 2;
        let replay = Replay(VecDeque::from([
            (
                request(IDENTITY_COMMAND, &[]),
                Some(inbound_frame(A3951_IDENTITY)),
            ),
            (
                request(LDAC_STATE_COMMAND, &[]),
                Some(inbound_frame(A3951_LDAC)),
            ),
            (
                request(STATE_COMMAND, &[]),
                Some(Body::into_frame(disabled.clone())),
            ),
            (
                request(STATE_COMMAND, &[]),
                Some(Body::into_frame(disabled)),
            ),
            (
                request(BUTTON_CONFIGURATION_COMMAND, &[0, 0, 2]),
                Some(inbound_ack(BUTTON_CONFIGURATION_COMMAND)),
            ),
            (
                request(BUTTON_ENABLED_COMMAND, &[0, 0, 1]),
                Some(inbound_ack(BUTTON_ENABLED_COMMAND)),
            ),
            (request(STATE_COMMAND, &[]), Some(Body::into_frame(applied))),
        ]));
        let (handle, frames) = start(replay);
        ready(&handle).await;
        let CommandOutcome::Applied(state) = wait(
            handle
                .dispatch(SessionCommand::SetButtonAction {
                    button: Button::Left,
                    gesture: Gesture::Double,
                    action: Some(2),
                })
                .expect("the confirmed snapshot admits the write"),
        )
        .await
        .expect("both frames and the read-back confirm the write") else {
            panic!("a button write is confirmed by a read-back")
        };
        assert_eq!(
            state
                .buttons
                .expect("buttons")
                .status(Button::Left, Gesture::Double)
                .expect("button entry")
                .enabled(),
            Some(true)
        );
        assert_eq!(count_command(&frames, BUTTON_ENABLED_COMMAND), 1);
        handle.close().await.expect("close virtual link");
    }

    #[tokio::test(start_paused = true)]
    async fn an_unconfirmed_enabled_frame_keeps_the_button_write_unconfirmed() {
        // The action frame applies, but the enabled frame is not acknowledged and
        // the read-back still reports the button disabled: the write is refused
        // and no further frame is sent. The fixed device repeats its last state,
        // so the read-back poll under the confirmation deadline is answered.
        let mut disabled = body(A3926_STATE, STATE_COMMAND);
        disabled[47] = 0;
        let mut action_only = disabled.clone();
        action_only[48] = 2;
        let device = super::fixed_device::FixedDevice::new(
            Some(body(A3926_IDENTITY, IDENTITY_COMMAND)),
            vec![disabled.clone(), disabled, action_only],
        )
        .acknowledge(BUTTON_CONFIGURATION_COMMAND);
        let recording = super::fixed_device::Recording::new(device);
        let frames = recording.frames();
        let handle = SessionRunner::start(recording, target());
        ready(&handle).await;
        assert_eq!(
            wait(
                handle
                    .dispatch(SessionCommand::SetButtonAction {
                        button: Button::Left,
                        gesture: Gesture::Double,
                        action: Some(2),
                    })
                    .expect("the confirmed snapshot admits the write"),
            )
            .await,
            Err(CommandError::ButtonActionMismatch {
                button: Button::Left,
                gesture: Gesture::Double,
                requested: Some(2),
                observed: Some(2),
            })
        );
        assert_eq!(count_command(&frames, BUTTON_CONFIGURATION_COMMAND), 1);
        assert_eq!(count_command(&frames, BUTTON_ENABLED_COMMAND), 1);
        handle.close().await.expect("close virtual link");
    }

    #[tokio::test(start_paused = true)]
    async fn a_button_the_state_cannot_confirm_is_rejected_at_dispatch() {
        // An unrecognized enabled byte leaves the button block unavailable.
        let mut unknown_flag = body(A3926_STATE, STATE_COMMAND);
        unknown_flag[47] = 2;
        let states = leak_states(vec![leak(unknown_flag)]);
        let (handle, frames) = start_sequence(states, A3926_IDENTITY, BUTTON_CONFIGURATION_COMMAND);
        ready(&handle).await;
        assert_eq!(
            handle
                .dispatch(SessionCommand::SetButtonAction {
                    button: Button::Left,
                    gesture: Gesture::Double,
                    action: Some(2),
                })
                .err(),
            Some(DispatchError::ButtonsUnavailable)
        );
        assert_eq!(count_command(&frames, BUTTON_CONFIGURATION_COMMAND), 0);
        handle.close().await.expect("close virtual link");

        // An unrecognized TWS status cannot select the packed half.
        let mut unknown_tws = body(A3926_STATE, STATE_COMMAND);
        unknown_tws[1] = 2;
        let states = leak_states(vec![leak(unknown_tws)]);
        let (handle, frames) = start_sequence(states, A3926_IDENTITY, BUTTON_CONFIGURATION_COMMAND);
        ready(&handle).await;
        assert_eq!(
            handle
                .dispatch(SessionCommand::SetButtonAction {
                    button: Button::Left,
                    gesture: Gesture::Double,
                    action: Some(2),
                })
                .err(),
            Some(DispatchError::ButtonsUnavailable)
        );
        assert_eq!(count_command(&frames, BUTTON_CONFIGURATION_COMMAND), 0);
        handle.close().await.expect("close virtual link");

        // The A3909 entries carry one action id, so an unknown TWS status does
        // not make the button unavailable.
        let mut a3909_unknown = body(A3909_STATE, STATE_COMMAND);
        a3909_unknown[1] = 2;
        let mut applied = a3909_unknown.clone();
        applied[31] = 2;
        let states = leak_states(vec![
            leak(a3909_unknown.clone()),
            leak(a3909_unknown),
            leak(applied),
        ]);
        let (handle, frames) = start_sequence(states, A3909_IDENTITY, BUTTON_CONFIGURATION_COMMAND);
        ready(&handle).await;
        let CommandOutcome::Applied(state) = wait(
            handle
                .dispatch(SessionCommand::SetButtonAction {
                    button: Button::Left,
                    gesture: Gesture::Double,
                    action: Some(2),
                })
                .expect("the one-byte entry needs no TWS status"),
        )
        .await
        .expect("confirm the A3909 action") else {
            panic!("expected an applied command outcome");
        };
        assert_eq!(state.tws_connected, None);
        assert_eq!(
            count(&frames, &request(BUTTON_CONFIGURATION_COMMAND, &[0, 0, 2])),
            1
        );
        handle.close().await.expect("close virtual link");
    }

    #[tokio::test(start_paused = true)]
    async fn the_double_press_configuration_is_rejected_on_models_without_that_field() {
        // The per-button family shares the `04 81` write command and its
        // capability, but none of these models reports the single double-press
        // configuration byte: only the A3035/A3040 family does. The command must
        // be rejected by model before it enters the queue, so no state read is
        // sent for it.
        for provider in [
            FamilyProvider::A3909,
            FamilyProvider::A3926,
            FamilyProvider::A3930,
            FamilyProvider::A3951,
        ] {
            let (handle, frames) = start(provider);
            ready(&handle).await;
            let before = frames.lock().expect("request trace").len();
            for command in [
                SessionCommand::SetButtonDoublePress(None),
                SessionCommand::SetButtonDoublePress(Some(ButtonAction::BassUp)),
            ] {
                assert_eq!(
                    handle.dispatch(command).err(),
                    Some(DispatchError::UnsupportedButtonConfiguration),
                    "{provider:?}"
                );
            }
            assert_eq!(
                frames.lock().expect("request trace").len(),
                before,
                "{provider:?}: a rejected double-press command sends no frame"
            );
            handle.close().await.expect("close virtual link");
        }
    }

    struct FamilyCase {
        provider: FamilyProvider,
        model: ModelDriver,
        commands: Vec<[u8; 2]>,
    }

    struct FamilyExpectation {
        firmware_left: Option<&'static str>,
        firmware_right: Option<&'static str>,
        left: Option<u8>,
        right: Option<u8>,
        equalizer: Option<EqualizerSetting>,
        sound_mode: Option<SoundMode>,
        ldac: Option<bool>,
        tws_connected: Option<bool>,
    }

    #[derive(Clone, Copy, Debug)]
    enum FamilyProvider {
        A3909,
        A3926,
        A3930,
        A3951,
    }

    #[async_trait]
    impl TransportProvider for FamilyProvider {
        async fn connect(
            &self,
            target: &ConnectTarget,
        ) -> Result<Box<dyn openscl4_transport::TransportLink>, TransportError> {
            match self {
                Self::A3909 => VirtualA3909.connect(target).await,
                Self::A3926 => VirtualA3926.connect(target).await,
                Self::A3930 => VirtualA3930.connect(target).await,
                Self::A3951 => VirtualA3951.connect(target).await,
            }
        }
    }

    struct Body;

    impl Body {
        fn into_frame(body: Vec<u8>) -> Bytes {
            encode_frame(Direction::Inbound, STATE_COMMAND, &body).expect("inbound state frame")
        }
    }

    fn body(fixture: &[u8], command: [u8; 2]) -> Vec<u8> {
        let mut decoder = FrameDecoder::default();
        decoder.push(fixture);
        let frame = decoder
            .next_frame()
            .expect("valid fixture")
            .expect("complete fixture");
        assert_eq!(frame.command, command);
        assert_eq!(frame.direction, Direction::Inbound);
        frame.body.to_vec()
    }

    /// Returns a family state body with the documented TWS flag at body offset 1.
    ///
    /// The derived family fixtures have no physical capture, so the other TWS
    /// state is expressed by editing that documented offset in the same layout.
    fn family_state_body(fixture: &[u8], connected: bool) -> Vec<u8> {
        let mut body = body(fixture, STATE_COMMAND);
        body[1] = u8::from(connected);
        body
    }

    fn inbound_frame(fixture: &[u8]) -> Bytes {
        let mut decoder = FrameDecoder::default();
        decoder.push(fixture);
        let frame = decoder
            .next_frame()
            .expect("valid fixture")
            .expect("complete fixture");
        encode_frame(frame.direction, frame.command, &frame.body).expect("re-encoded fixture")
    }

    fn request(command: [u8; 2], body: &[u8]) -> Bytes {
        encode_frame(Direction::Outbound, command, body).expect("outbound frame")
    }

    fn inbound_ack(command: [u8; 2]) -> Bytes {
        encode_frame(Direction::Inbound, command, &[]).expect("inbound acknowledgement")
    }

    fn inbound_flag(command: [u8; 2], body: &[u8]) -> Bytes {
        encode_frame(Direction::Inbound, command, body).expect("inbound flag frame")
    }

    /// The measured A3909 state with the factory preset id patched in.
    fn a3909_state_with_preset(preset: u16) -> Bytes {
        let mut decoder = FrameDecoder::default();
        decoder.push(A3909_STATE);
        let frame = decoder
            .next_frame()
            .expect("valid A3909 fixture")
            .expect("complete A3909 fixture");
        let mut body = frame.body.to_vec();
        body[6..8].copy_from_slice(&preset.to_le_bytes());
        encode_frame(Direction::Inbound, STATE_COMMAND, &body).expect("patched A3909 state")
    }

    fn quick_equalizer(setting: EqualizerSetting) -> SessionCommand {
        SessionCommand::ApplyQuickPreset(QuickPresetValues {
            equalizer: Some(setting),
            ..QuickPresetValues::default()
        })
    }

    /// Every equalizer frame the session sent, with its virtual send instant.
    fn equalizer_sends(frames: &Frames) -> Vec<([u8; 2], Vec<u8>, tokio::time::Instant)> {
        frames
            .lock()
            .expect("frames")
            .iter()
            .filter(|(command, _, _)| *command == A3909_EQUALIZER_COMMAND)
            .cloned()
            .collect()
    }

    fn equalizer_send_count(frames: &Frames) -> usize {
        equalizer_sends(frames).len()
    }

    fn target() -> ConnectTarget {
        ConnectTarget {
            service: None,
            mac: RedactedMac::from_octets([0; 6]),
        }
    }

    async fn ready(handle: &SessionHandle) -> DeviceState {
        let view = tokio::time::timeout(Duration::from_secs(5), handle.confirmed_view())
            .await
            .expect("sync deadline")
            .expect("confirmed state");
        let ConnectionState::Ready(state) = view.connection else {
            panic!("expected a confirmed state");
        };
        state
    }

    async fn wait(pending: PendingCommand) -> CommandResult {
        tokio::time::timeout(Duration::from_secs(10), pending.wait())
            .await
            .expect("command deadline")
    }

    fn command(frame: &[u8]) -> Option<[u8; 2]> {
        frame.get(5..7)?.try_into().ok()
    }

    fn count(frames: &Arc<Mutex<Vec<Vec<u8>>>>, expected: &Bytes) -> usize {
        frames
            .lock()
            .expect("request trace")
            .iter()
            .filter(|frame| frame.as_slice() == expected.as_ref())
            .count()
    }

    fn count_command(frames: &Arc<Mutex<Vec<Vec<u8>>>>, expected: [u8; 2]) -> usize {
        frames
            .lock()
            .expect("request trace")
            .iter()
            .filter(|frame| command(frame) == Some(expected))
            .count()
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

    /// Serves one identity, one state, and an empty acknowledgement for the
    /// given write command while recording every outbound frame.
    fn start_static(
        state: &'static [u8],
        identity: &'static [u8],
        acknowledged: [u8; 2],
    ) -> (SessionHandle, Arc<Mutex<Vec<Vec<u8>>>>) {
        let states: &'static [&'static [u8]] = Box::leak(vec![state].into_boxed_slice());
        start_sequence(states, identity, acknowledged)
    }

    /// Serves one identity and the given state replies in order, repeating the
    /// last one, plus an empty acknowledgement for the written command.
    ///
    /// The write tests need the sync and the pre-write state reads to see the
    /// same body and the read-back to see the derived one.
    fn start_sequence(
        states: &'static [&'static [u8]],
        identity: &'static [u8],
        acknowledged: [u8; 2],
    ) -> (SessionHandle, Arc<Mutex<Vec<Vec<u8>>>>) {
        let frames = Arc::new(Mutex::new(Vec::new()));
        let handle = SessionRunner::start(
            Recording {
                inner: StaticDevice {
                    states,
                    identity,
                    acknowledged,
                },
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

    /// Encodes and leaks a test state body so the static responder can serve it.
    fn leak(body: Vec<u8>) -> &'static [u8] {
        let frame =
            encode_frame(Direction::Inbound, STATE_COMMAND, &body).expect("inbound state frame");
        Box::leak(frame.to_vec().into_boxed_slice())
    }

    fn leak_states(states: Vec<&'static [u8]>) -> &'static [&'static [u8]] {
        Box::leak(states.into_boxed_slice())
    }

    struct StaticDevice {
        states: &'static [&'static [u8]],
        identity: &'static [u8],
        acknowledged: [u8; 2],
    }

    #[async_trait]
    impl TransportProvider for StaticDevice {
        async fn connect(
            &self,
            _target: &ConnectTarget,
        ) -> Result<Box<dyn TransportLink>, TransportError> {
            Ok(Box::new(StaticLink {
                decoder: FrameDecoder::default(),
                states: self.states,
                next_state: 0,
                identity: self.identity,
                acknowledged: self.acknowledged,
            }))
        }
    }

    struct StaticLink {
        decoder: FrameDecoder,
        states: &'static [&'static [u8]],
        next_state: usize,
        identity: &'static [u8],
        acknowledged: [u8; 2],
    }

    impl TransportLink for StaticLink {
        fn split(self: Box<Self>) -> (Box<dyn LinkTx>, Box<dyn LinkRx>) {
            let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
            (
                Box::new(StaticTx {
                    decoder: self.decoder,
                    states: self.states,
                    next_state: self.next_state,
                    identity: self.identity,
                    acknowledged: self.acknowledged,
                    replies: tx,
                }),
                Box::new(StaticRx(rx)),
            )
        }
    }

    struct StaticTx {
        decoder: FrameDecoder,
        states: &'static [&'static [u8]],
        next_state: usize,
        identity: &'static [u8],
        acknowledged: [u8; 2],
        replies: tokio::sync::mpsc::UnboundedSender<Bytes>,
    }

    #[async_trait]
    impl LinkTx for StaticTx {
        async fn send(&mut self, request: Bytes) -> Result<(), TransportError> {
            self.decoder.push(&request);
            while let Ok(Some(frame)) = self.decoder.next_frame() {
                let reply = match frame.command {
                    IDENTITY_COMMAND if frame.body.is_empty() => Some(inbound_frame(self.identity)),
                    STATE_COMMAND if frame.body.is_empty() => {
                        let index = self.next_state.min(self.states.len() - 1);
                        self.next_state = self.next_state.saturating_add(1);
                        Some(inbound_frame(self.states[index]))
                    }
                    command if command == self.acknowledged => Some(
                        encode_frame(Direction::Inbound, command, &[])
                            .map_err(|_| TransportError::Closed)?,
                    ),
                    _ => None,
                };
                if let Some(reply) = reply {
                    self.replies
                        .send(reply)
                        .map_err(|_| TransportError::Closed)?;
                }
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

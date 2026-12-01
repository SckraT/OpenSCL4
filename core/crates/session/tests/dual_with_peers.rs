#![forbid(unsafe_code)]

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
        AutoPowerOff, AutoPowerOffSetting, Button, ColorfulLightsMode, ColorfulLightsSetting,
        EqualizerSetting, Gesture, ModelError, RgbColor,
    };
    use openscl4_protocol::{Direction, encode_frame};
    use openscl4_session::{
        CommandError, CommandOutcome, CommandResult, ConnectionState, DeviceState, DispatchError,
        IoStage, ModelDriver, PendingCommand, PresetFieldMismatch, QuickPresetValues,
        SessionCommand, SessionError, SessionHandle, SessionRunner, UnidentifiedReason,
    };
    use openscl4_transport::{
        ConnectTarget, LinkRx, LinkTx, RedactedMac, TransportError, TransportLink,
        TransportProvider,
    };
    use openscl4_transport_mock::{VirtualA3330, VirtualA3388, VirtualA3876, VirtualD1101};

    const IDENTITY_COMMAND: [u8; 2] = [0x01, 0x05];
    const STATE_COMMAND: [u8; 2] = [0x01, 0x01];
    const AUTO_POWER_OFF_COMMAND: [u8; 2] = [0x01, 0x86];
    const GAMING_MODE_COMMAND: [u8; 2] = [0x01, 0x87];
    const LDAC_COMMAND: [u8; 2] = [0x01, 0xFF];
    const BUTTONS_ENABLED_COMMAND: [u8; 2] = [0x10, 0x94];
    const BUTTON_CONFIGURATION_COMMAND: [u8; 2] = [0x04, 0x81];
    const BUTTON_RESET_COMMAND: [u8; 2] = [0x04, 0x82];
    const LIGHTS_ENABLED_COMMAND: [u8; 2] = [0x0E, 0x87];
    const LIGHTS_BRIGHTNESS_COMMAND: [u8; 2] = [0x0E, 0x82];
    const LIGHTS_AUTO_OFF_COMMAND: [u8; 2] = [0x0E, 0x84];
    const LIGHTS_COLOR_COMMAND: [u8; 2] = [0x0E, 0x85];
    const LIGHTS_MODE_COMMAND: [u8; 2] = [0x0E, 0x86];
    const VOLUME_BALANCE_COMMAND: [u8; 2] = [0x10, 0x8C];

    const A3330_STATE: &[u8] = include_bytes!("../../../../core/data/a3330-paired-state.bin");
    const A3388_STATE: &[u8] = include_bytes!("../../../../core/data/a3388-paired-state.bin");
    const A3876_STATE: &[u8] = include_bytes!("../../../../core/data/a3876-paired-state.bin");
    const D1101_STATE: &[u8] = include_bytes!("../../../../core/data/d1101-paired-state.bin");

    /// The curve used by the legacy DRC example, extended with the invisible
    /// bands' defaults.
    const REFERENCE_CURVE: EqualizerSetting = EqualizerSetting {
        preset_id: 0xfefe,
        volume_adjustments: [-60, 60, 23, 120, 22, -120, -4, 16, 0, -120],
    };
    /// The reference curve encoded on the wire: the preset followed by the ten
    /// band bytes of the legacy `set_equalizer_with_drc` example.
    const REFERENCE_BANDS: [u8; 10] = [0x3c, 0xb4, 0x8f, 0xf0, 0x8e, 0x00, 0x74, 0x88, 0x78, 0x00];
    /// The curve of the paired reference states: ten bands with a zero gain.
    const REFERENCE_STATE_BANDS: [u8; 10] = [0x78; 10];
    /// The fixed A3330 and A3876 equalizer body: preset, curve and its DRC block.
    ///
    /// Source: the legacy `set_equalizer_with_drc` fixed example (8 visible bands
    /// followed by the invisible-band defaults 0 and -120) and the A3876
    /// `set_custom_eq` example. The bytes are not computed by the codec under test.
    const DRC_EQUALIZER_BODY: [u8; 22] = [
        0xfe, 0xfe, 0x3c, 0xb4, 0x8f, 0xf0, 0x8e, 0x00, 0x74, 0x88, 0x78, 0x00, 0x6d, 0x86, 0x70,
        0x88, 0x7b, 0x66, 0x7e, 0x79, 0x78, 0x00,
    ];
    /// The fixed A3388 and D1101 equalizer body: the same curve on both channels.
    const TWIN_CHANNEL_EQUALIZER_BODY: [u8; 22] = [
        0xfe, 0xfe, 0x3c, 0xb4, 0x8f, 0xf0, 0x8e, 0x00, 0x74, 0x88, 0x78, 0x00, 0x3c, 0xb4, 0x8f,
        0xf0, 0x8e, 0x00, 0x74, 0x88, 0x78, 0x00,
    ];

    fn body(fixture: &[u8]) -> &[u8] {
        assert_eq!(fixture[5..7], STATE_COMMAND);
        &fixture[9..fixture.len() - 1]
    }

    #[tokio::test(start_paused = true)]
    async fn reads_each_paired_reference_state() {
        assert_a3330(VirtualA3330).await;
        assert_a3388(VirtualA3388).await;
        assert_a3876(VirtualA3876).await;
        assert_d1101(VirtualD1101).await;
    }

    #[tokio::test(start_paused = true)]
    async fn identifies_each_paired_model_from_the_state_alone() {
        for (fixture, model) in [
            (A3330_STATE, ModelDriver::A3330),
            (A3388_STATE, ModelDriver::A3388),
            (A3876_STATE, ModelDriver::A3876),
            (D1101_STATE, ModelDriver::D1101),
        ] {
            let (handle, frames) = start(NoIdentityState {
                body: body(fixture).to_vec(),
            });
            let state = ready(&handle).await;
            assert_eq!(state.model, model);
            handle.close().await.expect("close virtual link");
            assert_eq!(
                sent(&frames),
                vec![(IDENTITY_COMMAND, Vec::new()), (STATE_COMMAND, Vec::new())],
                "state-only discovery for {}",
                model.code()
            );
        }
    }

    #[tokio::test(start_paused = true)]
    async fn confirms_the_paired_equalizer_writes() {
        for (provider, model, expected) in [
            (
                PairedProvider::A3330(VirtualA3330),
                ModelDriver::A3330,
                vec![
                    0xfe, 0xfe, 0x3c, 0xb4, 0x8f, 0xf0, 0x8e, 0x00, 0x74, 0x88, 0x78, 0x00, 0x6d,
                    0x86, 0x70, 0x88, 0x7b, 0x66, 0x7e, 0x79, 0x78, 0x00,
                ],
            ),
            (
                PairedProvider::A3388(VirtualA3388),
                ModelDriver::A3388,
                vec![
                    0xfe, 0xfe, 0x3c, 0xb4, 0x8f, 0xf0, 0x8e, 0x00, 0x74, 0x88, 0x78, 0x00, 0x3c,
                    0xb4, 0x8f, 0xf0, 0x8e, 0x00, 0x74, 0x88, 0x78, 0x00,
                ],
            ),
            (
                PairedProvider::A3876(VirtualA3876),
                ModelDriver::A3876,
                vec![
                    0xfe, 0xfe, 0x3c, 0xb4, 0x8f, 0xf0, 0x8e, 0x00, 0x74, 0x88, 0x78, 0x00, 0x6d,
                    0x86, 0x70, 0x88, 0x7b, 0x66, 0x7e, 0x79, 0x78, 0x00,
                ],
            ),
            (
                PairedProvider::D1101(VirtualD1101),
                ModelDriver::D1101,
                vec![
                    0xfe, 0xfe, 0x3c, 0xb4, 0x8f, 0xf0, 0x8e, 0x00, 0x74, 0x88, 0x78, 0x00, 0x3c,
                    0xb4, 0x8f, 0xf0, 0x8e, 0x00, 0x74, 0x88, 0x78, 0x00,
                ],
            ),
        ] {
            let (handle, frames) = start(provider);
            let initial = ready(&handle).await;
            assert_eq!(initial.model, model);
            handle
                .set_eq_live(REFERENCE_CURVE)
                .expect("accept live curve");
            let applied = wait_for_equalizer(&handle, REFERENCE_CURVE).await;
            assert_eq!(applied.equalizer, Some(REFERENCE_CURVE));
            handle.close().await.expect("close virtual link");

            let writes: Vec<_> = sent(&frames)
                .into_iter()
                .filter(|(command, _)| *command == model.equalizer_command())
                .collect();
            assert_eq!(writes.len(), 1, "{model:?} equalizer writes");
            assert_eq!(writes[0].1, expected, "{model:?} equalizer body");
        }
    }

    #[tokio::test(start_paused = true)]
    async fn confirms_both_a3876_equalizer_channels_from_fixed_frames() {
        let initial = a3876_state(REFERENCE_STATE_BANDS, REFERENCE_STATE_BANDS);
        let confirmed = a3876_state(REFERENCE_BANDS, REFERENCE_BANDS);
        let (handle, frames) = start_fixture_states(
            ModelDriver::A3876,
            vec![initial.clone(), initial, confirmed],
        );
        let ready_state = ready(&handle).await;
        assert_eq!(ready_state.model, ModelDriver::A3876);
        assert_eq!(ready_state.tws_connected, Some(true));

        let CommandOutcome::Applied(state) = wait(
            handle
                .dispatch(SessionCommand::ApplyQuickPreset(QuickPresetValues {
                    equalizer: Some(REFERENCE_CURVE),
                    ..QuickPresetValues::default()
                }))
                .expect("queue equalizer preset"),
        )
        .await
        .expect("both channels confirmed") else {
            panic!("expected an applied outcome")
        };
        assert_eq!(state.equalizer, Some(REFERENCE_CURVE));
        assert_eq!(state.equalizer_left, Some(REFERENCE_CURVE));
        assert_eq!(state.equalizer_right, Some(REFERENCE_CURVE));
        handle.close().await.expect("close scripted link");

        let writes: Vec<_> = sent(&frames)
            .into_iter()
            .filter(|(command, _)| *command == [0x02, 0x83])
            .collect();
        assert_eq!(writes.len(), 1, "one equalizer write");
        assert_eq!(
            writes[0].1, DRC_EQUALIZER_BODY,
            "the fixed legacy body, not one built by the codec"
        );
    }

    #[tokio::test(start_paused = true)]
    async fn a_stereo_read_back_that_changes_only_the_first_channel_is_not_applied() {
        let initial = a3876_state(REFERENCE_STATE_BANDS, REFERENCE_STATE_BANDS);
        let partial = a3876_state(REFERENCE_BANDS, REFERENCE_STATE_BANDS);
        let (handle, frames) =
            start_fixture_states(ModelDriver::A3876, vec![initial.clone(), initial, partial]);
        ready(&handle).await;

        let result = wait(
            handle
                .dispatch(SessionCommand::ApplyQuickPreset(QuickPresetValues {
                    equalizer: Some(REFERENCE_CURVE),
                    ..QuickPresetValues::default()
                }))
                .expect("queue equalizer preset"),
        )
        .await;
        assert!(
            matches!(
                result,
                Err(CommandError::PresetMismatch {
                    field: PresetFieldMismatch::Equalizer { .. },
                    ..
                })
            ),
            "an unchanged second channel must not confirm the write: {result:?}"
        );
        handle.close().await.expect("close scripted link");

        let writes = sent(&frames)
            .into_iter()
            .filter(|(command, _)| *command == [0x02, 0x83])
            .count();
        assert_eq!(writes, 1, "the write is not retried");
    }

    #[tokio::test(start_paused = true)]
    async fn an_equalizer_write_is_refused_while_only_one_earbud_is_connected() {
        let mut disconnected = a3876_state(REFERENCE_STATE_BANDS, REFERENCE_STATE_BANDS);
        // Body offset 1 is the TWS connection flag of the measured layout.
        disconnected[1] = 0;
        let (handle, frames) = start_fixture_states(ModelDriver::A3876, vec![disconnected]);
        let state = ready(&handle).await;
        assert_eq!(state.tws_connected, Some(false));
        // Only the equalizer needs both earbuds; the other readable settings stay
        // available in the one-earbud state.
        assert_eq!(state.gaming_mode, Some(false));
        assert_eq!(
            state.auto_power_off,
            Some(AutoPowerOff {
                enabled: true,
                duration: 2,
            })
        );
        assert_eq!(
            state.paired.and_then(|paired| paired.volume_balance),
            Some(0)
        );

        assert_eq!(
            handle.set_eq_live(REFERENCE_CURVE),
            Err(DispatchError::EqualizerUnavailable)
        );
        assert_eq!(
            handle
                .dispatch(SessionCommand::ApplyQuickPreset(QuickPresetValues {
                    equalizer: Some(REFERENCE_CURVE),
                    ..QuickPresetValues::default()
                }))
                .err(),
            Some(DispatchError::EqualizerUnavailable),
            "the command is rejected before it is queued"
        );
        handle.close().await.expect("close scripted link");
        assert!(
            !sent(&frames)
                .iter()
                .any(|(command, _)| *command == [0x02, 0x83]),
            "no equalizer frame reaches the transport"
        );
    }

    #[tokio::test(start_paused = true)]
    async fn an_equalizer_write_is_refused_at_submission_without_a_second_channel() {
        let mut absent = a3876_state(REFERENCE_STATE_BANDS, REFERENCE_STATE_BANDS);
        // 0xFF marks an equalizer channel the device does not report.
        absent[48] = u8::MAX;
        let (handle, frames) = start_fixture_states(ModelDriver::A3876, vec![absent]);
        let state = ready(&handle).await;
        assert_eq!(state.equalizer_right, None);

        assert_eq!(
            handle.set_eq_live(REFERENCE_CURVE),
            Err(DispatchError::EqualizerUnavailable),
            "a live curve needs both channels for read-back"
        );
        assert_eq!(
            handle
                .dispatch(SessionCommand::ApplyQuickPreset(QuickPresetValues {
                    equalizer: Some(REFERENCE_CURVE),
                    ..QuickPresetValues::default()
                }))
                .err(),
            Some(DispatchError::EqualizerUnavailable),
            "the preset is rejected before it is queued"
        );
        handle.close().await.expect("close scripted link");
        assert!(
            !sent(&frames)
                .iter()
                .any(|(command, _)| *command == [0x02, 0x83])
        );
    }

    #[tokio::test(start_paused = true)]
    async fn an_equalizer_write_rechecks_the_fresh_state_before_sending() {
        let connected = a3876_state(REFERENCE_STATE_BANDS, REFERENCE_STATE_BANDS);
        let mut disconnected = connected.clone();
        disconnected[1] = 0;
        let (handle, frames) = start_fixture_states(
            ModelDriver::A3876,
            vec![connected.clone(), disconnected, connected],
        );
        ready(&handle).await;

        let result = wait(
            handle
                .dispatch(SessionCommand::ApplyQuickPreset(QuickPresetValues {
                    equalizer: Some(REFERENCE_CURVE),
                    ..QuickPresetValues::default()
                }))
                .expect("queue while both earbuds are connected"),
        )
        .await;
        assert_eq!(
            result,
            Err(CommandError::Model(ModelError::EqualizerUnavailable)),
            "the fresh state lost the second earbud"
        );
        handle.close().await.expect("close scripted link");
        assert!(
            !sent(&frames)
                .iter()
                .any(|(command, _)| *command == [0x02, 0x83]),
            "no equalizer frame reaches the transport"
        );
    }

    #[tokio::test(start_paused = true)]
    async fn an_equalizer_write_is_refused_when_the_state_has_no_second_channel() {
        let initial = a3876_state(REFERENCE_STATE_BANDS, REFERENCE_STATE_BANDS);
        let mut absent = initial.clone();
        // 0xFF marks an equalizer channel the device does not report.
        absent[48] = u8::MAX;
        let (handle, frames) =
            start_fixture_states(ModelDriver::A3876, vec![initial.clone(), absent]);
        ready(&handle).await;

        let result = wait(
            handle
                .dispatch(SessionCommand::ApplyQuickPreset(QuickPresetValues {
                    equalizer: Some(REFERENCE_CURVE),
                    ..QuickPresetValues::default()
                }))
                .expect("queue the equalizer preset"),
        )
        .await;
        assert_eq!(
            result,
            Err(CommandError::Model(ModelError::EqualizerUnavailable))
        );
        handle.close().await.expect("close scripted link");
        assert!(
            !sent(&frames)
                .iter()
                .any(|(command, _)| *command == [0x02, 0x83])
        );
    }

    #[tokio::test(start_paused = true)]
    async fn the_single_curve_paired_models_confirm_the_measured_equalizer_curve() {
        for (model, fixture, preset_at, bands_at, expected) in [
            (
                ModelDriver::A3330,
                A3330_STATE,
                50_usize,
                52_usize,
                &DRC_EQUALIZER_BODY[..],
            ),
            (
                ModelDriver::A3388,
                A3388_STATE,
                50,
                52,
                &TWIN_CHANNEL_EQUALIZER_BODY[..],
            ),
            (
                ModelDriver::D1101,
                D1101_STATE,
                30,
                32,
                &TWIN_CHANNEL_EQUALIZER_BODY[..],
            ),
        ] {
            let initial = body(fixture).to_vec();
            // The fixed after-state patches the one measured curve at its
            // documented offsets. The A3388 and D1101 layouts have no second
            // measured curve, so the read-back is one measurement.
            let confirmed = one_curve_state(fixture, preset_at, bands_at);
            let (handle, frames) =
                start_fixture_states(model, vec![initial.clone(), initial, confirmed]);
            ready(&handle).await;

            let CommandOutcome::Applied(state) = wait(
                handle
                    .dispatch(SessionCommand::ApplyQuickPreset(QuickPresetValues {
                        equalizer: Some(REFERENCE_CURVE),
                        ..QuickPresetValues::default()
                    }))
                    .expect("queue the equalizer preset"),
            )
            .await
            .expect("the measured curve confirms the write") else {
                panic!("expected an applied outcome")
            };
            assert_eq!(state.equalizer, Some(REFERENCE_CURVE), "{model:?}");
            assert_eq!(
                state.equalizer_left,
                Some(REFERENCE_CURVE),
                "{model:?} measured channel"
            );
            if model == ModelDriver::A3330 {
                assert_eq!(state.equalizer_right, None, "A3330 reports one channel");
            } else {
                // The legacy state model repeats the one measured curve for the
                // second channel; that repeat is not a second measurement.
                assert_eq!(
                    state.equalizer_right, state.equalizer_left,
                    "{model:?} repeats the measured curve for the second channel"
                );
            }
            handle.close().await.expect("close scripted link");

            let writes: Vec<_> = sent(&frames)
                .into_iter()
                .filter(|(command, _)| *command == model.equalizer_command())
                .collect();
            assert_eq!(writes.len(), 1, "{model:?} equalizer writes");
            assert_eq!(writes[0].1, expected, "{model:?} fixed legacy body");
        }
    }

    #[tokio::test(start_paused = true)]
    async fn confirms_gaming_mode_and_auto_power_off_on_the_v20i() {
        let (handle, frames) = start(VirtualA3876);
        let initial = ready(&handle).await;
        assert_eq!(initial.gaming_mode, Some(false));
        assert_eq!(
            initial.auto_power_off,
            Some(AutoPowerOff {
                enabled: true,
                duration: 2,
            })
        );

        let CommandOutcome::Applied(gaming) = wait(
            handle
                .dispatch(SessionCommand::SetGamingMode(true))
                .expect("queue gaming mode"),
        )
        .await
        .expect("confirm gaming mode") else {
            panic!("expected an applied outcome")
        };
        assert_eq!(gaming.gaming_mode, Some(true));

        let CommandOutcome::Applied(enabled) = wait(
            handle
                .dispatch(SessionCommand::SetAutoPowerOff(
                    AutoPowerOffSetting::Enabled(3),
                ))
                .expect("queue auto power off enable"),
        )
        .await
        .expect("confirm auto power off enable") else {
            panic!("expected an applied outcome")
        };
        assert_eq!(
            enabled.auto_power_off,
            Some(AutoPowerOff {
                enabled: true,
                duration: 3,
            })
        );

        let CommandOutcome::Applied(disabled) = wait(
            handle
                .dispatch(SessionCommand::SetAutoPowerOff(
                    AutoPowerOffSetting::Disabled,
                ))
                .expect("queue auto power off disable"),
        )
        .await
        .expect("confirm auto power off disable") else {
            panic!("expected an applied outcome")
        };
        assert_eq!(
            disabled.auto_power_off,
            Some(AutoPowerOff {
                enabled: false,
                duration: 3,
            })
        );
        handle.close().await.expect("close virtual link");

        let writes = sent(&frames);
        assert!(
            writes.contains(&(GAMING_MODE_COMMAND, vec![1])),
            "gaming write {writes:?}"
        );
        assert!(
            writes.contains(&(AUTO_POWER_OFF_COMMAND, vec![1, 3])),
            "enable write {writes:?}"
        );
        assert!(
            writes.contains(&(AUTO_POWER_OFF_COMMAND, vec![0, 3])),
            "disable keeps the duration index {writes:?}"
        );
    }

    #[tokio::test(start_paused = true)]
    async fn confirms_ldac_and_button_controls_on_the_c50i() {
        let (handle, frames) = start(VirtualD1101);
        let initial = ready(&handle).await;
        let paired = initial.paired.expect("paired readings");
        assert_eq!(paired.ldac, Some(false));
        assert_eq!(paired.buttons_enabled, Some(true));

        let outcome = wait(
            handle
                .dispatch(SessionCommand::SetLdac(true))
                .expect("queue LDAC"),
        )
        .await
        .expect("confirm LDAC");
        let CommandOutcome::Applied(ldac) = outcome else {
            panic!("expected an applied outcome")
        };
        assert_eq!(ldac.paired.and_then(|paired| paired.ldac), Some(true));

        let outcome = wait(
            handle
                .dispatch(SessionCommand::SetButtonsEnabled(false))
                .expect("queue button controls"),
        )
        .await
        .expect("confirm button controls");
        let CommandOutcome::Applied(buttons) = outcome else {
            panic!("expected an applied outcome")
        };
        assert_eq!(
            buttons.paired.and_then(|paired| paired.buttons_enabled),
            Some(false)
        );
        handle.close().await.expect("close virtual link");

        let writes = sent(&frames);
        assert!(writes.contains(&(LDAC_COMMAND, vec![1])), "LDAC write");
        assert!(
            writes.contains(&(BUTTONS_ENABLED_COMMAND, vec![1])),
            "inverted buttons write"
        );
    }

    #[tokio::test(start_paused = true)]
    async fn the_a3876_gaming_mode_confirms_from_fixed_frames() {
        let initial = body(A3876_STATE).to_vec();
        let mut enabled = initial.clone();
        // Body offset 79 is the measured gaming-mode flag.
        enabled[79] = 1;
        let (handle, frames) =
            start_fixture_states(ModelDriver::A3876, vec![initial.clone(), initial, enabled]);
        ready(&handle).await;

        let CommandOutcome::Applied(state) = wait(
            handle
                .dispatch(SessionCommand::SetGamingMode(true))
                .expect("queue gaming mode"),
        )
        .await
        .expect("the fixed read-back confirms gaming mode") else {
            panic!("expected an applied outcome")
        };
        assert_eq!(state.gaming_mode, Some(true));
        assert_eq!(
            state.auto_power_off,
            Some(AutoPowerOff {
                enabled: true,
                duration: 2,
            }),
            "an unrelated setting is preserved"
        );
        handle.close().await.expect("close scripted link");

        let writes = sent(&frames);
        assert_eq!(
            writes
                .iter()
                .filter(|(command, body)| *command == [0x01, 0x87] && body == &[1])
                .count(),
            1,
            "one fixed gaming-mode write: {writes:?}"
        );
    }

    #[tokio::test(start_paused = true)]
    async fn the_a3876_auto_power_off_keeps_an_in_table_index_from_fixed_frames() {
        let initial = body(A3876_STATE).to_vec();
        let mut disabled = initial.clone();
        // Body offsets 76-77: the flag and the duration index. Disabling keeps index 2.
        disabled[76] = 0;
        let (handle, frames) = start_fixture_states(
            ModelDriver::A3876,
            vec![initial.clone(), initial.clone(), disabled],
        );
        ready(&handle).await;

        let CommandOutcome::Applied(state) = wait(
            handle
                .dispatch(SessionCommand::SetAutoPowerOff(
                    AutoPowerOffSetting::Disabled,
                ))
                .expect("queue auto power off disable"),
        )
        .await
        .expect("the fixed read-back confirms the disabled timer") else {
            panic!("expected an applied outcome")
        };
        assert_eq!(
            state.auto_power_off,
            Some(AutoPowerOff {
                enabled: false,
                duration: 2,
            })
        );
        handle.close().await.expect("close scripted link");

        let writes = sent(&frames);
        assert_eq!(
            writes
                .iter()
                .filter(|(command, body)| *command == AUTO_POWER_OFF_COMMAND && body == &[0, 2])
                .count(),
            1,
            "the previous in-table index is preserved: {writes:?}"
        );
    }

    #[tokio::test(start_paused = true)]
    async fn the_a3876_auto_power_off_accepts_the_last_table_index() {
        let initial = body(A3876_STATE).to_vec();
        let mut enabled = initial.clone();
        enabled[76] = 1;
        enabled[77] = 3;
        let (handle, frames) =
            start_fixture_states(ModelDriver::A3876, vec![initial.clone(), initial, enabled]);
        ready(&handle).await;

        let CommandOutcome::Applied(state) = wait(
            handle
                .dispatch(SessionCommand::SetAutoPowerOff(
                    AutoPowerOffSetting::Enabled(3),
                ))
                .expect("queue the last table index"),
        )
        .await
        .expect("the fixed read-back confirms the last duration") else {
            panic!("expected an applied outcome")
        };
        assert_eq!(
            state.auto_power_off,
            Some(AutoPowerOff {
                enabled: true,
                duration: 3,
            })
        );
        handle.close().await.expect("close scripted link");

        let writes = sent(&frames);
        assert_eq!(
            writes
                .iter()
                .filter(|(command, body)| *command == AUTO_POWER_OFF_COMMAND && body == &[1, 3])
                .count(),
            1,
            "{writes:?}"
        );
    }

    #[tokio::test(start_paused = true)]
    async fn an_out_of_table_auto_power_off_index_is_refused_before_sending() {
        let mut unknown = body(A3876_STATE).to_vec();
        // The model table has four entries, so index 4 is not a confirmed value.
        unknown[77] = 4;
        let (handle, frames) = start_fixture_states(ModelDriver::A3876, vec![unknown]);
        let state = ready(&handle).await;
        assert_eq!(
            state.auto_power_off, None,
            "an index outside the model table is unknown, not confirmed"
        );

        let result = wait(
            handle
                .dispatch(SessionCommand::SetAutoPowerOff(
                    AutoPowerOffSetting::Disabled,
                ))
                .expect("queue auto power off disable"),
        )
        .await;
        assert_eq!(
            result,
            Err(CommandError::Model(ModelError::InvalidAutoPowerOffWrite))
        );
        handle.close().await.expect("close scripted link");
        assert!(
            !sent(&frames)
                .iter()
                .any(|(command, _)| *command == AUTO_POWER_OFF_COMMAND),
            "no unconfirmed duration byte reaches the transport"
        );
    }

    #[tokio::test(start_paused = true)]
    async fn the_c50i_ldac_buttons_and_timer_confirm_from_fixed_frames() {
        let initial = body(D1101_STATE).to_vec();
        let mut ldac_enabled = initial.clone();
        // Body offset 57 is the measured LDAC flag.
        ldac_enabled[57] = 1;
        let mut buttons_disabled = initial.clone();
        // Body offset 54 is the inverted "disable all buttons" flag.
        buttons_disabled[54] = 1;
        let mut timer_enabled = initial.clone();
        // Body offsets 55-56 are the auto power off flag and duration index.
        timer_enabled[55] = 1;
        timer_enabled[56] = 3;
        let (handle, frames) = start_fixture_states(
            ModelDriver::D1101,
            vec![
                initial.clone(),
                initial.clone(),
                ldac_enabled,
                initial.clone(),
                buttons_disabled,
                initial,
                timer_enabled,
            ],
        );
        ready(&handle).await;

        let CommandOutcome::Applied(ldac) = wait(
            handle
                .dispatch(SessionCommand::SetLdac(true))
                .expect("queue LDAC"),
        )
        .await
        .expect("the fixed read-back confirms LDAC") else {
            panic!("expected an applied outcome")
        };
        assert_eq!(ldac.paired.and_then(|paired| paired.ldac), Some(true));

        let CommandOutcome::Applied(buttons) = wait(
            handle
                .dispatch(SessionCommand::SetButtonsEnabled(false))
                .expect("queue button controls"),
        )
        .await
        .expect("the fixed read-back confirms the inverted flag") else {
            panic!("expected an applied outcome")
        };
        assert_eq!(
            buttons.paired.and_then(|paired| paired.buttons_enabled),
            Some(false)
        );

        let CommandOutcome::Applied(timer) = wait(
            handle
                .dispatch(SessionCommand::SetAutoPowerOff(
                    AutoPowerOffSetting::Enabled(3),
                ))
                .expect("queue the C50i timer"),
        )
        .await
        .expect("the fixed read-back confirms the C50i timer") else {
            panic!("expected an applied outcome")
        };
        assert_eq!(
            timer.auto_power_off,
            Some(AutoPowerOff {
                enabled: true,
                duration: 3,
            })
        );
        handle.close().await.expect("close scripted link");

        let writes = sent(&frames);
        assert!(
            writes.contains(&(LDAC_COMMAND, vec![1])),
            "fixed LDAC write: {writes:?}"
        );
        assert!(
            writes.contains(&(BUTTONS_ENABLED_COMMAND, vec![1])),
            "fixed inverted buttons write: {writes:?}"
        );
        assert!(
            writes.contains(&(AUTO_POWER_OFF_COMMAND, vec![1, 3])),
            "fixed timer write: {writes:?}"
        );
    }

    #[tokio::test(start_paused = true)]
    async fn the_c30i_and_aeroclip_button_flag_confirms_from_fixed_frames() {
        for (fixture, model) in [
            (A3330_STATE, ModelDriver::A3330),
            (A3388_STATE, ModelDriver::A3388),
        ] {
            let initial = body(fixture).to_vec();
            let mut disabled = initial.clone();
            // Body offset 48 is the inverted "disable all buttons" flag.
            disabled[48] = 1;
            let (handle, frames) =
                start_fixture_states(model, vec![initial.clone(), initial, disabled]);
            ready(&handle).await;

            let CommandOutcome::Applied(state) = wait(
                handle
                    .dispatch(SessionCommand::SetButtonsEnabled(false))
                    .expect("queue button controls"),
            )
            .await
            .expect("the fixed read-back confirms the inverted flag") else {
                panic!("expected an applied outcome")
            };
            assert_eq!(
                state.paired.and_then(|paired| paired.buttons_enabled),
                Some(false),
                "{model:?}"
            );
            handle.close().await.expect("close scripted link");

            let writes: Vec<_> = sent(&frames)
                .into_iter()
                .filter(|(command, _)| *command == BUTTONS_ENABLED_COMMAND)
                .collect();
            assert_eq!(
                writes,
                vec![(BUTTONS_ENABLED_COMMAND, vec![1])],
                "{model:?}"
            );
        }
    }

    #[tokio::test(start_paused = true)]
    async fn an_unknown_gaming_mode_byte_does_not_confirm_the_switch() {
        let initial = body(A3876_STATE).to_vec();
        let mut unknown = initial.clone();
        unknown[79] = 0x02;
        let (handle, frames) =
            start_fixture_states(ModelDriver::A3876, vec![initial.clone(), initial, unknown]);
        ready(&handle).await;

        let result = wait(
            handle
                .dispatch(SessionCommand::SetGamingMode(false))
                .expect("queue gaming mode"),
        )
        .await;
        assert_eq!(
            result,
            Err(CommandError::GamingModeMismatch {
                requested: false,
                observed: None,
            }),
            "an unknown flag byte is not a confirmed off value"
        );
        handle.close().await.expect("close scripted link");

        let writes = sent(&frames);
        assert_eq!(
            writes
                .iter()
                .filter(|(command, body)| *command == [0x01, 0x87] && body == &[0])
                .count(),
            1,
            "the switch was attempted once: {writes:?}"
        );
    }

    #[tokio::test(start_paused = true)]
    async fn an_unknown_ldac_byte_does_not_confirm_the_switch() {
        let initial = body(D1101_STATE).to_vec();
        let mut unknown = initial.clone();
        unknown[57] = 0x02;
        let (handle, _frames) =
            start_fixture_states(ModelDriver::D1101, vec![initial.clone(), initial, unknown]);
        ready(&handle).await;

        let result = wait(
            handle
                .dispatch(SessionCommand::SetLdac(false))
                .expect("queue LDAC"),
        )
        .await;
        assert_eq!(
            result,
            Err(CommandError::LdacMismatch {
                requested: false,
                observed: None,
            }),
            "an unknown LDAC byte is not a confirmed off value"
        );
        handle.close().await.expect("close scripted link");
    }

    #[tokio::test(start_paused = true)]
    async fn an_unknown_tws_byte_is_not_a_confirmed_disconnection() {
        let mut unknown = body(A3330_STATE).to_vec();
        // Body offset 1 is the measured TWS connection flag.
        unknown[1] = 0x02;
        let (handle, _frames) = start_fixture_states(ModelDriver::A3330, vec![unknown]);
        let state = ready(&handle).await;
        assert_eq!(state.tws_connected, None);
        assert_eq!(
            state.paired.map(|paired| paired.tws.connected),
            Some(None),
            "an unmeasured connection byte is not a confirmed disconnection"
        );
        handle.close().await.expect("close scripted link");
    }

    #[tokio::test(start_paused = true)]
    async fn an_ldac_write_is_refused_while_only_one_earbud_is_connected() {
        let mut disconnected = body(D1101_STATE).to_vec();
        // Body offset 1 is the TWS connection flag of the measured layout.
        disconnected[1] = 0;
        let (handle, frames) = start_fixture_states(ModelDriver::D1101, vec![disconnected]);
        let state = ready(&handle).await;
        assert_eq!(state.tws_connected, Some(false));

        assert_eq!(
            handle.dispatch(SessionCommand::SetLdac(true)).err(),
            Some(DispatchError::LdacUnavailable),
            "LDAC is read-only with one earbud"
        );
        handle.close().await.expect("close scripted link");
        assert!(
            !sent(&frames)
                .iter()
                .any(|(command, _)| *command == LDAC_COMMAND),
            "no LDAC frame reaches the transport"
        );
    }

    #[tokio::test(start_paused = true)]
    async fn an_ldac_write_rechecks_the_fresh_state_before_sending() {
        let connected = body(D1101_STATE).to_vec();
        let mut disconnected = connected.clone();
        disconnected[1] = 0;
        let (handle, frames) = start_fixture_states(
            ModelDriver::D1101,
            vec![connected.clone(), disconnected, connected],
        );
        ready(&handle).await;

        let result = wait(
            handle
                .dispatch(SessionCommand::SetLdac(true))
                .expect("queue LDAC while both earbuds are connected"),
        )
        .await;
        assert_eq!(
            result,
            Err(CommandError::Model(ModelError::LdacUnavailable)),
            "the fresh state lost the second earbud"
        );
        handle.close().await.expect("close scripted link");
        assert!(
            !sent(&frames)
                .iter()
                .any(|(command, _)| *command == LDAC_COMMAND),
            "no LDAC frame reaches the transport"
        );
    }

    #[tokio::test(start_paused = true)]
    async fn an_unknown_button_flag_byte_does_not_confirm_the_switch() {
        let initial = body(D1101_STATE).to_vec();
        let mut unknown = initial.clone();
        unknown[54] = 0x02;
        let (handle, _frames) =
            start_fixture_states(ModelDriver::D1101, vec![initial.clone(), initial, unknown]);
        ready(&handle).await;

        let result = wait(
            handle
                .dispatch(SessionCommand::SetButtonsEnabled(true))
                .expect("queue button controls"),
        )
        .await;
        assert_eq!(
            result,
            Err(CommandError::ButtonsEnabledMismatch {
                requested: true,
                observed: None,
            }),
            "an unknown flag byte is not a confirmed enabled value"
        );
        handle.close().await.expect("close scripted link");
    }

    #[tokio::test(start_paused = true)]
    async fn confirms_button_controls_on_the_c30i_and_aeroclip() {
        for provider in [
            PairedProvider::A3330(VirtualA3330),
            PairedProvider::A3388(VirtualA3388),
        ] {
            let (handle, frames) = start(provider);
            ready(&handle).await;
            let outcome = wait(
                handle
                    .dispatch(SessionCommand::SetButtonsEnabled(false))
                    .expect("queue button controls"),
            )
            .await
            .expect("confirm button controls");
            let CommandOutcome::Applied(disabled) = outcome else {
                panic!("expected an applied outcome")
            };
            assert_eq!(
                disabled.paired.and_then(|paired| paired.buttons_enabled),
                Some(false)
            );
            handle.close().await.expect("close virtual link");
            assert!(sent(&frames).contains(&(BUTTONS_ENABLED_COMMAND, vec![1])));
        }
    }

    #[tokio::test(start_paused = true)]
    async fn rejects_unsupported_paired_operations_before_transmission() {
        for (provider, model, commands) in [
            (
                PairedProvider::A3330(VirtualA3330),
                ModelDriver::A3330,
                vec![
                    (
                        SessionCommand::SetGamingMode(true),
                        ModelError::InvalidGamingModeWrite,
                    ),
                    (SessionCommand::SetLdac(true), ModelError::InvalidLdacWrite),
                    (
                        SessionCommand::SetAutoPowerOff(AutoPowerOffSetting::Disabled),
                        ModelError::InvalidAutoPowerOffWrite,
                    ),
                ],
            ),
            (
                PairedProvider::A3876(VirtualA3876),
                ModelDriver::A3876,
                vec![
                    (SessionCommand::SetLdac(true), ModelError::InvalidLdacWrite),
                    (
                        SessionCommand::SetButtonsEnabled(true),
                        ModelError::InvalidButtonsEnabledWrite,
                    ),
                ],
            ),
            (
                PairedProvider::D1101(VirtualD1101),
                ModelDriver::D1101,
                vec![(
                    SessionCommand::SetGamingMode(true),
                    ModelError::InvalidGamingModeWrite,
                )],
            ),
        ] {
            let (handle, frames) = start(provider);
            let initial = ready(&handle).await;
            assert_eq!(initial.model, model);
            for (command, expected) in commands {
                let result = wait(handle.dispatch(command).expect("queue rejection")).await;
                assert_eq!(result, Err(CommandError::Model(expected)), "{model:?}");
            }
            assert_eq!(ready(&handle).await, initial, "{model:?} state unchanged");
            handle.close().await.expect("close virtual link");
            assert_eq!(
                sent(&frames).len(),
                2,
                "{model:?} only sends the two startup reads"
            );
        }
    }

    #[tokio::test(start_paused = true)]
    async fn a_registered_model_with_an_incompatible_state_stays_read_only() {
        for (fixture, model) in [
            (A3330_STATE, ModelDriver::A3330),
            (A3876_STATE, ModelDriver::A3876),
        ] {
            let mut truncated = body(fixture).to_vec();
            truncated.pop();
            let (handle, _frames) = start(NoIdentityState { body: truncated });
            let view = tokio::time::timeout(Duration::from_secs(10), handle.confirmed_view())
                .await
                .expect("state deadline")
                .expect("read-only view");
            assert!(matches!(
                view.connection,
                ConnectionState::Unidentified(state)
                    if state.reason == UnidentifiedReason::UnknownIdentity
            ));
            assert_eq!(
                handle
                    .dispatch(SessionCommand::SetButtonsEnabled(false))
                    .err(),
                Some(DispatchError::ReadOnly),
                "{model:?}"
            );
            handle.close().await.expect("close read-only link");
        }
    }

    /// Patches one body byte of a paired reference state.
    fn with_byte(body: &[u8], offset: usize, value: u8) -> Vec<u8> {
        let mut patched = body.to_vec();
        patched[offset] = value;
        patched
    }

    #[tokio::test(start_paused = true)]
    async fn confirms_button_actions_from_fixed_frames() {
        for (model, fixture, button, gesture, offset, action, write_body, applied_byte) in [
            (
                ModelDriver::A3330,
                A3330_STATE,
                Button::Left,
                Gesture::Double,
                37,
                3,
                [0, 0, 0x63],
                0x63,
            ),
            (
                ModelDriver::A3388,
                A3388_STATE,
                Button::Left,
                Gesture::Triple,
                39,
                6,
                [0, 5, 0x36],
                0x36,
            ),
            (
                ModelDriver::A3876,
                A3876_STATE,
                Button::Left,
                Gesture::Single,
                59,
                0,
                [0, 2, 0xF0],
                0xF0,
            ),
            (
                ModelDriver::A3876,
                A3876_STATE,
                Button::Right,
                Gesture::Long,
                66,
                3,
                [1, 1, 0xF3],
                0xF3,
            ),
            (
                ModelDriver::D1101,
                D1101_STATE,
                Button::Left,
                Gesture::Double,
                45,
                5,
                [0, 0, 0x35],
                0x35,
            ),
            (
                ModelDriver::D1101,
                D1101_STATE,
                Button::Right,
                Gesture::Long,
                50,
                1,
                [1, 1, 0xF1],
                0xF1,
            ),
        ] {
            let initial = body(fixture).to_vec();
            let applied = with_byte(&initial, offset, applied_byte);
            let (handle, frames) =
                start_fixture_states(model, vec![initial.clone(), initial, applied]);
            ready(&handle).await;

            let CommandOutcome::Applied(state) = wait(
                handle
                    .dispatch(SessionCommand::SetButtonAction {
                        button,
                        gesture,
                        action: Some(action),
                    })
                    .expect("queue the button action"),
            )
            .await
            .expect("the fixed read-back confirms the button action") else {
                panic!("a button write is confirmed by a read-back")
            };
            assert_eq!(
                state
                    .paired
                    .and_then(|paired| paired.buttons)
                    .and_then(|buttons| buttons.status(button, gesture))
                    .and_then(|status| status.action(true)),
                Some(action),
                "{model:?} {button:?} {gesture:?}"
            );
            handle.close().await.expect("close scripted link");

            let writes: Vec<_> = sent(&frames)
                .into_iter()
                .filter(|(command, _)| *command == BUTTON_CONFIGURATION_COMMAND)
                .collect();
            assert_eq!(
                writes,
                vec![(BUTTON_CONFIGURATION_COMMAND, write_body.to_vec())],
                "{model:?} {button:?} {gesture:?}"
            );
        }
    }

    #[tokio::test(start_paused = true)]
    async fn a_button_write_uses_the_fresh_tws_half_and_confirms_only_that_half() {
        let initial = body(A3330_STATE).to_vec();
        // The pair separates between admission and the fresh state read.
        let mut fresh = initial.clone();
        fresh[1] = 0;
        let mut applied = fresh.clone();
        // The disconnected half becomes 3, while the connected half also
        // changed; only the half selected at write time is compared.
        applied[37] = 0x35;
        let (handle, frames) =
            start_fixture_states(ModelDriver::A3330, vec![initial, fresh, applied]);
        ready(&handle).await;

        let CommandOutcome::Applied(state) = wait(
            handle
                .dispatch(SessionCommand::SetButtonAction {
                    button: Button::Left,
                    gesture: Gesture::Double,
                    action: Some(3),
                })
                .expect("the confirmed snapshot admits the write"),
        )
        .await
        .expect("the disconnected half confirms the write") else {
            panic!("a button write is confirmed by a read-back")
        };
        assert_eq!(
            state
                .paired
                .and_then(|paired| paired.buttons)
                .and_then(|buttons| buttons.status(Button::Left, Gesture::Double))
                .and_then(|status| status.action(false)),
            Some(3)
        );
        handle.close().await.expect("close scripted link");

        let writes: Vec<_> = sent(&frames)
            .into_iter()
            .filter(|(command, _)| *command == BUTTON_CONFIGURATION_COMMAND)
            .collect();
        assert_eq!(
            writes,
            vec![(BUTTON_CONFIGURATION_COMMAND, vec![0, 0, 0x31])],
            "the write packs the disconnected half"
        );
    }

    #[tokio::test(start_paused = true)]
    async fn a_button_read_back_that_keeps_the_old_action_is_a_typed_mismatch() {
        let initial = body(A3330_STATE).to_vec();
        let (handle, frames) = start_fixture_states(
            ModelDriver::A3330,
            vec![initial.clone(), initial.clone(), initial],
        );
        ready(&handle).await;

        let result = wait(
            handle
                .dispatch(SessionCommand::SetButtonAction {
                    button: Button::Left,
                    gesture: Gesture::Double,
                    action: Some(3),
                })
                .expect("queue the button action"),
        )
        .await;
        assert_eq!(
            result,
            Err(CommandError::ButtonActionMismatch {
                button: Button::Left,
                gesture: Gesture::Double,
                requested: Some(3),
                observed: Some(1),
            }),
            "an unchanged action does not confirm the write"
        );
        handle.close().await.expect("close scripted link");

        assert_eq!(
            sent(&frames)
                .into_iter()
                .filter(|(command, _)| *command == BUTTON_CONFIGURATION_COMMAND)
                .count(),
            1,
            "the write reached the device once"
        );
    }

    #[tokio::test(start_paused = true)]
    async fn a_button_action_outside_the_model_table_is_refused_before_the_frame() {
        let (handle, frames) =
            start_fixture_states(ModelDriver::A3330, vec![body(A3330_STATE).to_vec()]);
        ready(&handle).await;

        assert_eq!(
            handle
                .dispatch(SessionCommand::SetButtonAction {
                    button: Button::Left,
                    gesture: Gesture::Double,
                    action: Some(4),
                })
                .err(),
            Some(DispatchError::ButtonsUnavailable),
            "the legacy table has no action 4"
        );
        handle.close().await.expect("close scripted link");
        assert!(
            !sent(&frames)
                .iter()
                .any(|(command, _)| *command == BUTTON_CONFIGURATION_COMMAND),
            "no button frame reaches the transport"
        );
    }

    #[tokio::test(start_paused = true)]
    async fn an_unknown_button_byte_on_the_fresh_state_refuses_the_write() {
        let initial = body(A3330_STATE).to_vec();
        // 0x07 is outside the legacy table and is not the 0xF disabled marker.
        let fresh = with_byte(&initial, 37, 0x07);
        let (handle, frames) = start_fixture_states(ModelDriver::A3330, vec![initial, fresh]);
        ready(&handle).await;

        assert_eq!(
            wait(
                handle
                    .dispatch(SessionCommand::SetButtonAction {
                        button: Button::Left,
                        gesture: Gesture::Double,
                        action: Some(3),
                    })
                    .expect("the confirmed snapshot admits the write"),
            )
            .await,
            Err(CommandError::Model(ModelError::InvalidButtonWrite)),
            "an unknown action byte cannot build the write"
        );
        handle.close().await.expect("close scripted link");
        assert!(
            !sent(&frames)
                .iter()
                .any(|(command, _)| *command == BUTTON_CONFIGURATION_COMMAND),
            "no button frame reaches the transport"
        );
    }

    #[tokio::test(start_paused = true)]
    async fn an_unknown_tws_byte_refuses_the_button_write() {
        let initial = body(A3330_STATE).to_vec();
        // The legacy TWS parser accepts only 0 and 1 for the connection flag.
        let fresh = with_byte(&initial, 1, 2);
        let (handle, frames) = start_fixture_states(ModelDriver::A3330, vec![initial, fresh]);
        ready(&handle).await;

        assert_eq!(
            wait(
                handle
                    .dispatch(SessionCommand::SetButtonAction {
                        button: Button::Left,
                        gesture: Gesture::Double,
                        action: Some(3),
                    })
                    .expect("the confirmed snapshot admits the write"),
            )
            .await,
            Err(CommandError::Model(ModelError::InvalidButtonWrite)),
            "an unknown TWS byte cannot select the half to write"
        );
        handle.close().await.expect("close scripted link");
        assert!(
            !sent(&frames)
                .iter()
                .any(|(command, _)| *command == BUTTON_CONFIGURATION_COMMAND),
            "no button frame reaches the transport"
        );
    }

    #[tokio::test(start_paused = true)]
    async fn reset_buttons_is_accepted_only_with_the_device_acknowledgement() {
        for (model, fixture) in [
            (ModelDriver::A3330, A3330_STATE),
            (ModelDriver::A3388, A3388_STATE),
            (ModelDriver::A3876, A3876_STATE),
        ] {
            let initial = body(fixture).to_vec();
            let (handle, frames) =
                start_fixture_states(model, vec![initial.clone(), initial.clone()]);
            let confirmed = ready(&handle).await;

            let CommandOutcome::Accepted(state) = wait(
                handle
                    .dispatch(SessionCommand::ResetButtons)
                    .expect("queue the reset"),
            )
            .await
            .expect("the acknowledgement accepts the reset") else {
                panic!("only a device acknowledgement accepts a reset")
            };
            assert_eq!(state, confirmed, "{model:?}");
            handle.close().await.expect("close scripted link");

            let writes: Vec<_> = sent(&frames)
                .into_iter()
                .filter(|(command, _)| *command == BUTTON_RESET_COMMAND)
                .collect();
            assert_eq!(
                writes,
                vec![(BUTTON_RESET_COMMAND, Vec::new())],
                "{model:?}"
            );
        }
    }

    #[tokio::test(start_paused = true)]
    async fn reset_buttons_without_an_acknowledgement_is_unconfirmed() {
        let (handle, frames) = start_fixture_states_without_ack(
            ModelDriver::A3330,
            vec![body(A3330_STATE).to_vec()],
            vec![BUTTON_RESET_COMMAND],
        );
        ready(&handle).await;

        assert_eq!(
            wait(
                handle
                    .dispatch(SessionCommand::ResetButtons)
                    .expect("queue the reset"),
            )
            .await,
            Err(CommandError::Unconfirmed(SessionError::Timeout(
                IoStage::Receive
            ))),
            "a state read after the missed acknowledgement must not accept the reset"
        );
        handle.close().await.expect("close scripted link");

        assert_eq!(
            sent(&frames)
                .into_iter()
                .filter(|(command, _)| *command == BUTTON_RESET_COMMAND)
                .count(),
            1
        );
    }

    #[tokio::test(start_paused = true)]
    async fn confirms_the_a3876_colorful_lights_writes() {
        let initial = body(A3876_STATE).to_vec();
        for (setting, command, body, patches) in [
            (
                ColorfulLightsSetting::Enabled(false),
                LIGHTS_ENABLED_COMMAND,
                vec![0],
                vec![(67, 0)],
            ),
            (
                ColorfulLightsSetting::Brightness(7),
                LIGHTS_BRIGHTNESS_COMMAND,
                vec![7],
                vec![(68, 7)],
            ),
            (
                ColorfulLightsSetting::AutoLightsOffMinutes(30),
                LIGHTS_AUTO_OFF_COMMAND,
                vec![30],
                vec![(69, 30)],
            ),
            (
                ColorfulLightsSetting::Mode(ColorfulLightsMode::Flash),
                LIGHTS_MODE_COMMAND,
                vec![2],
                vec![(70, 2)],
            ),
            (
                ColorfulLightsSetting::Color(RgbColor {
                    red: 1,
                    green: 2,
                    blue: 3,
                }),
                LIGHTS_COLOR_COMMAND,
                vec![1, 2, 3],
                vec![(71, 1), (72, 2), (73, 3)],
            ),
        ] {
            let mut applied = initial.clone();
            for (offset, value) in patches {
                applied[offset] = value;
            }
            let (handle, frames) = start_fixture_states(
                ModelDriver::A3876,
                vec![initial.clone(), initial.clone(), applied],
            );
            ready(&handle).await;

            let CommandOutcome::Applied(state) = wait(
                handle
                    .dispatch(SessionCommand::SetColorfulLights(setting))
                    .expect("queue the colorful-light field"),
            )
            .await
            .expect("the fixed read-back confirms the colorful-light field") else {
                panic!("a colorful-light write is confirmed by a read-back")
            };
            assert!(
                state
                    .paired
                    .and_then(|paired| paired.colorful_lights)
                    .is_some(),
                "{setting:?}"
            );
            handle.close().await.expect("close scripted link");

            let writes: Vec<_> = sent(&frames)
                .into_iter()
                .filter(|(sent_command, _)| *sent_command == command)
                .collect();
            assert_eq!(writes, vec![(command, body)], "{setting:?}");
        }
    }

    #[tokio::test(start_paused = true)]
    async fn an_unknown_colorful_light_read_back_is_a_typed_mismatch() {
        let initial = body(A3876_STATE).to_vec();
        // 0 is outside the brightness scale.
        let unknown = with_byte(&initial, 68, 0);
        let (handle, _frames) =
            start_fixture_states(ModelDriver::A3876, vec![initial.clone(), initial, unknown]);
        ready(&handle).await;

        let result = wait(
            handle
                .dispatch(SessionCommand::SetColorfulLights(
                    ColorfulLightsSetting::Brightness(7),
                ))
                .expect("queue the brightness"),
        )
        .await;
        assert_eq!(
            result,
            Err(CommandError::ColorfulLightsMismatch {
                requested: ColorfulLightsSetting::Brightness(7),
                observed: None,
            }),
            "an unknown byte is not a confirmed brightness"
        );
        handle.close().await.expect("close scripted link");
    }

    #[tokio::test(start_paused = true)]
    async fn an_unknown_light_byte_is_refused_before_the_frame() {
        let unknown = with_byte(body(A3876_STATE), 68, 0);
        let (handle, frames) = start_fixture_states(ModelDriver::A3876, vec![unknown]);
        ready(&handle).await;

        assert_eq!(
            handle
                .dispatch(SessionCommand::SetColorfulLights(
                    ColorfulLightsSetting::Brightness(7),
                ))
                .err(),
            Some(DispatchError::ColorfulLightsUnavailable)
        );
        handle.close().await.expect("close scripted link");
        assert!(
            !sent(&frames)
                .iter()
                .any(|(command, _)| *command == LIGHTS_BRIGHTNESS_COMMAND)
        );
    }

    #[tokio::test(start_paused = true)]
    async fn confirms_the_a3876_volume_balance_write() {
        let initial = body(A3876_STATE).to_vec();
        // Balance -3 is wire byte 97.
        let applied = with_byte(&initial, 80, 97);
        let (handle, frames) =
            start_fixture_states(ModelDriver::A3876, vec![initial.clone(), initial, applied]);
        ready(&handle).await;

        let CommandOutcome::Applied(state) = wait(
            handle
                .dispatch(SessionCommand::SetVolumeBalance(-3))
                .expect("queue the balance"),
        )
        .await
        .expect("the fixed read-back confirms the balance") else {
            panic!("a balance write is confirmed by a read-back")
        };
        assert_eq!(
            state.paired.and_then(|paired| paired.volume_balance),
            Some(-3)
        );
        handle.close().await.expect("close scripted link");

        let writes: Vec<_> = sent(&frames)
            .into_iter()
            .filter(|(command, _)| *command == VOLUME_BALANCE_COMMAND)
            .collect();
        assert_eq!(
            writes,
            vec![(VOLUME_BALANCE_COMMAND, vec![97])],
            "the legacy byte is the balance plus 100"
        );
    }

    #[tokio::test(start_paused = true)]
    async fn an_unknown_volume_balance_read_back_is_a_typed_mismatch() {
        let initial = body(A3876_STATE).to_vec();
        // 200 is outside the six-step range around the neutral 100.
        let unknown = with_byte(&initial, 80, 200);
        let (handle, _frames) =
            start_fixture_states(ModelDriver::A3876, vec![initial.clone(), initial, unknown]);
        ready(&handle).await;

        assert_eq!(
            wait(
                handle
                    .dispatch(SessionCommand::SetVolumeBalance(-3))
                    .expect("queue the balance"),
            )
            .await,
            Err(CommandError::VolumeBalanceMismatch {
                requested: -3,
                observed: None,
            }),
            "an unknown byte is not a confirmed balance"
        );
        handle.close().await.expect("close scripted link");
    }

    #[tokio::test(start_paused = true)]
    async fn rejects_light_and_balance_operations_on_other_paired_models() {
        for (provider, model) in [
            (PairedProvider::A3330(VirtualA3330), ModelDriver::A3330),
            (PairedProvider::A3388(VirtualA3388), ModelDriver::A3388),
            (PairedProvider::D1101(VirtualD1101), ModelDriver::D1101),
        ] {
            let (handle, frames) = start(provider);
            let initial = ready(&handle).await;
            assert_eq!(initial.model, model);

            assert_eq!(
                handle
                    .dispatch(SessionCommand::SetColorfulLights(
                        ColorfulLightsSetting::Enabled(true),
                    ))
                    .err(),
                Some(DispatchError::ColorfulLightsUnavailable),
                "{model:?}"
            );
            assert_eq!(
                handle.dispatch(SessionCommand::SetVolumeBalance(0)).err(),
                Some(DispatchError::VolumeBalanceUnavailable),
                "{model:?}"
            );
            if model == ModelDriver::D1101 {
                assert_eq!(
                    handle.dispatch(SessionCommand::ResetButtons).err(),
                    Some(DispatchError::ButtonsUnavailable),
                    "the C50i legacy driver registers no reset module"
                );
            }
            handle.close().await.expect("close virtual link");
            assert!(
                !sent(&frames).iter().any(|(command, _)| {
                    command[0] == 0x0E || *command == VOLUME_BALANCE_COMMAND
                }),
                "{model:?} sends no light or balance frame"
            );
        }
    }

    #[tokio::test(start_paused = true)]
    async fn the_virtual_c30i_applies_a_button_action_and_the_reset() {
        let (handle, frames) = start(VirtualA3330);
        ready(&handle).await;

        let CommandOutcome::Applied(state) = wait(
            handle
                .dispatch(SessionCommand::SetButtonAction {
                    button: Button::Left,
                    gesture: Gesture::Double,
                    action: Some(3),
                })
                .expect("queue the button action"),
        )
        .await
        .expect("the virtual device applies the button action") else {
            panic!("a button write is confirmed by a read-back")
        };
        assert_eq!(
            state
                .paired
                .and_then(|paired| paired.buttons)
                .and_then(|buttons| buttons.status(Button::Left, Gesture::Double))
                .and_then(|status| status.action(true)),
            Some(3)
        );

        let CommandOutcome::Accepted(state) = wait(
            handle
                .dispatch(SessionCommand::ResetButtons)
                .expect("queue the reset"),
        )
        .await
        .expect("the virtual device acknowledges and applies the reset") else {
            panic!("only a device acknowledgement accepts a reset")
        };
        assert_eq!(
            state
                .paired
                .and_then(|paired| paired.buttons)
                .and_then(|buttons| buttons.status(Button::Left, Gesture::Double))
                .and_then(|status| status.action(true)),
            Some(0),
            "the reset restores the first legacy table action"
        );
        handle.close().await.expect("close virtual link");

        let writes = sent(&frames);
        assert!(writes.contains(&(BUTTON_CONFIGURATION_COMMAND, vec![0, 0, 0x63])));
        assert!(writes.contains(&(BUTTON_RESET_COMMAND, Vec::new())));
    }

    #[tokio::test(start_paused = true)]
    async fn the_virtual_v20i_applies_the_light_and_balance_writes() {
        let (handle, frames) = start(VirtualA3876);
        ready(&handle).await;

        for setting in [
            ColorfulLightsSetting::Enabled(false),
            ColorfulLightsSetting::Brightness(7),
            ColorfulLightsSetting::AutoLightsOffMinutes(30),
            ColorfulLightsSetting::Mode(ColorfulLightsMode::Flash),
            ColorfulLightsSetting::Color(RgbColor {
                red: 1,
                green: 2,
                blue: 3,
            }),
        ] {
            let CommandOutcome::Applied(state) = wait(
                handle
                    .dispatch(SessionCommand::SetColorfulLights(setting))
                    .expect("queue the colorful-light field"),
            )
            .await
            .expect("the virtual device applies the colorful-light field") else {
                panic!("a colorful-light write is confirmed by a read-back")
            };
            let lights = state
                .paired
                .and_then(|paired| paired.colorful_lights)
                .expect("light settings");
            match setting {
                ColorfulLightsSetting::Enabled(enabled) => {
                    assert_eq!(lights.enabled, Some(enabled));
                }
                ColorfulLightsSetting::Brightness(brightness) => {
                    assert_eq!(lights.brightness, Some(brightness));
                }
                ColorfulLightsSetting::AutoLightsOffMinutes(minutes) => {
                    assert_eq!(lights.auto_lights_off_minutes, Some(minutes));
                }
                ColorfulLightsSetting::Mode(mode) => assert_eq!(lights.mode, Some(mode)),
                ColorfulLightsSetting::Color(color) => assert_eq!(lights.color, color),
            }
        }

        let CommandOutcome::Applied(state) = wait(
            handle
                .dispatch(SessionCommand::SetVolumeBalance(-3))
                .expect("queue the balance"),
        )
        .await
        .expect("the virtual device applies the balance") else {
            panic!("a balance write is confirmed by a read-back")
        };
        assert_eq!(
            state.paired.and_then(|paired| paired.volume_balance),
            Some(-3)
        );
        handle.close().await.expect("close virtual link");

        let writes = sent(&frames);
        assert!(writes.contains(&(LIGHTS_ENABLED_COMMAND, vec![0])));
        assert!(writes.contains(&(LIGHTS_BRIGHTNESS_COMMAND, vec![7])));
        assert!(writes.contains(&(LIGHTS_AUTO_OFF_COMMAND, vec![30])));
        assert!(writes.contains(&(LIGHTS_MODE_COMMAND, vec![2])));
        assert!(writes.contains(&(LIGHTS_COLOR_COMMAND, vec![1, 2, 3])));
        assert!(writes.contains(&(VOLUME_BALANCE_COMMAND, vec![97])));
    }

    /// One of the four paired virtual devices, selected at runtime.
    enum PairedProvider {
        A3330(VirtualA3330),
        A3388(VirtualA3388),
        A3876(VirtualA3876),
        D1101(VirtualD1101),
    }

    #[async_trait]
    impl TransportProvider for PairedProvider {
        async fn connect(
            &self,
            target: &ConnectTarget,
        ) -> Result<Box<dyn TransportLink>, TransportError> {
            match self {
                Self::A3330(provider) => provider.connect(target).await,
                Self::A3388(provider) => provider.connect(target).await,
                Self::A3876(provider) => provider.connect(target).await,
                Self::D1101(provider) => provider.connect(target).await,
            }
        }
    }

    async fn assert_a3330<P: TransportProvider>(provider: P) {
        let (handle, frames) = start(provider);
        let state = ready(&handle).await;
        assert_eq!(state.model, ModelDriver::A3330);
        assert_eq!(state.battery.left, Some(100));
        assert_eq!(state.battery.right, Some(100));
        assert_eq!(state.battery.case, Some(40));
        assert_eq!(
            state.firmware_left.map(|version| version.to_string()),
            Some("04.27".to_owned())
        );
        let paired = state.paired.expect("paired readings");
        assert_eq!(paired.tws.connected, Some(true));
        assert_eq!(paired.buttons_enabled, Some(true));
        assert_eq!(state.equalizer.map(|eq| eq.preset_id), Some(0xfefe));
        handle.close().await.expect("close virtual link");
        assert_eq!(
            sent(&frames),
            vec![(IDENTITY_COMMAND, Vec::new()), (STATE_COMMAND, Vec::new())]
        );
    }

    async fn assert_a3388<P: TransportProvider>(provider: P) {
        let (handle, _frames) = start(provider);
        let state = ready(&handle).await;
        assert_eq!(state.model, ModelDriver::A3388);
        assert_eq!(state.battery.left, Some(90));
        assert_eq!(state.battery.case, Some(80));
        let paired = state.paired.expect("paired readings");
        assert_eq!(paired.tws.host.code(), "Left");
        assert_eq!(paired.dual_connections_enabled, Some(true));
        handle.close().await.expect("close virtual link");
    }

    async fn assert_a3876<P: TransportProvider>(provider: P) {
        let (handle, _frames) = start(provider);
        let state = ready(&handle).await;
        assert_eq!(state.model, ModelDriver::A3876);
        assert_eq!(state.battery.left, Some(60));
        assert_eq!(state.battery.right, Some(100));
        assert_eq!(state.battery.case, None);
        assert_eq!(state.gaming_mode, Some(false));
        let lights = state
            .paired
            .and_then(|paired| paired.colorful_lights)
            .expect("light settings");
        assert_eq!(lights.mode.map(|mode| mode.code()), Some("Breathing"));
        assert_eq!(lights.brightness, Some(4));
        assert_eq!(
            state.paired.and_then(|paired| paired.volume_balance),
            Some(0)
        );
        handle.close().await.expect("close virtual link");
    }

    async fn assert_d1101<P: TransportProvider>(provider: P) {
        let (handle, _frames) = start(provider);
        let state = ready(&handle).await;
        assert_eq!(state.model, ModelDriver::D1101);
        assert_eq!(state.battery.left, Some(100));
        assert_eq!(state.battery.right, Some(10));
        let paired = state.paired.expect("paired readings");
        assert_eq!(paired.ldac, Some(false));
        assert_eq!(paired.buttons_enabled, Some(true));
        assert_eq!(
            state.auto_power_off,
            Some(AutoPowerOff {
                enabled: true,
                duration: 0,
            })
        );
        handle.close().await.expect("close virtual link");
    }

    async fn ready(handle: &SessionHandle) -> DeviceState {
        let view = tokio::time::timeout(Duration::from_secs(3), handle.confirmed_view())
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

    async fn wait_for_equalizer(
        handle: &SessionHandle,
        requested: EqualizerSetting,
    ) -> DeviceState {
        let mut view = handle.subscribe();
        let snapshot = tokio::time::timeout(
            Duration::from_secs(3),
            view.wait_for(|view| {
                matches!(
                    view.connection,
                    ConnectionState::Ready(state) if state.equalizer == Some(requested)
                )
            }),
        )
        .await
        .expect("the confirmed curve deadline")
        .expect("confirmed curve");
        let ConnectionState::Ready(state) = snapshot.connection else {
            unreachable!("wait_for matched a ready state");
        };
        state
    }

    /// Patches the documented A3876 equalizer offsets of the fixed reference
    /// state: preset 36-37, first channel 38-47 and second channel 48-57.
    fn a3876_state(left: [u8; 10], right: [u8; 10]) -> Vec<u8> {
        let mut state = body(A3876_STATE).to_vec();
        state[36..38].copy_from_slice(&[0xfe, 0xfe]);
        state[38..48].copy_from_slice(&left);
        state[48..58].copy_from_slice(&right);
        state
    }

    /// Patches the single measured equalizer curve of a paired reference state.
    fn one_curve_state(fixture: &[u8], preset_at: usize, bands_at: usize) -> Vec<u8> {
        let mut state = body(fixture).to_vec();
        state[preset_at..preset_at + 2].copy_from_slice(&[0xfe, 0xfe]);
        state[bands_at..bands_at + 10].copy_from_slice(&REFERENCE_BANDS);
        state
    }

    /// Starts a session whose device replays fixed state frames in order and
    /// answers every write with an empty ACK. The device does not derive replies
    /// from the writes, so the expected and incoming frames stay independent.
    fn start_fixture_states(
        model: ModelDriver,
        states: Vec<Vec<u8>>,
    ) -> (SessionHandle, Arc<Mutex<Vec<Vec<u8>>>>) {
        start(ScriptedDevice::new(model, states))
    }

    /// Starts a session whose device withholds the empty write ACK of the given
    /// commands while still answering state reads.
    fn start_fixture_states_without_ack(
        model: ModelDriver,
        states: Vec<Vec<u8>>,
        withheld_acks: Vec<[u8; 2]>,
    ) -> (SessionHandle, Arc<Mutex<Vec<Vec<u8>>>>) {
        start(ScriptedDevice::with_withheld_acks(
            model,
            states,
            withheld_acks,
        ))
    }

    struct ScriptedDevice {
        identity: Vec<u8>,
        states: Arc<Mutex<VecDeque<Vec<u8>>>>,
        fallback: Vec<u8>,
        withheld_acks: Vec<[u8; 2]>,
    }

    impl ScriptedDevice {
        fn new(model: ModelDriver, states: Vec<Vec<u8>>) -> Self {
            Self::with_withheld_acks(model, states, Vec::new())
        }

        fn with_withheld_acks(
            model: ModelDriver,
            states: Vec<Vec<u8>>,
            withheld_acks: Vec<[u8; 2]>,
        ) -> Self {
            let fallback = states.last().cloned().expect("at least one fixed state");
            // The identity reply is the fixed firmware prefix and serial of the
            // reference state, the same layout the measured device answers.
            let mut identity = Vec::with_capacity(26);
            identity.extend_from_slice(&fallback[4..14]);
            identity.extend_from_slice(&fallback[14..30]);
            assert_eq!(
                ModelDriver::identify(&identity),
                Ok(model),
                "the fixed identity names the model"
            );
            Self {
                identity,
                states: Arc::new(Mutex::new(states.into())),
                fallback,
                withheld_acks,
            }
        }
    }

    #[async_trait]
    impl TransportProvider for ScriptedDevice {
        async fn connect(
            &self,
            _target: &ConnectTarget,
        ) -> Result<Box<dyn TransportLink>, TransportError> {
            Ok(Box::new(ScriptedLink {
                decoder: openscl4_protocol::FrameDecoder::default(),
                identity: self.identity.clone(),
                states: Arc::clone(&self.states),
                fallback: self.fallback.clone(),
                withheld_acks: self.withheld_acks.clone(),
            }))
        }
    }

    struct ScriptedLink {
        decoder: openscl4_protocol::FrameDecoder,
        identity: Vec<u8>,
        states: Arc<Mutex<VecDeque<Vec<u8>>>>,
        fallback: Vec<u8>,
        withheld_acks: Vec<[u8; 2]>,
    }

    impl TransportLink for ScriptedLink {
        fn split(self: Box<Self>) -> (Box<dyn LinkTx>, Box<dyn LinkRx>) {
            let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
            (
                Box::new(ScriptedTx {
                    decoder: self.decoder,
                    identity: self.identity,
                    states: self.states,
                    fallback: self.fallback,
                    withheld_acks: self.withheld_acks,
                    replies: tx,
                }),
                Box::new(ScriptedRx(rx)),
            )
        }
    }

    struct ScriptedTx {
        decoder: openscl4_protocol::FrameDecoder,
        identity: Vec<u8>,
        states: Arc<Mutex<VecDeque<Vec<u8>>>>,
        fallback: Vec<u8>,
        withheld_acks: Vec<[u8; 2]>,
        replies: tokio::sync::mpsc::UnboundedSender<Bytes>,
    }

    #[async_trait]
    impl LinkTx for ScriptedTx {
        async fn send(&mut self, request: Bytes) -> Result<(), TransportError> {
            self.decoder.push(&request);
            while let Ok(Some(frame)) = self.decoder.next_frame() {
                if frame.direction != Direction::Outbound {
                    continue;
                }
                let reply = if frame.command == IDENTITY_COMMAND && frame.body.is_empty() {
                    encode_frame(Direction::Inbound, IDENTITY_COMMAND, &self.identity)
                } else if frame.command == STATE_COMMAND && frame.body.is_empty() {
                    let mut states = self.states.lock().expect("scripted state frames");
                    let state = states.pop_front().unwrap_or_else(|| self.fallback.clone());
                    encode_frame(Direction::Inbound, STATE_COMMAND, &state)
                } else if self.withheld_acks.contains(&frame.command) {
                    continue;
                } else {
                    encode_frame(Direction::Inbound, frame.command, &[])
                }
                .map_err(|_| TransportError::Closed)?;
                self.replies
                    .send(reply)
                    .map_err(|_| TransportError::Closed)?;
            }
            Ok(())
        }

        async fn close(&mut self) {}
    }

    struct ScriptedRx(tokio::sync::mpsc::UnboundedReceiver<Bytes>);

    #[async_trait]
    impl LinkRx for ScriptedRx {
        async fn recv(&mut self) -> Result<Bytes, TransportError> {
            self.0.recv().await.ok_or(TransportError::Closed)
        }
    }

    fn target() -> ConnectTarget {
        ConnectTarget {
            service: None,
            mac: RedactedMac::from_octets([0; 6]),
        }
    }

    /// The commands and bodies sent by the session, in order.
    fn sent(frames: &Arc<Mutex<Vec<Vec<u8>>>>) -> Vec<([u8; 2], Vec<u8>)> {
        frames
            .lock()
            .expect("request trace")
            .iter()
            .map(|frame| {
                let command = frame[5..7].try_into().expect("command");
                let body = frame[9..frame.len() - 1].to_vec();
                (command, body)
            })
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

    /// A device that does not answer the identity probe and replays one state.
    struct NoIdentityState {
        body: Vec<u8>,
    }

    #[async_trait]
    impl TransportProvider for NoIdentityState {
        async fn connect(
            &self,
            _target: &ConnectTarget,
        ) -> Result<Box<dyn TransportLink>, TransportError> {
            Ok(Box::new(NoIdentityLink {
                decoder: openscl4_protocol::FrameDecoder::default(),
                body: Arc::new(self.body.clone()),
            }))
        }
    }

    struct NoIdentityLink {
        decoder: openscl4_protocol::FrameDecoder,
        body: Arc<Vec<u8>>,
    }

    impl TransportLink for NoIdentityLink {
        fn split(self: Box<Self>) -> (Box<dyn LinkTx>, Box<dyn LinkRx>) {
            let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
            (
                Box::new(NoIdentityTx {
                    decoder: self.decoder,
                    body: self.body,
                    replies: tx,
                }),
                Box::new(NoIdentityRx(rx)),
            )
        }
    }

    struct NoIdentityTx {
        decoder: openscl4_protocol::FrameDecoder,
        body: Arc<Vec<u8>>,
        replies: tokio::sync::mpsc::UnboundedSender<Bytes>,
    }

    #[async_trait]
    impl LinkTx for NoIdentityTx {
        async fn send(&mut self, request: Bytes) -> Result<(), TransportError> {
            self.decoder.push(&request);
            while let Ok(Some(frame)) = self.decoder.next_frame() {
                if frame.command != STATE_COMMAND || !frame.body.is_empty() {
                    continue;
                }
                let reply = encode_frame(Direction::Inbound, STATE_COMMAND, &self.body)
                    .map_err(|_| TransportError::Closed)?;
                self.replies
                    .send(reply)
                    .map_err(|_| TransportError::Closed)?;
            }
            Ok(())
        }

        async fn close(&mut self) {}
    }

    struct NoIdentityRx(tokio::sync::mpsc::UnboundedReceiver<Bytes>);

    #[async_trait]
    impl LinkRx for NoIdentityRx {
        async fn recv(&mut self) -> Result<Bytes, TransportError> {
            self.0.recv().await.ok_or(TransportError::Closed)
        }
    }
}

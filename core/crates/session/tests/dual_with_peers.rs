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
    use openscl4_models::{AutoPowerOff, AutoPowerOffSetting, EqualizerSetting, ModelError};
    use openscl4_protocol::{Direction, encode_frame};
    use openscl4_session::{
        CommandError, CommandOutcome, CommandResult, ConnectionState, DeviceState, DispatchError,
        ModelDriver, PendingCommand, PresetFieldMismatch, QuickPresetValues, SessionCommand,
        SessionHandle, SessionRunner, UnidentifiedReason,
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
        .expect("both channels confirmed");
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
            .expect("the measured curve confirms the write");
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
        .expect("confirm gaming mode");
        assert_eq!(gaming.gaming_mode, Some(true));

        let CommandOutcome::Applied(enabled) = wait(
            handle
                .dispatch(SessionCommand::SetAutoPowerOff(
                    AutoPowerOffSetting::Enabled(3),
                ))
                .expect("queue auto power off enable"),
        )
        .await
        .expect("confirm auto power off enable");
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
        .expect("confirm auto power off disable");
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
        let CommandOutcome::Applied(ldac) = outcome;
        assert_eq!(ldac.paired.and_then(|paired| paired.ldac), Some(true));

        let outcome = wait(
            handle
                .dispatch(SessionCommand::SetButtonsEnabled(false))
                .expect("queue button controls"),
        )
        .await
        .expect("confirm button controls");
        let CommandOutcome::Applied(buttons) = outcome;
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
        .expect("the fixed read-back confirms gaming mode");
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
        .expect("the fixed read-back confirms the disabled timer");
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
        .expect("the fixed read-back confirms the last duration");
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
        .expect("the fixed read-back confirms LDAC");
        assert_eq!(ldac.paired.and_then(|paired| paired.ldac), Some(true));

        let CommandOutcome::Applied(buttons) = wait(
            handle
                .dispatch(SessionCommand::SetButtonsEnabled(false))
                .expect("queue button controls"),
        )
        .await
        .expect("the fixed read-back confirms the inverted flag");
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
        .expect("the fixed read-back confirms the C50i timer");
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
            .expect("the fixed read-back confirms the inverted flag");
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
            let CommandOutcome::Applied(disabled) = outcome;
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
        assert!(paired.tws.connected);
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
        assert_eq!(lights.mode.code(), "Breathing");
        assert_eq!(lights.brightness, 4);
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

    struct ScriptedDevice {
        identity: Vec<u8>,
        states: Arc<Mutex<VecDeque<Vec<u8>>>>,
        fallback: Vec<u8>,
    }

    impl ScriptedDevice {
        fn new(model: ModelDriver, states: Vec<Vec<u8>>) -> Self {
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
            }))
        }
    }

    struct ScriptedLink {
        decoder: openscl4_protocol::FrameDecoder,
        identity: Vec<u8>,
        states: Arc<Mutex<VecDeque<Vec<u8>>>>,
        fallback: Vec<u8>,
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

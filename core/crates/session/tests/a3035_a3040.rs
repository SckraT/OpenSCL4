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
    use openscl4_models::{
        A3035_AUTO_PLAY_PAUSE, A3035_AUTO_POWER_OFF, A3035_BATTERY_ALERT,
        A3035_BUTTON_CONFIGURATION, A3035_DUAL_CONNECTIONS, A3035_EQUALIZER_BANDS,
        A3035_EQUALIZER_PRESET, A3035_LDAC, A3035_LIMIT_HIGH_VOLUME, A3035_SOUND_MODE_CYCLE,
        A3035_SOUND_MODE_FIELDS, A3035_VOICE_PROMPT, A3040_AUTO_POWER_OFF,
        A3040_BUTTON_CONFIGURATION, A3040_DUAL_CONNECTIONS, A3040_EQUALIZER_BANDS,
        A3040_EQUALIZER_PRESET, A3040_LDAC, A3040_LIMIT_HIGH_VOLUME, A3040_LOW_BATTERY_PROMPT,
        A3040_SOUND_MODE_CYCLE, A3040_SOUND_MODE_FIELDS, A3040_VOICE_PROMPT, AmbientSoundModeCycle,
        AutoPowerOff, AutoPowerOffSetting, ButtonAction, DoublePressConfiguration,
        EqualizerSetting, LimitHighVolume, ModelError, VolumeLimitRefreshRate,
    };
    use openscl4_protocol::{Direction, encode_frame};
    use openscl4_session::{
        CommandError, CommandOutcome, CommandResult, ConnectionState, DeviceState, DispatchError,
        ModelDriver, PeerId, PendingCommand, PresetFieldMismatch, QuickPresetValues,
        SessionCommand, SessionHandle, SessionRunner, SoundMode,
    };
    use openscl4_transport::{
        ConnectTarget, LinkRx, LinkTx, RedactedMac, TransportError, TransportLink,
        TransportProvider,
    };
    use openscl4_transport_mock::{VirtualA3035, VirtualA3040};

    use super::capture_replay::Replay;

    /// Reference wire opcodes from the legacy fixtures and packet builders.
    const IDENTITY: [u8; 2] = [0x01, 0x05];
    const STATE_COMMAND: [u8; 2] = [0x01, 0x01];
    const SOUND_MODE_COMMAND: [u8; 2] = [0x06, 0x81];
    const EQUALIZER_COMMAND: [u8; 2] = [0x03, 0x87];
    const AUTO_POWER_OFF_COMMAND: [u8; 2] = [0x01, 0x86];
    const BUTTON_CONFIGURATION_COMMAND: [u8; 2] = [0x04, 0x81];
    const SOUND_MODE_CYCLE_COMMAND: [u8; 2] = [0x06, 0x82];
    const LIMIT_HIGH_VOLUME_COMMAND: [u8; 2] = [0x20, 0x82];
    const LIMIT_HIGH_VOLUME_REFRESH_RATE_COMMAND: [u8; 2] = [0x20, 0x81];
    const DUAL_CONNECTIONS_COMMAND: [u8; 2] = [0x0b, 0x84];
    const LDAC_COMMAND: [u8; 2] = [0x01, 0xff];
    const LDAC_STATE_COMMAND: [u8; 2] = [0x01, 0x7f];
    const AUTO_PLAY_PAUSE_COMMAND: [u8; 2] = [0x01, 0x81];
    const VOICE_PROMPT_COMMAND: [u8; 2] = [0x01, 0xae];
    const PROMPT_COMMAND: [u8; 2] = [0x01, 0xaf];
    const PEERS_COMMAND: [u8; 2] = [0x0b, 0x01];
    const FORGET_COMMAND: [u8; 2] = [0x0b, 0x83];

    const A3035_STATE: &[u8] = include_bytes!("../../../data/a3035-state-reference.bin");
    const A3040_STATE: &[u8] = include_bytes!("../../../data/a3040-state-reference.bin");
    /// The custom curve replayed by the fixed equalizer tests: the custom preset
    /// marker and the same ten gains the measured custom write carries.
    const A3035_CUSTOM_CURVE: EqualizerSetting = EqualizerSetting {
        preset_id: 0xfefe,
        volume_adjustments: [-60, 0, 0, 0, 0, 0, 0, 60, 0, 0],
    };
    const A3040_CUSTOM_CURVE: EqualizerSetting = EqualizerSetting {
        preset_id: 0xfefe,
        volume_adjustments: [60, 0, 0, 0, 0, 0, 0, -60, 0, 0],
    };
    /// Fixed outbound `03 87` custom-curve bodies: the requested curve, the
    /// reference state's hear-id fields with hear-id disabled, and the model's
    /// dynamic range compression. Recorded by the model tests.
    const A3035_CUSTOM_EQUALIZER_BODY: &[u8] = &[
        254, 254, // preset
        0, 0, // favorite music genre
        60, 120, 120, 120, 120, 120, 120, 180, 120, 120, // requested curve
        255, 255, // unknown hear-id block
        0,   // hear id disabled
        255, 255, 255, 255, 255, 255, 255, 255, 255, 0, // hear-id volume
        0, 0, 0, 0, // hear-id time
        0, // hear-id type
        255, 255, 255, 255, 255, 255, 255, 255, 255, 0, // custom hear-id curve
        112, 124, 119, 121, 119, 121, 116, 129, 120, 0, // dynamic range compression
        0, // unknown
    ];
    const A3040_CUSTOM_EQUALIZER_BODY: &[u8] = &[
        254, 254, // preset
        17, 0, // favorite music genre
        180, 120, 120, 120, 120, 120, 120, 60, 120, 120, // requested curve, channel one
        180, 120, 120, 120, 120, 120, 120, 60, 120, 120, // requested curve, channel two
        0, 1, 0, // hear id disabled
        143, 143, 128, 138, 150, 150, 143, 143, 60, 60, // hear-id volume, channel one
        143, 143, 128, 138, 150, 150, 143, 143, 60, 60, // hear-id volume, channel two
        100, 152, 140, 205, 0, // hear-id time and type
        143, 143, 128, 138, 150, 150, 143, 143, 60, 60, // custom hear-id curve
        143, 143, 128, 138, 150, 150, 143, 143, 60, 60, // repeated custom hear-id curve
        128, 116, 121, 119, 121, 119, 124, 111, 120, 0, // dynamic range compression
        128, 116, 121, 119, 121, 119, 124, 111, 120, 0, // repeated compression
        0, // unknown
    ];
    /// Fixed peer-list pages derived from the A3035 legacy two-peer list. The
    /// record layout and both connection flags come from that legacy test; the
    /// identifiers are synthetic and the page split exercises page reassembly.
    /// See `core/data/README.md`.
    const PEERS_PAGE_1: &[u8] = include_bytes!("../../../data/a3035-a3040-peers-page-1.bin");
    const PEERS_PAGE_2: &[u8] = include_bytes!("../../../data/a3035-a3040-peers-page-2.bin");
    const PEERS_AFTER_FORGET: &[u8] =
        include_bytes!("../../../data/a3035-a3040-peers-after-forget.bin");
    /// Synthetic addresses carried by the fixed pages; neither is published.
    const PEER_ADDRESSES: [[u8; 6]; 2] = [
        [0x02, 0x11, 0x22, 0x33, 0x44, 0x55],
        [0x02, 0x11, 0x22, 0x33, 0x44, 0x66],
    ];
    const PEER_NAMES: [&str; 2] = ["Synthetic Peer One", "Synthetic Peer Two"];
    const PEER_FLAGS: [bool; 2] = [true, true];

    #[tokio::test(start_paused = true)]
    async fn reads_the_reference_states() {
        let (handle, frames) = start(VirtualA3035);
        let state = ready(&handle).await;
        assert_eq!(state.model, ModelDriver::A3035);
        assert_eq!(state.sound_mode, Some(SoundMode::NoiseCanceling));
        assert_eq!(state.battery.device, Some(100));
        assert_eq!(
            state.firmware_device.map(|version| version.to_string()),
            Some("06.87".to_owned())
        );
        assert_eq!(state.equalizer.map(|curve| curve.preset_id), Some(0));
        assert_eq!(
            state.settings.dual_connections,
            Some(false),
            "the reference A3035 has no second connection"
        );
        handle.close().await.expect("close virtual link");
        // State-only discovery: an unavailable identity probe, then one state read.
        assert_eq!(commands(&frames), vec![[0x01, 0x05], [0x01, 0x01]]);

        let (handle, _) = start(VirtualA3040);
        let state = ready(&handle).await;
        assert_eq!(state.model, ModelDriver::A3040);
        assert_eq!(state.sound_mode, Some(SoundMode::NoiseCanceling));
        assert_eq!(state.battery.device, Some(60));
        assert_eq!(
            state.firmware_device.map(|version| version.to_string()),
            Some("02.34".to_owned())
        );
        assert_eq!(state.settings.dual_connections, Some(true));
        assert_eq!(state.settings.ldac, Some(false));
        handle.close().await.expect("close virtual link");
    }

    #[tokio::test(start_paused = true)]
    async fn confirms_the_a3035_reference_mode_cycle() {
        let (handle, frames) = start(VirtualA3035);
        ready(&handle).await;

        let changed = applied(
            wait(
                handle
                    .dispatch(SessionCommand::SetAmbientSoundMode(SoundMode::Normal))
                    .expect("queue normal"),
            )
            .await
            .expect("confirm normal"),
        );
        assert_eq!(changed.sound_mode, Some(SoundMode::Normal));
        let restored = wait(
            handle
                .dispatch(SessionCommand::SetAmbientSoundMode(
                    SoundMode::NoiseCanceling,
                ))
                .expect("queue noise canceling"),
        )
        .await
        .expect("confirm noise canceling");
        let restored = applied(restored);
        assert_eq!(restored.sound_mode, Some(SoundMode::NoiseCanceling));
        assert_eq!(ready(&handle).await, restored);
        handle.close().await.expect("close virtual link");

        assert_sent(
            &frames,
            SOUND_MODE_COMMAND,
            &[0x02, 0x51, 0x02, 0x00, 0x01, 0x05],
        );
        assert_sent(
            &frames,
            SOUND_MODE_COMMAND,
            &[0x00, 0x51, 0x00, 0x00, 0x01, 0x05],
        );
    }

    #[tokio::test(start_paused = true)]
    async fn confirms_the_a3040_reference_mode_cycle() {
        let (handle, frames) = start(VirtualA3040);
        ready(&handle).await;

        let changed = applied(
            wait(
                handle
                    .dispatch(SessionCommand::SetAmbientSoundMode(SoundMode::Normal))
                    .expect("queue normal"),
            )
            .await
            .expect("confirm normal"),
        );
        assert_eq!(changed.sound_mode, Some(SoundMode::Normal));
        let restored = applied(
            wait(
                handle
                    .dispatch(SessionCommand::SetAmbientSoundMode(
                        SoundMode::NoiseCanceling,
                    ))
                    .expect("queue noise canceling"),
            )
            .await
            .expect("confirm noise canceling"),
        );
        assert_eq!(restored.sound_mode, Some(SoundMode::NoiseCanceling));
        handle.close().await.expect("close virtual link");

        assert_sent(
            &frames,
            SOUND_MODE_COMMAND,
            &[0x02, 0x50, 0x00, 0x01, 0x00, 0x05],
        );
        assert_sent(
            &frames,
            SOUND_MODE_COMMAND,
            &[0x00, 0x50, 0x00, 0x01, 0x00, 0x05],
        );
    }

    /// End-to-end equalizer scenario through the virtual transport, which applies
    /// the write to its own snapshot before confirming it. The fixed-state tests
    /// below confirm the same write without a mutable responder.
    #[tokio::test(start_paused = true)]
    async fn confirms_the_a3035_reference_custom_equalizer_through_the_virtual_device() {
        let (handle, frames) = start(VirtualA3035);
        ready(&handle).await;

        let requested = A3035_CUSTOM_CURVE;
        handle.set_eq_live(requested).expect("accept live curve");
        let applied = wait_for_equalizer(&handle, requested).await;
        assert_eq!(applied.equalizer, Some(requested));
        handle.close().await.expect("close virtual link");

        assert_sent(&frames, EQUALIZER_COMMAND, A3035_CUSTOM_EQUALIZER_BODY);
    }

    /// End-to-end equalizer scenario through the virtual transport, which applies
    /// the write to its own snapshot before confirming it. The fixed-state tests
    /// below confirm the same write without a mutable responder.
    #[tokio::test(start_paused = true)]
    async fn confirms_the_a3040_reference_custom_equalizer_through_the_virtual_device() {
        let (handle, frames) = start(VirtualA3040);
        ready(&handle).await;

        let requested = A3040_CUSTOM_CURVE;
        handle.set_eq_live(requested).expect("accept live curve");
        let applied = wait_for_equalizer(&handle, requested).await;
        assert_eq!(applied.equalizer, Some(requested));
        handle.close().await.expect("close virtual link");

        let Some(frame) = sent_frame(&frames, EQUALIZER_COMMAND) else {
            panic!("the measured equalizer write was not sent");
        };
        assert_eq!(frame, A3040_CUSTOM_EQUALIZER_BODY);
    }

    #[tokio::test(start_paused = true)]
    async fn confirms_the_a3035_additional_settings() {
        let (handle, frames) = start(VirtualA3035);
        ready(&handle).await;

        let applied = dispatch(&handle, SessionCommand::SetButtonDoublePress(None)).await;
        assert_eq!(
            applied.settings.button_double_press,
            Some(DoublePressConfiguration::Disabled)
        );
        assert_sent(&frames, BUTTON_CONFIGURATION_COMMAND, &[0, 0, 0x0f]);
        let applied = dispatch(
            &handle,
            SessionCommand::SetButtonDoublePress(Some(ButtonAction::BassUp)),
        )
        .await;
        assert_eq!(
            applied.settings.button_double_press,
            Some(DoublePressConfiguration::Action(ButtonAction::BassUp))
        );
        assert_sent(&frames, BUTTON_CONFIGURATION_COMMAND, &[0, 0, 7]);

        let applied = dispatch(
            &handle,
            SessionCommand::SetAmbientSoundModeCycle(AmbientSoundModeCycle {
                noise_canceling: false,
                transparency: true,
                normal: true,
            }),
        )
        .await;
        assert_eq!(
            applied.settings.ambient_sound_mode_cycle,
            Some(AmbientSoundModeCycle {
                noise_canceling: false,
                transparency: true,
                normal: true,
            })
        );
        assert_sent(&frames, SOUND_MODE_CYCLE_COMMAND, &[0x06]);

        let applied = dispatch(
            &handle,
            SessionCommand::SetLimitHighVolume {
                enabled: true,
                db_limit: 85,
            },
        )
        .await;
        assert_eq!(
            applied.settings.limit_high_volume,
            Some(LimitHighVolume {
                enabled: true,
                db_limit: 85,
                refresh_rate: VolumeLimitRefreshRate::RealTime,
            })
        );
        assert_sent(&frames, LIMIT_HIGH_VOLUME_COMMAND, &[1, 85]);

        let applied = dispatch(
            &handle,
            SessionCommand::SetLimitHighVolumeRefreshRate(VolumeLimitRefreshRate::TenSeconds),
        )
        .await;
        assert_eq!(
            applied.settings.limit_high_volume,
            Some(LimitHighVolume {
                enabled: true,
                db_limit: 85,
                refresh_rate: VolumeLimitRefreshRate::TenSeconds,
            })
        );
        assert_sent(&frames, LIMIT_HIGH_VOLUME_REFRESH_RATE_COMMAND, &[1]);

        let applied = dispatch(&handle, SessionCommand::SetDualConnections(true)).await;
        assert_eq!(applied.settings.dual_connections, Some(true));
        assert_sent(&frames, DUAL_CONNECTIONS_COMMAND, &[1]);

        let applied = dispatch(&handle, SessionCommand::SetLdac(false)).await;
        assert_eq!(applied.settings.ldac, Some(false));
        assert_eq!(ready(&handle).await.settings.ldac, Some(false));
        assert_sent(&frames, LDAC_COMMAND, &[0]);
        assert_sent(&frames, LDAC_STATE_COMMAND, &[]);

        let applied = dispatch(&handle, SessionCommand::SetVoicePrompt(false)).await;
        assert_eq!(applied.settings.voice_prompt, Some(false));
        assert_sent(&frames, VOICE_PROMPT_COMMAND, &[0]);

        let applied = dispatch(&handle, SessionCommand::SetBatteryAlert(false)).await;
        assert_eq!(applied.settings.battery_alert, Some(false));
        assert_sent(&frames, PROMPT_COMMAND, &[0]);

        let applied = dispatch(&handle, SessionCommand::SetAutoPlayPause(false)).await;
        assert_eq!(applied.settings.auto_play_pause, Some(false));
        assert_sent(&frames, AUTO_PLAY_PAUSE_COMMAND, &[0]);

        let applied = dispatch(
            &handle,
            SessionCommand::SetAutoPowerOff(AutoPowerOffSetting::Disabled),
        )
        .await;
        assert_eq!(
            applied.auto_power_off.map(|value| value.enabled),
            Some(false)
        );
        assert_sent(&frames, AUTO_POWER_OFF_COMMAND, &[0, 2]);

        handle.close().await.expect("close virtual link");
    }

    #[tokio::test(start_paused = true)]
    async fn confirms_the_a3040_additional_settings() {
        let (handle, frames) = start(VirtualA3040);
        ready(&handle).await;

        let applied = dispatch(
            &handle,
            SessionCommand::SetButtonDoublePress(Some(ButtonAction::BassUp)),
        )
        .await;
        assert_eq!(
            applied.settings.button_double_press,
            Some(DoublePressConfiguration::Action(ButtonAction::BassUp))
        );
        assert_sent(&frames, BUTTON_CONFIGURATION_COMMAND, &[0, 0, 7]);

        let applied = dispatch(
            &handle,
            SessionCommand::SetAmbientSoundModeCycle(AmbientSoundModeCycle {
                noise_canceling: true,
                transparency: false,
                normal: true,
            }),
        )
        .await;
        assert_eq!(
            applied.settings.ambient_sound_mode_cycle,
            Some(AmbientSoundModeCycle {
                noise_canceling: true,
                transparency: false,
                normal: true,
            })
        );
        assert_sent(&frames, SOUND_MODE_CYCLE_COMMAND, &[0x05]);

        let applied = dispatch(&handle, SessionCommand::SetDualConnections(false)).await;
        assert_eq!(applied.settings.dual_connections, Some(false));
        assert_sent(&frames, DUAL_CONNECTIONS_COMMAND, &[0]);

        let applied = dispatch(&handle, SessionCommand::SetLdac(true)).await;
        assert_eq!(applied.settings.ldac, Some(true));
        assert_sent(&frames, LDAC_COMMAND, &[1]);
        assert_sent(&frames, LDAC_STATE_COMMAND, &[]);

        let applied = dispatch(&handle, SessionCommand::SetVoicePrompt(false)).await;
        assert_eq!(applied.settings.voice_prompt, Some(false));
        assert_sent(&frames, VOICE_PROMPT_COMMAND, &[0]);

        let applied = dispatch(&handle, SessionCommand::SetLowBatteryPrompt(false)).await;
        assert_eq!(applied.settings.low_battery_prompt, Some(false));
        assert_sent(&frames, PROMPT_COMMAND, &[0]);

        let applied = dispatch(
            &handle,
            SessionCommand::SetLimitHighVolume {
                enabled: true,
                db_limit: 90,
            },
        )
        .await;
        assert_eq!(
            applied.settings.limit_high_volume,
            Some(LimitHighVolume {
                enabled: true,
                db_limit: 90,
                refresh_rate: VolumeLimitRefreshRate::RealTime,
            })
        );

        let applied = dispatch(
            &handle,
            SessionCommand::SetAutoPowerOff(AutoPowerOffSetting::Enabled(1)),
        )
        .await;
        assert_eq!(
            applied.auto_power_off.map(|value| value.enabled),
            Some(true)
        );
        assert_sent(&frames, AUTO_POWER_OFF_COMMAND, &[1, 1]);

        handle.close().await.expect("close virtual link");
    }

    #[tokio::test(start_paused = true)]
    async fn rejects_settings_the_model_does_not_report() {
        for (provider, command, expected) in [
            (
                start(VirtualA3035),
                SessionCommand::SetLowBatteryPrompt(true),
                CommandError::Model(ModelError::InvalidLowBatteryPromptWrite),
            ),
            (
                start(VirtualA3040),
                SessionCommand::SetAutoPlayPause(true),
                CommandError::Model(ModelError::InvalidAutoPlayPauseWrite),
            ),
            (
                start(VirtualA3040),
                SessionCommand::SetBatteryAlert(true),
                CommandError::Model(ModelError::InvalidBatteryAlertWrite),
            ),
        ] {
            let (handle, frames) = provider;
            ready(&handle).await;
            let before = frames.lock().expect("request trace").len();
            assert_eq!(
                wait(handle.dispatch(command).expect("queue rejection")).await,
                Err(expected)
            );
            assert_eq!(
                frames.lock().expect("request trace").len(),
                before,
                "a rejected setting must not reach the transport"
            );
            handle.close().await.expect("close virtual link");
        }
    }

    #[tokio::test(start_paused = true)]
    async fn ldac_requires_the_dedicated_confirmation() {
        let initial = state_body(A3035_STATE);
        let (handle, _frames) = start(StaleLdac { initial });
        let state = ready(&handle).await;
        assert_eq!(state.settings.ldac, Some(true));

        let result = wait(
            handle
                .dispatch(SessionCommand::SetLdac(false))
                .expect("queue LDAC write"),
        )
        .await;
        assert_eq!(
            result,
            Err(CommandError::LdacMismatch {
                requested: false,
                observed: Some(true),
            })
        );
        let confirmed = ready(&handle).await;
        assert_eq!(confirmed.settings.ldac, Some(true));
        handle.close().await.expect("close virtual link");
    }

    #[tokio::test(start_paused = true)]
    async fn button_can_be_enabled_again_after_an_explicit_disable() {
        let (handle, frames) = start(VirtualA3035);
        ready(&handle).await;

        let disabled = dispatch(&handle, SessionCommand::SetButtonDoublePress(None)).await;
        assert_eq!(
            disabled.settings.button_double_press,
            Some(DoublePressConfiguration::Disabled)
        );
        assert_sent(&frames, BUTTON_CONFIGURATION_COMMAND, &[0, 0, 0x0f]);

        let enabled = dispatch(
            &handle,
            SessionCommand::SetButtonDoublePress(Some(ButtonAction::BassUp)),
        )
        .await;
        assert_eq!(
            enabled.settings.button_double_press,
            Some(DoublePressConfiguration::Action(ButtonAction::BassUp))
        );
        assert_sent(&frames, BUTTON_CONFIGURATION_COMMAND, &[0, 0, 7]);
        assert_eq!(ready(&handle).await, enabled);
        handle.close().await.expect("close virtual link");
    }

    #[tokio::test(start_paused = true)]
    async fn an_unknown_button_byte_does_not_confirm_the_disable() {
        for (fixture, offset) in [
            (A3035_STATE, A3035_BUTTON_CONFIGURATION),
            (A3040_STATE, A3040_BUTTON_CONFIGURATION),
        ] {
            let before = state_body(fixture);
            let mut unknown = before.clone();
            unknown[offset] = 0xfe;
            let (handle, frames) = start(Scripted::new(
                vec![before.clone(), before, unknown],
                Vec::new(),
            ));
            ready(&handle).await;

            let result = wait(
                handle
                    .dispatch(SessionCommand::SetButtonDoublePress(None))
                    .expect("queue the disable"),
            )
            .await;
            assert_eq!(
                result,
                Err(CommandError::ButtonConfigurationMismatch {
                    requested: None,
                    observed: None,
                })
            );
            // The unknown byte is not reported as a confirmed disable.
            assert_eq!(ready(&handle).await.settings.button_double_press, None);
            assert_sent(&frames, BUTTON_CONFIGURATION_COMMAND, &[0, 0, 0x0f]);
            handle.close().await.expect("close virtual link");
        }
    }

    #[tokio::test(start_paused = true)]
    async fn a_button_write_from_an_unknown_state_is_rejected_before_transmission() {
        for (fixture, offset) in [
            (A3035_STATE, A3035_BUTTON_CONFIGURATION),
            (A3040_STATE, A3040_BUTTON_CONFIGURATION),
        ] {
            let mut unknown = state_body(fixture);
            unknown[offset] = 0xfe;
            let (handle, frames) = start(Scripted::new(vec![unknown.clone(), unknown], Vec::new()));
            ready(&handle).await;
            assert_eq!(ready(&handle).await.settings.button_double_press, None);

            let result = wait(
                handle
                    .dispatch(SessionCommand::SetButtonDoublePress(None))
                    .expect("queue the disable"),
            )
            .await;
            assert_eq!(
                result,
                Err(CommandError::Model(
                    ModelError::InvalidButtonConfigurationWrite
                ))
            );
            assert!(
                sent_frame(&frames, BUTTON_CONFIGURATION_COMMAND).is_none(),
                "a write from an unknown button state reached the transport"
            );
            handle.close().await.expect("close virtual link");
        }
    }

    #[tokio::test(start_paused = true)]
    async fn a_contradicting_ldac_snapshot_is_not_applied() {
        let before = state_body(A3035_STATE);
        let (handle, frames) = start(Scripted::new(
            vec![before.clone(), before.clone(), before],
            vec![vec![0]],
        ));
        assert_eq!(ready(&handle).await.settings.ldac, Some(true));

        let result = wait(
            handle
                .dispatch(SessionCommand::SetLdac(false))
                .expect("queue the LDAC disable"),
        )
        .await;
        assert!(
            matches!(result, Err(CommandError::Unconfirmed(_))),
            "a contradicting snapshot was applied: {result:?}"
        );
        // The published snapshot must not claim the opposite of the confirmation.
        assert_eq!(ready(&handle).await.settings.ldac, Some(true));
        assert_sent(&frames, LDAC_COMMAND, &[0]);
        handle.close().await.expect("close virtual link");
    }

    #[tokio::test(start_paused = true)]
    async fn an_unknown_ldac_reply_does_not_confirm_the_disable() {
        let before = state_body(A3035_STATE);
        let mut off = before.clone();
        off[A3035_LDAC] = 0;
        // The dedicated 01 7F reply carries a value outside the documented 0/1
        // range; the agreeing snapshot must not turn it into a confirmation.
        let (handle, frames) = start(Scripted::new(
            vec![before.clone(), before.clone(), off],
            vec![vec![0xfe]],
        ));
        assert_eq!(ready(&handle).await.settings.ldac, Some(true));

        let result = wait(
            handle
                .dispatch(SessionCommand::SetLdac(false))
                .expect("queue the LDAC disable"),
        )
        .await;
        assert_eq!(
            result,
            Err(CommandError::LdacMismatch {
                requested: false,
                observed: None,
            }),
            "the unknown dedicated reply confirmed the disable"
        );
        // The unknown reply never becomes the published flag.
        assert_eq!(ready(&handle).await.settings.ldac, Some(true));
        assert_sent(&frames, LDAC_COMMAND, &[0]);
        handle.close().await.expect("close virtual link");
    }

    #[tokio::test(start_paused = true)]
    async fn known_ldac_flag_values_confirm_both_directions() {
        for (fixture, offset, initial, requested, reply, final_byte) in [
            (A3035_STATE, A3035_LDAC, 1, false, 0, 0),
            (A3035_STATE, A3035_LDAC, 0, true, 1, 1),
            (A3040_STATE, A3040_LDAC, 1, false, 0, 0),
            (A3040_STATE, A3040_LDAC, 0, true, 1, 1),
        ] {
            let mut before = state_body(fixture);
            before[offset] = initial;
            let mut after = before.clone();
            after[offset] = final_byte;
            let (handle, frames) = start(Scripted::new(
                vec![before.clone(), before, after],
                vec![vec![reply]],
            ));
            assert_eq!(ready(&handle).await.settings.ldac, Some(initial == 1));

            let applied = dispatch(&handle, SessionCommand::SetLdac(requested)).await;
            assert_eq!(applied.settings.ldac, Some(requested));
            assert_sent(&frames, LDAC_COMMAND, &[reply]);
            assert_sent(&frames, LDAC_STATE_COMMAND, &[]);
            handle.close().await.expect("close virtual link");
        }
    }

    #[tokio::test(start_paused = true)]
    async fn an_unknown_ldac_snapshot_does_not_confirm_the_disable() {
        for (fixture, offset) in [(A3035_STATE, A3035_LDAC), (A3040_STATE, A3040_LDAC)] {
            let mut before = state_body(fixture);
            before[offset] = 1;
            let mut unknown = before.clone();
            unknown[offset] = 0xfe;
            let (handle, frames) = start(Scripted::new(
                vec![before.clone(), before.clone(), unknown],
                vec![vec![0]],
            ));
            assert_eq!(ready(&handle).await.settings.ldac, Some(true));

            let result = wait(
                handle
                    .dispatch(SessionCommand::SetLdac(false))
                    .expect("queue the LDAC disable"),
            )
            .await;
            assert!(
                matches!(result, Err(CommandError::Unconfirmed(_))),
                "an unknown LDAC snapshot was applied: {result:?}"
            );
            // The unknown snapshot must not be published over the confirmed flag.
            assert_eq!(ready(&handle).await.settings.ldac, Some(true));
            assert_sent(&frames, LDAC_COMMAND, &[0]);
            handle.close().await.expect("close virtual link");
        }
    }

    #[tokio::test(start_paused = true)]
    async fn an_unknown_multipoint_snapshot_does_not_confirm_the_disable() {
        for (fixture, offset) in [
            (A3035_STATE, A3035_DUAL_CONNECTIONS),
            (A3040_STATE, A3040_DUAL_CONNECTIONS),
        ] {
            let mut before = state_body(fixture);
            before[offset] = 1;
            let mut unknown = before.clone();
            unknown[offset] = 0xfe;
            let (handle, frames) = start(Scripted::new(
                vec![before.clone(), before.clone(), unknown],
                Vec::new(),
            ));
            assert_eq!(ready(&handle).await.settings.dual_connections, Some(true));

            let result = wait(
                handle
                    .dispatch(SessionCommand::SetDualConnections(false))
                    .expect("queue the multipoint disable"),
            )
            .await;
            assert_eq!(
                result,
                Err(CommandError::DualConnectionsMismatch {
                    requested: false,
                    observed: None,
                }),
                "an unknown multipoint snapshot confirmed the disable"
            );
            // The unknown byte is reported as unavailable, never as a disable.
            assert_eq!(ready(&handle).await.settings.dual_connections, None);
            assert_sent(&frames, DUAL_CONNECTIONS_COMMAND, &[0]);
            handle.close().await.expect("close virtual link");
        }
    }

    #[tokio::test(start_paused = true)]
    async fn a_flag_write_from_an_unknown_state_is_rejected_before_transmission() {
        for (fixture, offset, command, rejected_command, expected) in [
            (
                A3035_STATE,
                A3035_LDAC,
                SessionCommand::SetLdac(true),
                LDAC_COMMAND,
                CommandError::Model(ModelError::InvalidLdacWrite),
            ),
            (
                A3035_STATE,
                A3035_DUAL_CONNECTIONS,
                SessionCommand::SetDualConnections(true),
                DUAL_CONNECTIONS_COMMAND,
                CommandError::Model(ModelError::InvalidDualConnectionsWrite),
            ),
            (
                A3040_STATE,
                A3040_LDAC,
                SessionCommand::SetLdac(true),
                LDAC_COMMAND,
                CommandError::Model(ModelError::InvalidLdacWrite),
            ),
            (
                A3040_STATE,
                A3040_DUAL_CONNECTIONS,
                SessionCommand::SetDualConnections(false),
                DUAL_CONNECTIONS_COMMAND,
                CommandError::Model(ModelError::InvalidDualConnectionsWrite),
            ),
        ] {
            let mut unknown = state_body(fixture);
            unknown[offset] = 0xfe;
            let (handle, frames) = start(Scripted::new(vec![unknown.clone(), unknown], Vec::new()));
            ready(&handle).await;

            assert_eq!(
                wait(handle.dispatch(command).expect("queue rejection")).await,
                Err(expected)
            );
            assert!(
                sent_frame(&frames, rejected_command).is_none(),
                "a write from an unknown flag state reached the transport"
            );
            assert!(
                sent_frame(&frames, LDAC_STATE_COMMAND).is_none(),
                "an unknown flag state triggered the dedicated confirmation"
            );
            handle.close().await.expect("close virtual link");
        }
    }

    #[tokio::test(start_paused = true)]
    async fn auto_power_off_disable_keeps_the_model_table_index() {
        for (fixture, offset) in [
            (A3035_STATE, A3035_AUTO_POWER_OFF.start),
            (A3040_STATE, A3040_AUTO_POWER_OFF.start),
        ] {
            for index in [0, 3] {
                let mut before = state_body(fixture);
                before[offset] = 1;
                before[offset + 1] = index;
                let mut after = before.clone();
                after[offset] = 0;
                let (handle, frames) = start(Scripted::new(
                    vec![before.clone(), before, after],
                    Vec::new(),
                ));
                ready(&handle).await;

                let applied = dispatch(
                    &handle,
                    SessionCommand::SetAutoPowerOff(AutoPowerOffSetting::Disabled),
                )
                .await;
                assert_eq!(
                    applied
                        .auto_power_off
                        .map(|value| (value.enabled, value.duration)),
                    Some((false, index))
                );
                assert_sent(&frames, AUTO_POWER_OFF_COMMAND, &[0, index]);
                handle.close().await.expect("close virtual link");
            }
        }
    }

    #[tokio::test(start_paused = true)]
    async fn an_unknown_auto_power_off_index_is_rejected_without_a_frame() {
        for (fixture, offset) in [
            (A3035_STATE, A3035_AUTO_POWER_OFF.start),
            (A3040_STATE, A3040_AUTO_POWER_OFF.start),
        ] {
            let mut before = state_body(fixture);
            before[offset] = 1;
            before[offset + 1] = 4;
            let (handle, frames) = start(Scripted::new(vec![before.clone(), before], Vec::new()));
            ready(&handle).await;

            let result = wait(
                handle
                    .dispatch(SessionCommand::SetAutoPowerOff(
                        AutoPowerOffSetting::Disabled,
                    ))
                    .expect("queue the disable"),
            )
            .await;
            assert_eq!(
                result,
                Err(CommandError::Model(ModelError::InvalidAutoPowerOffWrite))
            );
            assert!(
                sent_frame(&frames, AUTO_POWER_OFF_COMMAND).is_none(),
                "an unsupported auto power off index reached the transport"
            );
            handle.close().await.expect("close virtual link");
        }
    }

    /// Replays the reviewer's scenario from fixed frames: the state before the
    /// write reports `TenSeconds` and the write requests `RealTime`. Only the
    /// documented `0` read-back confirms it; an unknown `0xFE` byte is not a
    /// rate, so it cannot prove the write. The command ends as a typed mismatch
    /// with no observed limiter, and the confirmed snapshot never claims the
    /// requested value.
    #[tokio::test(start_paused = true)]
    async fn confirms_the_high_volume_refresh_rate_only_from_a_documented_read_back() {
        for (fixture, limiter) in [
            (A3035_STATE, A3035_LIMIT_HIGH_VOLUME),
            (A3040_STATE, A3040_LIMIT_HIGH_VOLUME),
        ] {
            let refresh_offset = limiter.end - 1;
            let mut before = state_body(fixture);
            before[refresh_offset] = 1; // TenSeconds

            let mut documented = before.clone();
            documented[refresh_offset] = 0; // RealTime
            let (handle, frames) = start(Scripted::new(
                vec![before.clone(), before.clone(), documented],
                Vec::new(),
            ));
            let current = ready(&handle)
                .await
                .settings
                .limit_high_volume
                .expect("the limiter is reported");
            assert_eq!(
                current.refresh_rate,
                VolumeLimitRefreshRate::TenSeconds,
                "the pre-write state reports the replayed rate"
            );
            let applied = dispatch(
                &handle,
                SessionCommand::SetLimitHighVolumeRefreshRate(VolumeLimitRefreshRate::RealTime),
            )
            .await;
            assert_eq!(
                applied.settings.limit_high_volume,
                Some(LimitHighVolume {
                    refresh_rate: VolumeLimitRefreshRate::RealTime,
                    ..current
                })
            );
            assert_sent(&frames, LIMIT_HIGH_VOLUME_REFRESH_RATE_COMMAND, &[0]);
            handle.close().await.expect("close virtual link");

            let mut unknown = before.clone();
            unknown[refresh_offset] = 0xfe;
            let (handle, frames) = start(Scripted::new(
                vec![before.clone(), before, unknown],
                Vec::new(),
            ));
            let current = ready(&handle)
                .await
                .settings
                .limit_high_volume
                .expect("the limiter is reported");
            let result = wait(
                handle
                    .dispatch(SessionCommand::SetLimitHighVolumeRefreshRate(
                        VolumeLimitRefreshRate::RealTime,
                    ))
                    .expect("queue the refresh rate"),
            )
            .await;
            assert_eq!(
                result,
                Err(CommandError::LimitHighVolumeMismatch {
                    requested: Some(LimitHighVolume {
                        refresh_rate: VolumeLimitRefreshRate::RealTime,
                        ..current
                    }),
                    observed: None,
                }),
                "an unknown refresh rate byte confirmed the write"
            );
            assert_eq!(
                ready(&handle).await.settings.limit_high_volume,
                None,
                "the unknown byte is not published as a confirmed rate"
            );
            assert_sent(&frames, LIMIT_HIGH_VOLUME_REFRESH_RATE_COMMAND, &[0]);
            handle.close().await.expect("close virtual link");
        }
    }

    #[tokio::test(start_paused = true)]
    async fn a_refresh_rate_write_from_an_unknown_state_is_rejected_before_transmission() {
        for (fixture, limiter) in [
            (A3035_STATE, A3035_LIMIT_HIGH_VOLUME),
            (A3040_STATE, A3040_LIMIT_HIGH_VOLUME),
        ] {
            let mut unknown = state_body(fixture);
            unknown[limiter.end - 1] = 0xfe;
            let (handle, frames) = start(Scripted::new(vec![unknown.clone(), unknown], Vec::new()));
            ready(&handle).await;
            assert_eq!(ready(&handle).await.settings.limit_high_volume, None);

            let result = wait(
                handle
                    .dispatch(SessionCommand::SetLimitHighVolumeRefreshRate(
                        VolumeLimitRefreshRate::RealTime,
                    ))
                    .expect("queue the rejected write"),
            )
            .await;
            assert_eq!(
                result,
                Err(CommandError::Model(ModelError::InvalidLimitHighVolumeWrite))
            );
            assert!(
                sent_frame(&frames, LIMIT_HIGH_VOLUME_REFRESH_RATE_COMMAND).is_none(),
                "a write from an unknown refresh rate state reached the transport"
            );
            handle.close().await.expect("close virtual link");
        }
    }

    /// The reviewed writes are confirmed from fixed incoming frames: the bodies
    /// are the reference state with the documented field offsets edited, and the
    /// outgoing commands are the fixed legacy frames. The virtual device that
    /// copies the write into its own snapshot is not involved.
    #[tokio::test(start_paused = true)]
    async fn confirms_the_a3035_additional_settings_from_fixed_states() {
        let reference = state_body(A3035_STATE);
        let mut disabled = reference.clone();
        disabled[A3035_BUTTON_CONFIGURATION] = 0x0f;
        let mut ldac_off = disabled.clone();
        ldac_off[A3035_LDAC] = 0;
        let mut power_off = ldac_off.clone();
        power_off[A3035_AUTO_POWER_OFF.start] = 0;
        let mut multipoint_on = power_off.clone();
        multipoint_on[A3035_DUAL_CONNECTIONS] = 1;
        let states = vec![
            reference.clone(), // initial synchronization
            reference.clone(), // the button write's ReadCurrent
            disabled.clone(),  // the button disable read-back
            disabled.clone(),  // the LDAC write's ReadCurrent
            ldac_off.clone(),  // the LDAC snapshot
            ldac_off.clone(),  // the auto power off write's ReadCurrent
            power_off.clone(), // the auto power off disable read-back
            power_off.clone(), // the dual-connections write's ReadCurrent
            multipoint_on,     // the dual-connections read-back
        ];
        let (handle, frames) = start(Scripted::new(states, vec![vec![0]]));
        ready(&handle).await;

        let applied = dispatch(&handle, SessionCommand::SetButtonDoublePress(None)).await;
        assert_eq!(
            applied.settings.button_double_press,
            Some(DoublePressConfiguration::Disabled)
        );
        assert_sent(&frames, BUTTON_CONFIGURATION_COMMAND, &[0, 0, 0x0f]);

        let applied = dispatch(&handle, SessionCommand::SetLdac(false)).await;
        assert_eq!(applied.settings.ldac, Some(false));
        assert_sent(&frames, LDAC_COMMAND, &[0]);
        assert_sent(&frames, LDAC_STATE_COMMAND, &[]);

        let applied = dispatch(
            &handle,
            SessionCommand::SetAutoPowerOff(AutoPowerOffSetting::Disabled),
        )
        .await;
        assert_eq!(
            applied.auto_power_off,
            Some(AutoPowerOff {
                enabled: false,
                duration: 2,
            })
        );
        assert_sent(&frames, AUTO_POWER_OFF_COMMAND, &[0, 2]);

        let applied = dispatch(&handle, SessionCommand::SetDualConnections(true)).await;
        assert_eq!(applied.settings.dual_connections, Some(true));
        assert_sent(&frames, DUAL_CONNECTIONS_COMMAND, &[1]);
        // A confirmed enable reads the peer list, but this responder has no
        // fixed pages, so the list stays unavailable instead of being invented.
        assert!(commands(&frames).contains(&[0x0b, 0x01]));
        assert_eq!(handle.dual_connections_peers(), None);

        handle.close().await.expect("close virtual link");
    }

    #[tokio::test(start_paused = true)]
    async fn confirms_the_a3040_button_and_ldac_from_fixed_states() {
        let reference = state_body(A3040_STATE);
        let mut disabled = reference.clone();
        disabled[A3040_BUTTON_CONFIGURATION] = 0x0f;
        let mut ldac_on = reference.clone();
        ldac_on[A3040_LDAC] = 1;
        let mut multipoint_off = ldac_on.clone();
        multipoint_off[A3040_DUAL_CONNECTIONS] = 0;
        let states = vec![
            reference.clone(), // initial synchronization
            reference.clone(), // the button disable ReadCurrent
            disabled.clone(),  // the button disable read-back
            disabled.clone(),  // the button enable ReadCurrent
            reference.clone(), // the button enable read-back
            reference.clone(), // the LDAC write's ReadCurrent
            ldac_on.clone(),   // the LDAC snapshot
            ldac_on,           // the dual-connections write's ReadCurrent
            multipoint_off,    // the dual-connections read-back
        ];
        let (handle, frames) = start(Scripted::new(states, vec![vec![1]]));
        ready(&handle).await;

        let applied = dispatch(&handle, SessionCommand::SetButtonDoublePress(None)).await;
        assert_eq!(
            applied.settings.button_double_press,
            Some(DoublePressConfiguration::Disabled)
        );
        assert_sent(&frames, BUTTON_CONFIGURATION_COMMAND, &[0, 0, 0x0f]);

        let applied = dispatch(
            &handle,
            SessionCommand::SetButtonDoublePress(Some(ButtonAction::BassUp)),
        )
        .await;
        assert_eq!(
            applied.settings.button_double_press,
            Some(DoublePressConfiguration::Action(ButtonAction::BassUp))
        );
        assert_sent(&frames, BUTTON_CONFIGURATION_COMMAND, &[0, 0, 7]);

        let applied = dispatch(&handle, SessionCommand::SetLdac(true)).await;
        assert_eq!(applied.settings.ldac, Some(true));
        assert_sent(&frames, LDAC_COMMAND, &[1]);
        assert_sent(&frames, LDAC_STATE_COMMAND, &[]);

        let applied = dispatch(&handle, SessionCommand::SetDualConnections(false)).await;
        assert_eq!(applied.settings.dual_connections, Some(false));
        assert_sent(&frames, DUAL_CONNECTIONS_COMMAND, &[0]);
        // The startup state enabled multipoint and triggered one peer read. A
        // confirmed disable drops the list and never starts another read.
        assert_eq!(
            commands(&frames)
                .iter()
                .filter(|command| **command == [0x0b, 0x01])
                .count(),
            1
        );
        assert_eq!(handle.dual_connections_peers(), None);
        handle.close().await.expect("close virtual link");
    }

    #[tokio::test(start_paused = true)]
    async fn confirms_the_remaining_a3035_settings_from_fixed_states() {
        let applied = confirms_fixed_write(
            A3035_STATE,
            SOUND_MODE_COMMAND,
            &[0x02, 0x51, 0x02, 0x00, 0x01, 0x05],
            &[
                (A3035_SOUND_MODE_FIELDS.start, 2),
                (A3035_SOUND_MODE_FIELDS.start + 2, 2),
            ],
            SessionCommand::SetAmbientSoundMode(SoundMode::Normal),
        )
        .await;
        assert_eq!(applied.sound_mode, Some(SoundMode::Normal));

        let cycle = AmbientSoundModeCycle {
            noise_canceling: false,
            transparency: true,
            normal: true,
        };
        let applied = confirms_fixed_write(
            A3035_STATE,
            SOUND_MODE_CYCLE_COMMAND,
            &[0x06],
            &[(A3035_SOUND_MODE_CYCLE, 0x06)],
            SessionCommand::SetAmbientSoundModeCycle(cycle),
        )
        .await;
        assert_eq!(applied.settings.ambient_sound_mode_cycle, Some(cycle));

        let applied = confirms_fixed_write(
            A3035_STATE,
            LIMIT_HIGH_VOLUME_COMMAND,
            &[1, 85],
            &[
                (A3035_LIMIT_HIGH_VOLUME.start, 1),
                (A3035_LIMIT_HIGH_VOLUME.start + 1, 85),
            ],
            SessionCommand::SetLimitHighVolume {
                enabled: true,
                db_limit: 85,
            },
        )
        .await;
        assert_eq!(
            applied.settings.limit_high_volume,
            Some(LimitHighVolume {
                enabled: true,
                db_limit: 85,
                refresh_rate: VolumeLimitRefreshRate::RealTime,
            })
        );

        let applied = confirms_fixed_write(
            A3035_STATE,
            LIMIT_HIGH_VOLUME_REFRESH_RATE_COMMAND,
            &[1],
            &[(A3035_LIMIT_HIGH_VOLUME.start + 2, 1)],
            SessionCommand::SetLimitHighVolumeRefreshRate(VolumeLimitRefreshRate::TenSeconds),
        )
        .await;
        assert_eq!(
            applied.settings.limit_high_volume,
            Some(LimitHighVolume {
                enabled: false,
                db_limit: 90,
                refresh_rate: VolumeLimitRefreshRate::TenSeconds,
            })
        );

        let applied = confirms_fixed_write(
            A3035_STATE,
            VOICE_PROMPT_COMMAND,
            &[0],
            &[(A3035_VOICE_PROMPT, 0)],
            SessionCommand::SetVoicePrompt(false),
        )
        .await;
        assert_eq!(applied.settings.voice_prompt, Some(false));

        let applied = confirms_fixed_write(
            A3035_STATE,
            PROMPT_COMMAND,
            &[0],
            &[(A3035_BATTERY_ALERT, 0)],
            SessionCommand::SetBatteryAlert(false),
        )
        .await;
        assert_eq!(applied.settings.battery_alert, Some(false));

        let applied = confirms_fixed_write(
            A3035_STATE,
            AUTO_PLAY_PAUSE_COMMAND,
            &[0],
            &[(A3035_AUTO_PLAY_PAUSE, 0)],
            SessionCommand::SetAutoPlayPause(false),
        )
        .await;
        assert_eq!(applied.settings.auto_play_pause, Some(false));
    }

    #[tokio::test(start_paused = true)]
    async fn confirms_the_remaining_a3040_settings_from_fixed_states() {
        let applied = confirms_fixed_write(
            A3040_STATE,
            SOUND_MODE_COMMAND,
            &[0x02, 0x50, 0x00, 0x01, 0x00, 0x05],
            &[(A3040_SOUND_MODE_FIELDS.start, 2)],
            SessionCommand::SetAmbientSoundMode(SoundMode::Normal),
        )
        .await;
        assert_eq!(applied.sound_mode, Some(SoundMode::Normal));

        let cycle = AmbientSoundModeCycle {
            noise_canceling: true,
            transparency: false,
            normal: true,
        };
        let applied = confirms_fixed_write(
            A3040_STATE,
            SOUND_MODE_CYCLE_COMMAND,
            &[0x05],
            &[(A3040_SOUND_MODE_CYCLE, 0x05)],
            SessionCommand::SetAmbientSoundModeCycle(cycle),
        )
        .await;
        assert_eq!(applied.settings.ambient_sound_mode_cycle, Some(cycle));

        let applied = confirms_fixed_write(
            A3040_STATE,
            LIMIT_HIGH_VOLUME_COMMAND,
            &[1, 90],
            &[
                (A3040_LIMIT_HIGH_VOLUME.start, 1),
                (A3040_LIMIT_HIGH_VOLUME.start + 1, 90),
            ],
            SessionCommand::SetLimitHighVolume {
                enabled: true,
                db_limit: 90,
            },
        )
        .await;
        assert_eq!(
            applied.settings.limit_high_volume,
            Some(LimitHighVolume {
                enabled: true,
                db_limit: 90,
                refresh_rate: VolumeLimitRefreshRate::RealTime,
            })
        );

        let applied = confirms_fixed_write(
            A3040_STATE,
            VOICE_PROMPT_COMMAND,
            &[0],
            &[(A3040_VOICE_PROMPT, 0)],
            SessionCommand::SetVoicePrompt(false),
        )
        .await;
        assert_eq!(applied.settings.voice_prompt, Some(false));

        let applied = confirms_fixed_write(
            A3040_STATE,
            PROMPT_COMMAND,
            &[0],
            &[(A3040_LOW_BATTERY_PROMPT, 0)],
            SessionCommand::SetLowBatteryPrompt(false),
        )
        .await;
        assert_eq!(applied.settings.low_battery_prompt, Some(false));
    }

    /// The A3035 custom curve is confirmed from fixed frames: the after state is
    /// the reference `01 01` body with only the documented preset and band
    /// offsets edited, so the confirmation does not depend on the virtual device
    /// that copies the write into its own snapshot.
    #[tokio::test(start_paused = true)]
    async fn confirms_the_a3035_custom_equalizer_from_fixed_states() {
        let after = equalizer_after_state(
            A3035_STATE,
            A3035_EQUALIZER_PRESET,
            A3035_EQUALIZER_BANDS,
            A3035_CUSTOM_CURVE,
        );
        let applied = confirms_fixed_state(
            A3035_STATE,
            &after,
            EQUALIZER_COMMAND,
            A3035_CUSTOM_EQUALIZER_BODY,
            quick_preset_equalizer(A3035_CUSTOM_CURVE),
        )
        .await;
        assert_eq!(applied.equalizer, Some(A3035_CUSTOM_CURVE));
    }

    /// The A3040 custom curve is confirmed from fixed frames: the after state is
    /// the reference `01 01` body with only the documented preset and band
    /// offsets edited, so the confirmation does not depend on the virtual device
    /// that copies the write into its own snapshot.
    #[tokio::test(start_paused = true)]
    async fn confirms_the_a3040_custom_equalizer_from_fixed_states() {
        let after = equalizer_after_state(
            A3040_STATE,
            A3040_EQUALIZER_PRESET,
            A3040_EQUALIZER_BANDS,
            A3040_CUSTOM_CURVE,
        );
        let applied = confirms_fixed_state(
            A3040_STATE,
            &after,
            EQUALIZER_COMMAND,
            A3040_CUSTOM_EQUALIZER_BODY,
            quick_preset_equalizer(A3040_CUSTOM_CURVE),
        )
        .await;
        assert_eq!(applied.equalizer, Some(A3040_CUSTOM_CURVE));
    }

    /// The acknowledgement alone never confirms the curve: replaying the
    /// reference state as the read-back leaves the write unconfirmed, which is
    /// why the fixed after-state above is the evidence.
    #[tokio::test(start_paused = true)]
    async fn an_unchanged_fixed_state_does_not_confirm_the_equalizer_write() {
        let reference = state_body(A3035_STATE);
        let (handle, frames) = start(Scripted::new(
            vec![reference.clone(), reference.clone(), reference],
            Vec::new(),
        ));
        ready(&handle).await;
        let error = wait(
            handle
                .dispatch(quick_preset_equalizer(A3035_CUSTOM_CURVE))
                .expect("queue the custom curve"),
        )
        .await
        .expect_err("the unedited reference state never confirms the curve");
        assert!(
            matches!(
                error,
                CommandError::PresetMismatch {
                    field: PresetFieldMismatch::Equalizer { requested, .. },
                    ..
                } if requested == A3035_CUSTOM_CURVE
            ),
            "unexpected confirmation failure: {error:?}"
        );
        assert_sent(&frames, EQUALIZER_COMMAND, A3035_CUSTOM_EQUALIZER_BODY);
        handle.close().await.expect("close virtual link");
    }

    /// Confirms one write from the reference state and a copy edited at the
    /// documented offsets; the incoming frames are fixed, not echoed writes.
    async fn confirms_fixed_write(
        fixture: &[u8],
        command: [u8; 2],
        body: &[u8],
        edits: &[(usize, u8)],
        request: SessionCommand,
    ) -> DeviceState {
        let before = state_body(fixture);
        let mut after = before.clone();
        for (offset, value) in edits {
            after[*offset] = *value;
        }
        confirms_fixed_state(fixture, &after, command, body, request).await
    }

    /// Serves the reference state, then the fixed after state, and returns the
    /// confirmed write result. Neither incoming frame echoes the write.
    async fn confirms_fixed_state(
        fixture: &[u8],
        after: &[u8],
        command: [u8; 2],
        body: &[u8],
        request: SessionCommand,
    ) -> DeviceState {
        let before = state_body(fixture);
        let (handle, frames) = start(Scripted::new(
            vec![before.clone(), before, after.to_vec()],
            Vec::new(),
        ));
        ready(&handle).await;
        let applied = dispatch(&handle, request).await;
        assert_sent(&frames, command, body);
        handle.close().await.expect("close virtual link");
        applied
    }

    /// Copies the reference state and writes the requested curve only at the
    /// documented preset and band offsets of the captured `01 01` layout.
    fn equalizer_after_state(
        fixture: &[u8],
        preset: std::ops::Range<usize>,
        bands: std::ops::Range<usize>,
        setting: EqualizerSetting,
    ) -> Vec<u8> {
        let mut after = state_body(fixture);
        after[preset].copy_from_slice(&setting.preset_id.to_le_bytes());
        for (offset, gain) in bands.zip(setting.volume_adjustments) {
            after[offset] = (gain - openscl4_models::EQUALIZER_MIN_GAIN) as u8;
        }
        after
    }

    fn quick_preset_equalizer(setting: EqualizerSetting) -> SessionCommand {
        SessionCommand::ApplyQuickPreset(QuickPresetValues {
            equalizer: Some(setting),
            ..QuickPresetValues::default()
        })
    }

    #[tokio::test(start_paused = true)]
    async fn reads_the_a3040_peer_list_and_publishes_only_connection_flags() {
        let (handle, frames) = start(Replay(VecDeque::from([
            (request(IDENTITY, &[]), None),
            (
                request(STATE_COMMAND, &[]),
                Some(inbound(STATE_COMMAND, &state_body(A3040_STATE))),
            ),
            (
                request(PEERS_COMMAND, &[]),
                Some(peer_pages(&[PEERS_PAGE_1, PEERS_PAGE_2])),
            ),
        ])));
        let state = ready(&handle).await;
        assert_eq!(state.settings.dual_connections, Some(true));
        let peers = handle
            .dual_connections_peers()
            .expect("the enabled flag starts the conditional peer read");
        assert_eq!(
            peers.iter().map(|peer| peer.connected).collect::<Vec<_>>(),
            PEER_FLAGS
        );
        assert_peer_identifiers_absent(&format!("{peers:?}"));
        assert_peer_identifiers_absent(&format!("{state:?}"));
        handle.close().await.expect("close replay link");

        assert_eq!(
            commands(&frames),
            vec![IDENTITY, STATE_COMMAND, PEERS_COMMAND],
            "the peer list is read once, only for a model that reports it"
        );
    }

    #[tokio::test(start_paused = true)]
    async fn skips_the_peer_read_when_multipoint_is_disabled() {
        let (handle, frames) = start(Replay(VecDeque::from([
            (request(IDENTITY, &[]), None),
            (
                request(STATE_COMMAND, &[]),
                Some(inbound(STATE_COMMAND, &state_body(A3035_STATE))),
            ),
        ])));
        let state = ready(&handle).await;
        assert_eq!(state.settings.dual_connections, Some(false));
        assert_eq!(
            handle.dual_connections_peers(),
            None,
            "a disabled flag never starts the peer read"
        );
        handle.close().await.expect("close replay link");
        assert!(
            !commands(&frames).contains(&PEERS_COMMAND),
            "no peer-list request without the enabled flag"
        );
    }

    #[tokio::test(start_paused = true)]
    async fn collects_peer_pages_at_their_reported_position_in_any_order() {
        for pages in [
            vec![PEERS_PAGE_2, PEERS_PAGE_1],
            vec![PEERS_PAGE_1, PEERS_PAGE_1, PEERS_PAGE_2],
            vec![PEERS_PAGE_1, PEERS_PAGE_2, PEERS_PAGE_2],
        ] {
            let (handle, _) = start(Replay(VecDeque::from([
                (request(IDENTITY, &[]), None),
                (
                    request(STATE_COMMAND, &[]),
                    Some(inbound(STATE_COMMAND, &state_body(A3040_STATE))),
                ),
                (request(PEERS_COMMAND, &[]), Some(peer_pages(&pages))),
            ])));
            ready(&handle).await;
            assert_eq!(
                peer_flags(&handle),
                Some(PEER_FLAGS.to_vec()),
                "pages {pages:?}"
            );
            handle.close().await.expect("close replay link");
        }
    }

    #[tokio::test(start_paused = true)]
    async fn ignores_a_peer_page_with_a_different_page_count_or_unknown_layout() {
        let inconsistent = inbound(
            PEERS_COMMAND,
            &[3, 2, 0x28, 0x01, 0x02, 0x11, 0x22, 0x33, 0x44, 0x55],
        );
        let mut unknown = vec![0x28, 0x01];
        unknown.extend_from_slice(&[0x02, 0x11, 0x22, 0x33, 0x44, 0x55]);
        let unknown = inbound(PEERS_COMMAND, &unknown);
        let mut replies = Vec::new();
        replies.extend_from_slice(PEERS_PAGE_1);
        replies.extend_from_slice(&inconsistent);
        replies.extend_from_slice(&unknown);
        replies.extend_from_slice(PEERS_PAGE_2);
        let (handle, _) = start(Replay(VecDeque::from([
            (request(IDENTITY, &[]), None),
            (
                request(STATE_COMMAND, &[]),
                Some(inbound(STATE_COMMAND, &state_body(A3040_STATE))),
            ),
            (request(PEERS_COMMAND, &[]), Some(Bytes::from(replies))),
        ])));
        ready(&handle).await;
        assert_eq!(
            peer_flags(&handle),
            Some(PEER_FLAGS.to_vec()),
            "a conflicting page is ignored, not merged"
        );
        handle.close().await.expect("close replay link");
    }

    #[tokio::test(start_paused = true)]
    async fn an_incomplete_peer_page_sequence_publishes_no_list() {
        let (handle, frames) = start(Replay(VecDeque::from([
            (request(IDENTITY, &[]), None),
            (
                request(STATE_COMMAND, &[]),
                Some(inbound(STATE_COMMAND, &state_body(A3040_STATE))),
            ),
            (
                request(PEERS_COMMAND, &[]),
                Some(Bytes::from_static(PEERS_PAGE_1)),
            ),
        ])));
        // The identity fallback holds one reply timeout and the partial page
        // sequence waits the legacy multi-response deadline (5 s) before the
        // list is abandoned, so the state is confirmed after both.
        let view = tokio::time::timeout(Duration::from_secs(7), handle.confirmed_view())
            .await
            .expect("sync deadline")
            .expect("confirmed state");
        let ConnectionState::Ready(_) = view.connection else {
            panic!("expected a confirmed state");
        };
        assert_eq!(
            handle.dual_connections_peers(),
            None,
            "an incomplete page sequence never publishes a partial list"
        );
        handle.close().await.expect("close replay link");
        assert_eq!(commands(&frames).len(), 3);
    }

    #[tokio::test(start_paused = true)]
    async fn refreshes_the_peer_list_after_a_confirmed_enable() {
        let disabled = state_body(A3035_STATE);
        let mut enabled = disabled.clone();
        enabled[A3035_DUAL_CONNECTIONS] = 1;
        let (handle, frames) = start(Replay(VecDeque::from([
            (request(IDENTITY, &[]), None),
            (
                request(STATE_COMMAND, &[]),
                Some(inbound(STATE_COMMAND, &disabled)),
            ),
            (
                request(STATE_COMMAND, &[]),
                Some(inbound(STATE_COMMAND, &disabled)),
            ),
            (
                request(DUAL_CONNECTIONS_COMMAND, &[1]),
                Some(inbound(DUAL_CONNECTIONS_COMMAND, &[])),
            ),
            (
                request(STATE_COMMAND, &[]),
                Some(inbound(STATE_COMMAND, &enabled)),
            ),
            (
                request(PEERS_COMMAND, &[]),
                Some(peer_pages(&[PEERS_PAGE_1, PEERS_PAGE_2])),
            ),
        ])));
        ready(&handle).await;
        assert_eq!(handle.dual_connections_peers(), None);

        let applied = dispatch(&handle, SessionCommand::SetDualConnections(true)).await;
        assert_eq!(applied.settings.dual_connections, Some(true));
        assert_sent(&frames, DUAL_CONNECTIONS_COMMAND, &[1]);
        assert_eq!(
            peer_flags(&handle),
            Some(PEER_FLAGS.to_vec()),
            "the confirmed enable reports after the refreshed list is read"
        );
        handle.close().await.expect("close replay link");
    }

    #[tokio::test(start_paused = true)]
    async fn drops_the_peer_list_after_a_confirmed_disable() {
        let enabled = state_body(A3040_STATE);
        let mut disabled = enabled.clone();
        disabled[A3040_DUAL_CONNECTIONS] = 0;
        let (handle, frames) = start(Replay(VecDeque::from([
            (request(IDENTITY, &[]), None),
            (
                request(STATE_COMMAND, &[]),
                Some(inbound(STATE_COMMAND, &enabled)),
            ),
            (
                request(PEERS_COMMAND, &[]),
                Some(peer_pages(&[PEERS_PAGE_1, PEERS_PAGE_2])),
            ),
            (
                request(STATE_COMMAND, &[]),
                Some(inbound(STATE_COMMAND, &enabled)),
            ),
            (
                request(DUAL_CONNECTIONS_COMMAND, &[0]),
                Some(inbound(DUAL_CONNECTIONS_COMMAND, &[])),
            ),
            (
                request(STATE_COMMAND, &[]),
                Some(inbound(STATE_COMMAND, &disabled)),
            ),
        ])));
        ready(&handle).await;
        assert_eq!(peer_flags(&handle), Some(PEER_FLAGS.to_vec()));

        let applied = dispatch(&handle, SessionCommand::SetDualConnections(false)).await;
        assert_eq!(applied.settings.dual_connections, Some(false));
        assert_eq!(
            handle.dual_connections_peers(),
            None,
            "the list of the previous multipoint session is dropped"
        );
        handle.close().await.expect("close replay link");
        assert_eq!(
            commands(&frames)
                .iter()
                .filter(|command| **command == PEERS_COMMAND)
                .count(),
            1,
            "a disable never starts another peer read"
        );
    }

    #[tokio::test(start_paused = true)]
    async fn forgets_a_peer_and_confirms_it_from_a_fresh_list() {
        let (handle, frames) = start(Replay(VecDeque::from([
            (request(IDENTITY, &[]), None),
            (
                request(STATE_COMMAND, &[]),
                Some(inbound(STATE_COMMAND, &state_body(A3040_STATE))),
            ),
            (
                request(PEERS_COMMAND, &[]),
                Some(peer_pages(&[PEERS_PAGE_1, PEERS_PAGE_2])),
            ),
            (
                request(FORGET_COMMAND, &PEER_ADDRESSES[1]),
                Some(inbound(FORGET_COMMAND, &[])),
            ),
            (
                request(PEERS_COMMAND, &[]),
                Some(Bytes::from_static(PEERS_AFTER_FORGET)),
            ),
        ])));
        ready(&handle).await;
        assert_eq!(peer_flags(&handle), Some(PEER_FLAGS.to_vec()));

        let applied = dispatch(
            &handle,
            SessionCommand::ForgetPeer {
                id: peer_id(&handle, 1),
            },
        )
        .await;
        assert_eq!(applied.settings.dual_connections, Some(true));
        assert_eq!(
            peer_flags(&handle),
            Some(vec![true]),
            "the re-read list confirms the removed position"
        );
        handle.close().await.expect("close replay link");
        assert_sent(&frames, FORGET_COMMAND, &PEER_ADDRESSES[1]);
    }

    #[tokio::test(start_paused = true)]
    async fn forget_checks_the_list_when_the_ack_is_missing() {
        let (handle, _) = start(Replay(VecDeque::from([
            (request(IDENTITY, &[]), None),
            (
                request(STATE_COMMAND, &[]),
                Some(inbound(STATE_COMMAND, &state_body(A3040_STATE))),
            ),
            (
                request(PEERS_COMMAND, &[]),
                Some(peer_pages(&[PEERS_PAGE_1, PEERS_PAGE_2])),
            ),
            (request(FORGET_COMMAND, &PEER_ADDRESSES[1]), None),
            (
                request(PEERS_COMMAND, &[]),
                Some(Bytes::from_static(PEERS_AFTER_FORGET)),
            ),
        ])));
        ready(&handle).await;

        let applied = dispatch(
            &handle,
            SessionCommand::ForgetPeer {
                id: peer_id(&handle, 1),
            },
        )
        .await;
        assert_eq!(applied.settings.dual_connections, Some(true));
        assert_eq!(
            peer_flags(&handle),
            Some(vec![true]),
            "a missing acknowledgement is replaced by the independent list read"
        );
        handle.close().await.expect("close replay link");
    }

    #[tokio::test(start_paused = true)]
    async fn forget_reports_a_mismatch_when_a_different_peer_is_listed() {
        // Both fixture peers report the same connection flag, so only the
        // retained identifiers can tell the lists apart. Removing position one
        // and then reading a list that only holds position zero must not be
        // reported as applied even though both published flags are `true`.
        let mut wrong = vec![1, 1];
        wrong.extend_from_slice(&PEERS_PAGE_2[11..PEERS_PAGE_2.len() - 1]);
        let (handle, _) = start(Replay(VecDeque::from([
            (request(IDENTITY, &[]), None),
            (
                request(STATE_COMMAND, &[]),
                Some(inbound(STATE_COMMAND, &state_body(A3040_STATE))),
            ),
            (
                request(PEERS_COMMAND, &[]),
                Some(peer_pages(&[PEERS_PAGE_1, PEERS_PAGE_2])),
            ),
            (
                request(FORGET_COMMAND, &PEER_ADDRESSES[1]),
                Some(inbound(FORGET_COMMAND, &[])),
            ),
            (
                request(PEERS_COMMAND, &[]),
                Some(inbound(PEERS_COMMAND, &wrong)),
            ),
        ])));
        ready(&handle).await;

        let result = wait(
            handle
                .dispatch(SessionCommand::ForgetPeer {
                    id: peer_id(&handle, 1),
                })
                .expect("queue the forget"),
        )
        .await;
        assert_eq!(
            result,
            Err(CommandError::PeerListMismatch {
                position: 1,
                expected: 1,
                observed: 1,
            })
        );
        assert_eq!(
            peer_flags(&handle),
            Some(vec![true]),
            "the device's re-read list is published, but it is not the expected one"
        );
        handle.close().await.expect("close replay link");
    }

    #[tokio::test(start_paused = true)]
    async fn forget_reports_a_mismatch_when_the_peer_is_still_listed() {
        let (handle, _) = start(Replay(VecDeque::from([
            (request(IDENTITY, &[]), None),
            (
                request(STATE_COMMAND, &[]),
                Some(inbound(STATE_COMMAND, &state_body(A3040_STATE))),
            ),
            (
                request(PEERS_COMMAND, &[]),
                Some(peer_pages(&[PEERS_PAGE_1, PEERS_PAGE_2])),
            ),
            (
                request(FORGET_COMMAND, &PEER_ADDRESSES[1]),
                Some(inbound(FORGET_COMMAND, &[])),
            ),
            (
                request(PEERS_COMMAND, &[]),
                Some(peer_pages(&[PEERS_PAGE_1, PEERS_PAGE_2])),
            ),
        ])));
        ready(&handle).await;

        let result = wait(
            handle
                .dispatch(SessionCommand::ForgetPeer {
                    id: peer_id(&handle, 1),
                })
                .expect("queue the forget"),
        )
        .await;
        assert_eq!(
            result,
            Err(CommandError::PeerListMismatch {
                position: 1,
                expected: 1,
                observed: 2,
            })
        );
        assert_eq!(
            peer_flags(&handle),
            Some(PEER_FLAGS.to_vec()),
            "the device's re-read list stays the source of truth"
        );
        handle.close().await.expect("close replay link");
    }

    #[tokio::test(start_paused = true)]
    async fn forget_is_unconfirmed_when_the_list_cannot_be_re_read() {
        let (handle, _) = start(Replay(VecDeque::from([
            (request(IDENTITY, &[]), None),
            (
                request(STATE_COMMAND, &[]),
                Some(inbound(STATE_COMMAND, &state_body(A3040_STATE))),
            ),
            (
                request(PEERS_COMMAND, &[]),
                Some(peer_pages(&[PEERS_PAGE_1, PEERS_PAGE_2])),
            ),
            (
                request(FORGET_COMMAND, &PEER_ADDRESSES[1]),
                Some(inbound(FORGET_COMMAND, &[])),
            ),
            (
                request(PEERS_COMMAND, &[]),
                Some(Bytes::from_static(PEERS_PAGE_1)),
            ),
        ])));
        ready(&handle).await;

        let result = wait(
            handle
                .dispatch(SessionCommand::ForgetPeer {
                    id: peer_id(&handle, 1),
                })
                .expect("queue the forget"),
        )
        .await;
        assert!(matches!(
            result,
            Err(CommandError::Unconfirmed(
                openscl4_session::SessionError::Timeout(openscl4_session::IoStage::Receive)
            ))
        ));
        assert_eq!(handle.dual_connections_peers(), None);
        handle.close().await.expect("close replay link");
    }

    #[tokio::test(start_paused = true)]
    async fn peer_actions_are_rejected_before_transmission_without_a_confirmed_list() {
        let (handle, frames) = start(Replay(VecDeque::from([
            (request(IDENTITY, &[]), None),
            (
                request(STATE_COMMAND, &[]),
                Some(inbound(STATE_COMMAND, &state_body(A3035_STATE))),
            ),
        ])));
        ready(&handle).await;
        assert_eq!(
            handle
                .dispatch(SessionCommand::ForgetPeer {
                    id: unlisted_peer_id(),
                })
                .err(),
            Some(DispatchError::PeerListUnavailable)
        );
        // Legacy sends connect and disconnect without a response and no
        // measured acknowledgement contract exists, so the session refuses.
        for command in [
            SessionCommand::ConnectPeer {
                id: unlisted_peer_id(),
            },
            SessionCommand::DisconnectPeer {
                id: unlisted_peer_id(),
            },
        ] {
            assert_eq!(
                handle.dispatch(command).err(),
                Some(DispatchError::UnconfirmedPeerAction)
            );
        }
        handle.close().await.expect("close replay link");
        assert!(
            !commands(&frames)
                .iter()
                .any(|command| matches!(command, [0x0b, 0x81..=0x83]))
        );
    }

    #[tokio::test(start_paused = true)]
    async fn a_forget_with_an_unlisted_peer_id_is_rejected() {
        let (handle, frames) = start(Replay(VecDeque::from([
            (request(IDENTITY, &[]), None),
            (
                request(STATE_COMMAND, &[]),
                Some(inbound(STATE_COMMAND, &state_body(A3040_STATE))),
            ),
            (
                request(PEERS_COMMAND, &[]),
                Some(peer_pages(&[PEERS_PAGE_1, PEERS_PAGE_2])),
            ),
        ])));
        ready(&handle).await;
        assert_eq!(
            handle
                .dispatch(SessionCommand::ForgetPeer {
                    id: unlisted_peer_id(),
                })
                .err(),
            Some(DispatchError::PeerNotFound)
        );
        handle.close().await.expect("close replay link");
        assert!(!commands(&frames).contains(&FORGET_COMMAND));
    }

    #[tokio::test(start_paused = true)]
    async fn a_forget_built_from_an_older_list_removes_its_own_peer_after_a_shift() {
        // The reviewer scenario: the displayed list was [A, B, C] and the
        // caller built the command for B from it. Forgetting A first shifts B
        // into position zero; the queued B command must still remove B, not the
        // C that inherited its old position.
        let a = [0x02, 0x00, 0x00, 0x00, 0x00, 0x01];
        let b = [0x02, 0x00, 0x00, 0x00, 0x00, 0x02];
        let c = [0x02, 0x00, 0x00, 0x00, 0x00, 0x03];
        let connected = |address: [u8; 6]| (address, true);
        let (handle, frames) = start(Replay(VecDeque::from([
            (request(IDENTITY, &[]), None),
            (
                request(STATE_COMMAND, &[]),
                Some(inbound(STATE_COMMAND, &state_body(A3040_STATE))),
            ),
            (
                request(PEERS_COMMAND, &[]),
                Some(peer_page(&[connected(a), connected(b), connected(c)])),
            ),
            (
                request(FORGET_COMMAND, &a),
                Some(inbound(FORGET_COMMAND, &[])),
            ),
            (
                request(PEERS_COMMAND, &[]),
                Some(peer_page(&[connected(b), connected(c)])),
            ),
            (
                request(FORGET_COMMAND, &b),
                Some(inbound(FORGET_COMMAND, &[])),
            ),
            (
                request(PEERS_COMMAND, &[]),
                Some(peer_page(&[connected(c)])),
            ),
        ])));
        ready(&handle).await;
        let displayed_a = peer_id(&handle, 0);
        let displayed_b = peer_id(&handle, 1);

        let first = handle
            .dispatch(SessionCommand::ForgetPeer { id: displayed_a })
            .expect("queue the first forget");
        // Built from the same displayed list, before the first command ran.
        let second = handle
            .dispatch(SessionCommand::ForgetPeer { id: displayed_b })
            .expect("queue the second forget");

        assert!(matches!(wait(first).await, Ok(CommandOutcome::Applied(_))));
        assert!(
            matches!(wait(second).await, Ok(CommandOutcome::Applied(_))),
            "the shifted peer is still addressable by its identity"
        );
        assert_eq!(
            peer_flags(&handle),
            Some(vec![true]),
            "the list keeps only C; B was the removed peer"
        );
        assert_eq!(
            forget_bodies(&frames),
            vec![a.to_vec(), b.to_vec()],
            "both commands addressed the peer they were built for"
        );
        handle.close().await.expect("close replay link");
    }

    #[tokio::test(start_paused = true)]
    async fn a_stale_peer_id_is_refused_without_a_frame() {
        // The identity of a peer that was already forgotten is no longer in the
        // confirmed list, so a command built from the older list is rejected
        // before it can address whichever peer now occupies its position.
        let a = [0x02, 0x00, 0x00, 0x00, 0x00, 0x01];
        let b = [0x02, 0x00, 0x00, 0x00, 0x00, 0x02];
        let c = [0x02, 0x00, 0x00, 0x00, 0x00, 0x03];
        let connected = |address: [u8; 6]| (address, true);
        let (handle, frames) = start(Replay(VecDeque::from([
            (request(IDENTITY, &[]), None),
            (
                request(STATE_COMMAND, &[]),
                Some(inbound(STATE_COMMAND, &state_body(A3040_STATE))),
            ),
            (
                request(PEERS_COMMAND, &[]),
                Some(peer_page(&[connected(a), connected(b), connected(c)])),
            ),
            (
                request(FORGET_COMMAND, &a),
                Some(inbound(FORGET_COMMAND, &[])),
            ),
            (
                request(PEERS_COMMAND, &[]),
                Some(peer_page(&[connected(b), connected(c)])),
            ),
        ])));
        ready(&handle).await;
        let stale = peer_id(&handle, 0);

        let applied = dispatch(&handle, SessionCommand::ForgetPeer { id: stale }).await;
        assert_eq!(applied.settings.dual_connections, Some(true));
        assert_eq!(peer_flags(&handle), Some(vec![true, true]));

        assert_eq!(
            handle
                .dispatch(SessionCommand::ForgetPeer { id: stale })
                .err(),
            Some(DispatchError::PeerNotFound),
            "the removed peer id is no longer in the confirmed list"
        );
        assert_eq!(
            forget_bodies(&frames),
            vec![a.to_vec()],
            "the refused stale command sends no forget frame"
        );
        assert_eq!(
            peer_flags(&handle),
            Some(vec![true, true]),
            "B and C are untouched"
        );
        handle.close().await.expect("close replay link");
    }

    #[tokio::test(start_paused = true)]
    async fn a_list_shift_between_the_snapshot_and_dispatch_never_forgets_another_peer() {
        // The caller captured C while the list was [A, B, C]. A refresh before
        // the command reaches dispatch leaves [B, C]; C now sits in B's old
        // position, and the identity must still remove C rather than B.
        let a = [0x02, 0x00, 0x00, 0x00, 0x00, 0x01];
        let b = [0x02, 0x00, 0x00, 0x00, 0x00, 0x02];
        let c = [0x02, 0x00, 0x00, 0x00, 0x00, 0x03];
        let connected = |address: [u8; 6]| (address, true);
        let (handle, frames) = start(Replay(VecDeque::from([
            (request(IDENTITY, &[]), None),
            (
                request(STATE_COMMAND, &[]),
                Some(inbound(STATE_COMMAND, &state_body(A3040_STATE))),
            ),
            (
                request(PEERS_COMMAND, &[]),
                Some(peer_page(&[connected(a), connected(b), connected(c)])),
            ),
            (
                request(FORGET_COMMAND, &a),
                Some(inbound(FORGET_COMMAND, &[])),
            ),
            (
                request(PEERS_COMMAND, &[]),
                Some(peer_page(&[connected(b), connected(c)])),
            ),
            (
                request(FORGET_COMMAND, &c),
                Some(inbound(FORGET_COMMAND, &[])),
            ),
            (
                request(PEERS_COMMAND, &[]),
                Some(peer_page(&[connected(b)])),
            ),
        ])));
        ready(&handle).await;
        let captured_a = peer_id(&handle, 0);
        let captured_c = peer_id(&handle, 2);

        // The first forget refreshes the published list before the command for
        // the captured identity is dispatched.
        let applied = dispatch(&handle, SessionCommand::ForgetPeer { id: captured_a }).await;
        assert_eq!(applied.settings.dual_connections, Some(true));
        assert_eq!(peer_flags(&handle), Some(vec![true, true]));

        let applied = dispatch(&handle, SessionCommand::ForgetPeer { id: captured_c }).await;
        assert_eq!(applied.settings.dual_connections, Some(true));
        assert_eq!(
            peer_flags(&handle),
            Some(vec![true]),
            "B survives in the shifted list; the removed peer is C"
        );
        assert_eq!(
            forget_bodies(&frames),
            vec![a.to_vec(), c.to_vec()],
            "the shifted list never redirects the command to B"
        );
        handle.close().await.expect("close replay link");
    }

    #[tokio::test(start_paused = true)]
    async fn a_queued_forget_of_a_peer_gone_after_a_refresh_is_rejected() {
        // The forget was admitted while the list still held B. A confirmed
        // toggle refresh before the queued command runs, and the refreshed list
        // no longer holds B: the execution-time check must reject the command
        // instead of following the position a different peer might own now.
        let a = [0x02, 0x00, 0x00, 0x00, 0x00, 0x01];
        let b = [0x02, 0x00, 0x00, 0x00, 0x00, 0x02];
        let c = [0x02, 0x00, 0x00, 0x00, 0x00, 0x03];
        let state = state_body(A3040_STATE);
        let connected = |address: [u8; 6]| (address, true);
        let (handle, frames) = start(Replay(VecDeque::from([
            (request(IDENTITY, &[]), None),
            (
                request(STATE_COMMAND, &[]),
                Some(inbound(STATE_COMMAND, &state)),
            ),
            (
                request(PEERS_COMMAND, &[]),
                Some(peer_page(&[connected(a), connected(b), connected(c)])),
            ),
            // The confirmed toggle writes the flag again and re-reads the list
            // without B.
            (
                request(STATE_COMMAND, &[]),
                Some(inbound(STATE_COMMAND, &state)),
            ),
            (
                request(DUAL_CONNECTIONS_COMMAND, &[1]),
                Some(inbound(DUAL_CONNECTIONS_COMMAND, &[])),
            ),
            (
                request(STATE_COMMAND, &[]),
                Some(inbound(STATE_COMMAND, &state)),
            ),
            (
                request(PEERS_COMMAND, &[]),
                Some(peer_page(&[connected(a), connected(c)])),
            ),
        ])));
        ready(&handle).await;
        let captured_b = peer_id(&handle, 1);

        let toggle = handle
            .dispatch(SessionCommand::SetDualConnections(true))
            .expect("queue the confirmed toggle");
        let forget = handle
            .dispatch(SessionCommand::ForgetPeer { id: captured_b })
            .expect("the current list still admits the forget");

        wait(toggle).await.expect("confirm the multipoint toggle");
        assert_eq!(peer_flags(&handle), Some(vec![true, true]));
        assert_eq!(
            wait(forget).await,
            Err(CommandError::PeerListChanged),
            "the submitted peer is gone from the refreshed list"
        );
        assert!(
            forget_bodies(&frames).is_empty(),
            "the rejected command sends no forget frame"
        );
        handle.close().await.expect("close replay link");
    }

    #[tokio::test(start_paused = true)]
    async fn forget_is_confirmed_when_the_remaining_peers_reconnect_and_reorder() {
        // A neighbour can reconnect and move between the forget command and the
        // control read. Neither its connection flag nor its position is part of
        // the removal contract, so the fresh list still confirms the forget.
        let a = [0x02, 0x00, 0x00, 0x00, 0x00, 0x01];
        let b = [0x02, 0x00, 0x00, 0x00, 0x00, 0x02];
        let c = [0x02, 0x00, 0x00, 0x00, 0x00, 0x03];
        let (handle, frames) = start(Replay(VecDeque::from([
            (request(IDENTITY, &[]), None),
            (
                request(STATE_COMMAND, &[]),
                Some(inbound(STATE_COMMAND, &state_body(A3040_STATE))),
            ),
            (
                request(PEERS_COMMAND, &[]),
                Some(peer_page(&[(a, true), (b, false), (c, true)])),
            ),
            (
                request(FORGET_COMMAND, &a),
                Some(inbound(FORGET_COMMAND, &[])),
            ),
            (
                request(PEERS_COMMAND, &[]),
                Some(peer_page(&[(c, false), (b, true)])),
            ),
        ])));
        ready(&handle).await;

        let applied = dispatch(
            &handle,
            SessionCommand::ForgetPeer {
                id: peer_id(&handle, 0),
            },
        )
        .await;
        assert_eq!(applied.settings.dual_connections, Some(true));
        assert_eq!(
            peer_flags(&handle),
            Some(vec![false, true]),
            "the fresh list is published in its own order and flags"
        );
        assert_sent(&frames, FORGET_COMMAND, &a);
        handle.close().await.expect("close replay link");
    }

    #[tokio::test(start_paused = true)]
    async fn closing_after_the_forget_reached_the_device_reports_it_unconfirmed() {
        let (handle, frames) = start(Replay(VecDeque::from([
            (request(IDENTITY, &[]), None),
            (
                request(STATE_COMMAND, &[]),
                Some(inbound(STATE_COMMAND, &state_body(A3040_STATE))),
            ),
            (
                request(PEERS_COMMAND, &[]),
                Some(peer_pages(&[PEERS_PAGE_1, PEERS_PAGE_2])),
            ),
            // The device never answers the sent forget command.
            (request(FORGET_COMMAND, &PEER_ADDRESSES[1]), None),
        ])));
        ready(&handle).await;
        let pending = handle
            .dispatch(SessionCommand::ForgetPeer {
                id: peer_id(&handle, 1),
            })
            .expect("queue the forget");
        wait_for_sent(&frames, FORGET_COMMAND).await;

        handle.close().await.expect("close the link");
        assert_eq!(
            wait(pending).await,
            Err(CommandError::Unconfirmed(
                openscl4_session::SessionError::Closed
            )),
            "a forget that already reached the device is not a clean close"
        );
    }

    #[tokio::test(start_paused = true)]
    async fn the_virtual_a3040_forgets_the_fixture_peer_and_publishes_the_fixed_list() {
        let (handle, frames) = start(VirtualA3040);
        ready(&handle).await;
        assert_eq!(peer_flags(&handle), Some(PEER_FLAGS.to_vec()));

        dispatch(
            &handle,
            SessionCommand::ForgetPeer {
                id: peer_id(&handle, 1),
            },
        )
        .await;
        assert_sent(&frames, FORGET_COMMAND, &PEER_ADDRESSES[1]);
        assert_eq!(peer_flags(&handle), Some(vec![true]));
        handle.close().await.expect("close virtual link");
    }

    #[tokio::test(start_paused = true)]
    async fn exports_peer_pages_as_metadata_and_masks_the_peer_address() {
        let directory = tempfile::tempdir().expect("local export directory");
        let path = directory.path().join("a3035-a3040-peers.zip");
        let handle = SessionRunner::start(
            Replay(VecDeque::from([
                (request(IDENTITY, &[]), None),
                (
                    request(STATE_COMMAND, &[]),
                    Some(inbound(STATE_COMMAND, &state_body(A3040_STATE))),
                ),
                (
                    request(PEERS_COMMAND, &[]),
                    Some(peer_pages(&[PEERS_PAGE_1, PEERS_PAGE_2])),
                ),
                (
                    request(FORGET_COMMAND, &PEER_ADDRESSES[1]),
                    Some(inbound(FORGET_COMMAND, &[])),
                ),
                (
                    request(PEERS_COMMAND, &[]),
                    Some(Bytes::from_static(PEERS_AFTER_FORGET)),
                ),
            ])),
            target(),
        );
        handle.set_frame_capture_enabled(true);
        ready(&handle).await;
        dispatch(
            &handle,
            SessionCommand::ForgetPeer {
                id: peer_id(&handle, 1),
            },
        )
        .await;
        handle.set_frame_capture_enabled(false);
        handle.close().await.expect("close replay link");
        handle
            .export_diagnostics(&path)
            .await
            .expect("export the captured session");

        let archive = fs::read(&path).expect("read generated archive");
        let text = String::from_utf8_lossy(&archive);
        // Neither the hex nor the decimal form of a peer address may survive the
        // export, and no peer name is written either.
        assert_peer_identifiers_absent(&text);

        let records = capture_records(&archive);
        let pages: Vec<_> = records
            .iter()
            .filter(|record| {
                record.contains("\"direction\":\"inbound\"")
                    && record.contains("\"command\":[11,1]")
            })
            .collect();
        assert!(!pages.is_empty(), "the peer pages were captured");
        for page in pages {
            assert!(
                page.contains("\"metadata_only\""),
                "a peer page keeps metadata only: {page}"
            );
            assert!(
                !page.contains("\"frame_hex\""),
                "a peer page body was serialized: {page}"
            );
        }
        let forget = records
            .iter()
            .find(|record| record.contains("\"command\":[11,131]"))
            .expect("the forget request was captured");
        assert!(forget.contains("\"sanitized\""));
        let frame = decode_hex_frame(forget);
        assert_eq!(frame[5..7], FORGET_COMMAND);
        assert_eq!(&frame[9..15], &[0; 6], "the peer address is cleared");
    }

    #[tokio::test(start_paused = true)]
    async fn peer_command_frames_carry_the_address_and_never_publish_it() {
        let (handle, frames) = start(Replay(VecDeque::from([
            (request(IDENTITY, &[]), None),
            (
                request(STATE_COMMAND, &[]),
                Some(inbound(STATE_COMMAND, &state_body(A3040_STATE))),
            ),
            (
                request(PEERS_COMMAND, &[]),
                Some(peer_pages(&[PEERS_PAGE_1, PEERS_PAGE_2])),
            ),
            (
                request(FORGET_COMMAND, &PEER_ADDRESSES[1]),
                Some(inbound(FORGET_COMMAND, &[])),
            ),
            (
                request(PEERS_COMMAND, &[]),
                Some(Bytes::from_static(PEERS_AFTER_FORGET)),
            ),
        ])));
        ready(&handle).await;
        dispatch(
            &handle,
            SessionCommand::ForgetPeer {
                id: peer_id(&handle, 1),
            },
        )
        .await;
        let sent = sent_frame(&frames, FORGET_COMMAND).expect("forget frame");
        assert_eq!(
            sent, PEER_ADDRESSES[1],
            "the outbound body is the synthetic address of the listed position"
        );
        let published = handle.dual_connections_peers().expect("published list");
        assert_peer_identifiers_absent(&format!("{published:?}"));
        handle.close().await.expect("close replay link");
    }

    /// Asserts neither a fixture peer address nor its name appears in `text`.
    fn assert_peer_identifiers_absent(text: &str) {
        let lower = text.to_ascii_lowercase();
        for address in PEER_ADDRESSES {
            assert!(
                !lower.contains(&hex(address)),
                "peer address leaked: {text}"
            );
            let decimal = address.map(|byte| byte.to_string()).join(",");
            assert!(!lower.contains(&decimal), "peer address leaked: {text}");
        }
        for name in PEER_NAMES {
            assert!(
                !lower.contains(&name.to_ascii_lowercase()),
                "peer name leaked: {text}"
            );
        }
    }

    fn hex(bytes: [u8; 6]) -> String {
        bytes.iter().map(|byte| format!("{byte:02x}")).collect()
    }

    fn peer_pages(pages: &[&[u8]]) -> Bytes {
        let mut bodies = Vec::new();
        for page in pages {
            bodies.extend_from_slice(page);
        }
        Bytes::from(bodies)
    }

    /// One synthetic single-page peer list in the fixed record container.
    fn peer_page(entries: &[([u8; 6], bool)]) -> Bytes {
        let mut body = vec![1, 1];
        for (address, connected) in entries {
            body.extend_from_slice(&[8, u8::from(*connected)]);
            body.extend_from_slice(address);
        }
        inbound(PEERS_COMMAND, &body)
    }

    fn request(command: [u8; 2], body: &[u8]) -> Bytes {
        encode_frame(Direction::Outbound, command, body).expect("outbound frame")
    }

    fn inbound(command: [u8; 2], body: &[u8]) -> Bytes {
        encode_frame(Direction::Inbound, command, body).expect("inbound frame")
    }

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

    async fn dispatch(handle: &SessionHandle, command: SessionCommand) -> DeviceState {
        applied(
            wait(handle.dispatch(command).expect("queue command"))
                .await
                .expect("confirm command"),
        )
    }

    /// A confirmed write to a readable setting reports `Applied`; `Accepted` is
    /// reserved for actions that only a device acknowledgement confirms. Keeping
    /// the helper strict means a read-back test cannot silently pass on an
    /// acknowledgement-only result.
    fn applied(outcome: CommandOutcome) -> DeviceState {
        match outcome {
            CommandOutcome::Applied(state) => state,
            other => panic!("the readable setting was not confirmed by a read-back: {other:?}"),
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

    /// An opaque identity of a peer this session never confirmed.
    fn unlisted_peer_id() -> PeerId {
        let page = openscl4_models::decode_dual_connections_page(&[
            1, 1, 0x28, 1, 0x02, 0x00, 0x00, 0x00, 0x00, 0x09,
        ])
        .expect("a synthetic page with an unlisted peer");
        page.peers()[0].id
    }

    async fn wait(pending: PendingCommand) -> CommandResult {
        tokio::time::timeout(Duration::from_secs(20), pending.wait())
            .await
            .expect("command deadline")
    }

    /// Yields until the recording transport has sent `command`.
    ///
    /// Paused time does not advance while the test task is runnable, so the
    /// runner reaches the send without reaching any reply deadline.
    async fn wait_for_sent(frames: &Arc<Mutex<Vec<Vec<u8>>>>, command: [u8; 2]) {
        for _ in 0..1000 {
            if commands(frames).contains(&command) {
                return;
            }
            tokio::task::yield_now().await;
        }
        panic!("the {command:?} frame was not sent");
    }

    async fn wait_for_equalizer(
        handle: &SessionHandle,
        requested: EqualizerSetting,
    ) -> DeviceState {
        let mut view = handle.subscribe();
        let snapshot = tokio::time::timeout(
            Duration::from_secs(5),
            view.wait_for(
                |view| matches!(view.connection, ConnectionState::Ready(state) if state.equalizer == Some(requested)),
            ),
        )
        .await
        .expect("the confirmed curve deadline")
        .expect("confirmed curve");
        let ConnectionState::Ready(state) = snapshot.connection else {
            unreachable!("wait_for matched a ready state");
        };
        state
    }

    fn target() -> ConnectTarget {
        ConnectTarget {
            service: None,
            mac: RedactedMac::from_octets([0; 6]),
        }
    }

    fn state_body(fixture: &[u8]) -> Vec<u8> {
        fixture[9..fixture.len() - 1].to_vec()
    }

    fn outbound(command: [u8; 2], body: &[u8]) -> Bytes {
        encode_frame(Direction::Outbound, command, body).expect("outbound frame")
    }

    fn sent_frame(frames: &Arc<Mutex<Vec<Vec<u8>>>>, command: [u8; 2]) -> Option<Vec<u8>> {
        frames
            .lock()
            .expect("request trace")
            .iter()
            .find(|frame| frame.get(5..7) == Some(command.as_slice()))
            .map(|frame| frame[9..frame.len() - 1].to_vec())
    }

    fn assert_sent(frames: &Arc<Mutex<Vec<Vec<u8>>>>, command: [u8; 2], body: &[u8]) {
        let expected = outbound(command, body);
        assert!(
            frames
                .lock()
                .expect("request trace")
                .iter()
                .any(|frame| frame.as_slice() == expected.as_ref()),
            "the reference frame {command:?} {body:?} was not sent"
        );
    }

    fn commands(frames: &Arc<Mutex<Vec<Vec<u8>>>>) -> Vec<[u8; 2]> {
        frames
            .lock()
            .expect("request trace")
            .iter()
            .filter_map(|frame| frame.get(5..7)?.try_into().ok())
            .collect()
    }

    /// The bodies of the `0B 83` frames handed to the transport, in order.
    fn forget_bodies(frames: &Arc<Mutex<Vec<Vec<u8>>>>) -> Vec<Vec<u8>> {
        frames
            .lock()
            .expect("request trace")
            .iter()
            .filter(|frame| frame.get(5..7) == Some(FORGET_COMMAND.as_slice()))
            .map(|frame| frame[9..frame.len() - 1].to_vec())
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

    /// A virtual A3035 that keeps reporting the old LDAC flag to the dedicated
    /// request, so the write's confirmation must fail.
    struct StaleLdac {
        initial: Vec<u8>,
    }

    #[async_trait]
    impl TransportProvider for StaleLdac {
        async fn connect(
            &self,
            _target: &ConnectTarget,
        ) -> Result<Box<dyn TransportLink>, TransportError> {
            Ok(Box::new(StaticLink {
                decoder: openscl4_protocol::FrameDecoder::default(),
                state: Arc::new(Mutex::new(self.initial.clone())),
            }))
        }
    }

    struct StaticLink {
        decoder: openscl4_protocol::FrameDecoder,
        state: Arc<Mutex<Vec<u8>>>,
    }

    impl TransportLink for StaticLink {
        fn split(self: Box<Self>) -> (Box<dyn LinkTx>, Box<dyn LinkRx>) {
            let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
            (
                Box::new(StaticTx {
                    decoder: self.decoder,
                    state: self.state,
                    replies: tx,
                }),
                Box::new(StaticRx(rx)),
            )
        }
    }

    struct StaticTx {
        decoder: openscl4_protocol::FrameDecoder,
        state: Arc<Mutex<Vec<u8>>>,
        replies: tokio::sync::mpsc::UnboundedSender<Bytes>,
    }

    #[async_trait]
    impl LinkTx for StaticTx {
        async fn send(&mut self, request: Bytes) -> Result<(), TransportError> {
            self.decoder.push(&request);
            while let Ok(Some(frame)) = self.decoder.next_frame() {
                let reply = match frame.command {
                    STATE_COMMAND if frame.body.is_empty() => {
                        let state = self.state.lock().expect("static state");
                        encode_frame(Direction::Inbound, frame.command, &state)
                    }
                    // The stale flag never changes in this state.
                    LDAC_STATE_COMMAND if frame.body.is_empty() => {
                        encode_frame(Direction::Inbound, frame.command, &[1])
                    }
                    SOUND_MODE_COMMAND
                    | EQUALIZER_COMMAND
                    | AUTO_POWER_OFF_COMMAND
                    | BUTTON_CONFIGURATION_COMMAND
                    | SOUND_MODE_CYCLE_COMMAND
                    | LIMIT_HIGH_VOLUME_COMMAND
                    | LIMIT_HIGH_VOLUME_REFRESH_RATE_COMMAND
                    | DUAL_CONNECTIONS_COMMAND => {
                        encode_frame(Direction::Inbound, frame.command, &[])
                    }
                    _ => continue,
                };
                let reply = reply.map_err(|_| TransportError::Closed)?;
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

    /// Serves fixed state bodies and fixed dedicated-flag replies.
    ///
    /// One queued body is consumed per state read and the last body repeats. The
    /// expected incoming frames therefore do not come from a mutable virtual
    /// device that copies the write under test.
    struct Scripted {
        states: Vec<Vec<u8>>,
        flags: Vec<Vec<u8>>,
    }

    impl Scripted {
        fn new(states: Vec<Vec<u8>>, flags: Vec<Vec<u8>>) -> Self {
            Self { states, flags }
        }
    }

    #[async_trait]
    impl TransportProvider for Scripted {
        async fn connect(
            &self,
            _target: &ConnectTarget,
        ) -> Result<Box<dyn TransportLink>, TransportError> {
            let (replies, queue) = tokio::sync::mpsc::unbounded_channel();
            Ok(Box::new(ScriptedLink {
                decoder: openscl4_protocol::FrameDecoder::default(),
                states: self.states.clone().into(),
                flags: self.flags.clone().into(),
                replies,
                queue,
            }))
        }
    }

    struct ScriptedLink {
        decoder: openscl4_protocol::FrameDecoder,
        states: std::collections::VecDeque<Vec<u8>>,
        flags: std::collections::VecDeque<Vec<u8>>,
        replies: tokio::sync::mpsc::UnboundedSender<Bytes>,
        queue: tokio::sync::mpsc::UnboundedReceiver<Bytes>,
    }

    impl TransportLink for ScriptedLink {
        fn split(self: Box<Self>) -> (Box<dyn LinkTx>, Box<dyn LinkRx>) {
            let Self {
                decoder,
                states,
                flags,
                replies,
                queue,
            } = *self;
            (
                Box::new(ScriptedTx {
                    decoder,
                    states,
                    flags,
                    replies,
                }),
                Box::new(StaticRx(queue)),
            )
        }
    }

    struct ScriptedTx {
        decoder: openscl4_protocol::FrameDecoder,
        states: std::collections::VecDeque<Vec<u8>>,
        flags: std::collections::VecDeque<Vec<u8>>,
        replies: tokio::sync::mpsc::UnboundedSender<Bytes>,
    }

    impl ScriptedTx {
        fn next_reply(
            queue: &mut std::collections::VecDeque<Vec<u8>>,
            command: [u8; 2],
        ) -> Option<Bytes> {
            let body = if queue.len() > 1 {
                queue.pop_front()?
            } else {
                queue.front()?.clone()
            };
            encode_frame(Direction::Inbound, command, &body).ok()
        }
    }

    #[async_trait]
    impl LinkTx for ScriptedTx {
        async fn send(&mut self, request: Bytes) -> Result<(), TransportError> {
            self.decoder.push(&request);
            while let Ok(Some(frame)) = self.decoder.next_frame() {
                let reply = match frame.command {
                    // The family has no recorded identity response.
                    [0x01, 0x05] => None,
                    STATE_COMMAND if frame.body.is_empty() => {
                        Self::next_reply(&mut self.states, frame.command)
                    }
                    LDAC_STATE_COMMAND if frame.body.is_empty() => {
                        Self::next_reply(&mut self.flags, frame.command)
                    }
                    // These flags are written without an acknowledgement; the
                    // following state read confirms them.
                    AUTO_PLAY_PAUSE_COMMAND | VOICE_PROMPT_COMMAND | PROMPT_COMMAND => None,
                    // The flag is written without an acknowledgement and is
                    // confirmed by the dedicated request.
                    LDAC_COMMAND => None,
                    command => encode_frame(Direction::Inbound, command, &[]).ok(),
                };
                let Some(reply) = reply else {
                    continue;
                };
                self.replies
                    .send(reply)
                    .map_err(|_| TransportError::Closed)?;
            }
            Ok(())
        }

        async fn close(&mut self) {}
    }
}

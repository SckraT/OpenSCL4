use openscl4_session::{
    AmbientSoundModeCycle, AmbientSoundModeCycleState, CommandOutcome, ConnectionState,
    DeviceState, ModelDriver, SessionCommand, SessionError, SessionHandle, SessionRunner,
    SoundMode, SoundModeSetting, UnidentifiedReason, UnidentifiedState,
};
use openscl4_transport::{ConnectTarget, RedactedMac};
use openscl4_transport_mock::{
    VirtualA3004, VirtualA3005, VirtualA3028, VirtualA3029, VirtualA3033, VirtualA3035,
    VirtualA3040, VirtualA3062, VirtualA3116, VirtualA3330, VirtualA3388, VirtualA3876,
    VirtualA3909, VirtualA3926, VirtualA3930, VirtualA3931, VirtualA3933, VirtualA3935,
    VirtualA3936, VirtualA3939, VirtualA3944, VirtualA3945, VirtualA3948, VirtualA3949,
    VirtualA3951, VirtualA3952, VirtualA3959, VirtualA3968, VirtualD1101, VirtualIncompatibleA3954,
    VirtualSoundcoreDevice, VirtualUnknownIdentity, VirtualUnknownTws,
};
use serde_json::{Value, json};

pub async fn handle(
    cycle_mode: bool,
    device: Option<&str>,
    mock_model: ModelDriver,
    scenario: Option<&str>,
) -> anyhow::Result<()> {
    let target = ConnectTarget {
        mac: RedactedMac::from_octets([0; 6]),
    };
    let handle = match device {
        Some(name) => start_bluetooth(name).await?,
        None => match scenario {
            Some("unknown-identity") => SessionRunner::start(VirtualUnknownIdentity, target),
            Some("incompatible-state") => SessionRunner::start(VirtualIncompatibleA3954, target),
            Some("unknown-tws") => SessionRunner::start(VirtualUnknownTws, target),
            _ => match mock_model {
                ModelDriver::A3004 => SessionRunner::start(VirtualA3004, target),
                ModelDriver::A3005 => SessionRunner::start(VirtualA3005, target),
                ModelDriver::A3028 => SessionRunner::start(VirtualA3028, target),
                ModelDriver::A3029 => SessionRunner::start(VirtualA3029, target),
                ModelDriver::A3033 => SessionRunner::start(VirtualA3033, target),
                ModelDriver::A3035 => SessionRunner::start(VirtualA3035, target),
                ModelDriver::A3040 => SessionRunner::start(VirtualA3040, target),
                ModelDriver::A3062 => SessionRunner::start(VirtualA3062, target),
                ModelDriver::A3116 => SessionRunner::start(VirtualA3116, target),
                ModelDriver::A3330 => SessionRunner::start(VirtualA3330, target),
                ModelDriver::A3388 => SessionRunner::start(VirtualA3388, target),
                ModelDriver::A3876 => SessionRunner::start(VirtualA3876, target),
                ModelDriver::A3909 => SessionRunner::start(VirtualA3909, target),
                ModelDriver::A3926 => SessionRunner::start(VirtualA3926, target),
                ModelDriver::A3930 => SessionRunner::start(VirtualA3930, target),
                ModelDriver::A3931 => SessionRunner::start(VirtualA3931, target),
                ModelDriver::A3933 => SessionRunner::start(VirtualA3933, target),
                ModelDriver::A3935 => SessionRunner::start(VirtualA3935, target),
                ModelDriver::A3936 => SessionRunner::start(VirtualA3936, target),
                ModelDriver::A3939 => SessionRunner::start(VirtualA3939, target),
                ModelDriver::A3944 => SessionRunner::start(VirtualA3944, target),
                ModelDriver::A3945 => SessionRunner::start(VirtualA3945, target),
                ModelDriver::A3948 => SessionRunner::start(VirtualA3948, target),
                ModelDriver::A3949 => SessionRunner::start(VirtualA3949, target),
                ModelDriver::A3951 => SessionRunner::start(VirtualA3951, target),
                ModelDriver::A3952 => SessionRunner::start(VirtualA3952, target),
                ModelDriver::A3954 => SessionRunner::start(VirtualSoundcoreDevice, target),
                ModelDriver::A3959 => SessionRunner::start(VirtualA3959, target),
                ModelDriver::A3968 => SessionRunner::start(VirtualA3968, target),
                ModelDriver::D1101 => SessionRunner::start(VirtualD1101, target),
            },
        },
    };
    let output = read_pilot(&handle, cycle_mode).await;
    let closed = handle.close().await;
    let output = output?;
    closed?;

    println!("{output}");
    Ok(())
}

#[cfg(windows)]
async fn start_bluetooth(name: &str) -> anyhow::Result<SessionHandle> {
    use std::time::Duration;

    use openscl4_transport_windows::{WindowsRfcommTransport, connected_target};

    let target = tokio::time::timeout(Duration::from_secs(5), connected_target(name))
        .await
        .map_err(|_| SessionError::Timeout(openscl4_session::IoStage::Connect))??;
    Ok(SessionRunner::start(WindowsRfcommTransport, target))
}

#[cfg(target_os = "linux")]
async fn start_bluetooth(name: &str) -> anyhow::Result<SessionHandle> {
    use std::time::Duration;

    use openscl4_transport_bluez::BluezRfcommTransport;

    let (provider, target) = tokio::time::timeout(
        Duration::from_secs(5),
        BluezRfcommTransport::for_connected_device(name),
    )
    .await
    .map_err(|_| SessionError::Timeout(openscl4_session::IoStage::Connect))??;
    Ok(SessionRunner::start(provider, target))
}

#[cfg(not(any(windows, target_os = "linux")))]
async fn start_bluetooth(_name: &str) -> anyhow::Result<SessionHandle> {
    anyhow::bail!("the Bluetooth pilot is available on Windows and Linux")
}

async fn read_pilot(handle: &SessionHandle, cycle_mode: bool) -> anyhow::Result<Value> {
    let snapshot = handle.confirmed_view().await?;
    let ConnectionState::Ready(initial) = snapshot.connection else {
        return match snapshot.connection {
            ConnectionState::Unidentified(_) if cycle_mode => {
                anyhow::bail!("device is read-only: the pilot cannot change settings")
            }
            ConnectionState::Unidentified(state) => Ok(unidentified_json(state)),
            _ => Err(SessionError::Closed.into()),
        };
    };

    if !cycle_mode {
        return Ok(pilot_snapshot(handle, initial));
    }

    let (change, restore) = mode_cycle_commands(initial)?;
    let changed = apply_mode(handle, change).await?;
    let restored = apply_mode(handle, restore).await?;

    let mut output = pilot_snapshot(handle, restored);
    output["modeCycle"] = json!({
        "changed": applied_json(changed),
        "restored": applied_json(restored),
    });
    Ok(output)
}

/// The device snapshot plus the masked peer list when the model publishes one.
///
/// Every peer entry keeps only its connection state, in device order; the
/// published list carries no address or name.
fn pilot_snapshot(handle: &SessionHandle, device: DeviceState) -> Value {
    let mut snapshot = snapshot_json(device);
    if let Some(peers) = handle.dual_connections_peers() {
        snapshot["dualConnectionsPeers"] =
            json!(peers.iter().map(|peer| peer.connected).collect::<Vec<_>>());
    }
    snapshot
}

fn mode_cycle_commands(initial: DeviceState) -> anyhow::Result<(SessionCommand, SessionCommand)> {
    if let Some(original) = initial.gaming_mode
        && initial.model.capabilities().gaming_mode_write
    {
        return Ok((
            SessionCommand::SetGamingMode(!original),
            SessionCommand::SetGamingMode(original),
        ));
    }
    let Some(original_mode) = initial.sound_mode else {
        anyhow::bail!("device model is read-only in the pilot");
    };
    if let Some(original) = initial.sound_mode_setting() {
        let target = match original_mode {
            SoundMode::NoiseCanceling | SoundMode::Transparency => SoundModeSetting::NORMAL,
            SoundMode::Normal => SoundModeSetting::NOISE_CANCELING,
            _ => anyhow::bail!("the pilot cycles normal and noise canceling modes"),
        };
        initial.sound_mode_write(original)?;
        return Ok((
            SessionCommand::SetSoundMode(target),
            SessionCommand::SetSoundMode(original),
        ));
    }
    // A model without a scale may not offer noise canceling: the A3930 has only
    // the normal and transparency ambient modes.
    if !initial.model.supports_ambient_mode(original_mode) {
        anyhow::bail!(
            "the pilot cannot restore the reported ambient mode of {}",
            initial.model.code()
        );
    }
    let target = match original_mode {
        SoundMode::Normal => {
            if initial
                .model
                .supports_ambient_mode(SoundMode::NoiseCanceling)
            {
                SoundMode::NoiseCanceling
            } else {
                SoundMode::Transparency
            }
        }
        SoundMode::NoiseCanceling | SoundMode::Transparency => SoundMode::Normal,
        _ => anyhow::bail!("the pilot cycles the supported ambient modes"),
    };
    Ok((
        SessionCommand::SetAmbientSoundMode(target),
        SessionCommand::SetAmbientSoundMode(original_mode),
    ))
}

async fn apply_mode(
    handle: &SessionHandle,
    command: SessionCommand,
) -> anyhow::Result<DeviceState> {
    let outcome = handle.dispatch(command)?.wait().await?;
    let state = match outcome {
        CommandOutcome::Applied(state) | CommandOutcome::Accepted(state) => state,
    };
    Ok(state)
}

fn applied_json(state: DeviceState) -> Value {
    if let Some(enabled) = state.gaming_mode {
        return json!({"result": "Applied", "gamingMode": enabled});
    }
    let mut applied = json!({
        "result": "Applied",
        "soundMode": state.sound_mode.map(SoundMode::code),
    });
    if let Some(setting) = state.sound_mode_setting() {
        applied["position"] = json!(setting.position);
    }
    applied
}

fn unidentified_json(state: UnidentifiedState) -> Value {
    json!({
        "model": state.model.map(ModelDriver::code),
        "readOnly": true,
        "reason": match state.reason {
            UnidentifiedReason::UnknownIdentity => "unknownIdentity",
            UnidentifiedReason::IncompatibleState => "incompatibleState",
        },
    })
}

fn snapshot_json(device: DeviceState) -> Value {
    let (firmware, battery) = match device.model {
        ModelDriver::A3004
        | ModelDriver::A3005
        | ModelDriver::A3028
        | ModelDriver::A3029
        | ModelDriver::A3033
        | ModelDriver::A3035
        | ModelDriver::A3040
        | ModelDriver::A3062
        | ModelDriver::A3116 => {
            let mut battery = json!({"devicePercent": device.battery.device});
            if let Some(charging) = device.battery_charging {
                battery["charging"] = json!(charging);
            }
            (
                json!({"device": device.firmware_device.map(|version| version.to_string())}),
                battery,
            )
        }
        ModelDriver::A3936 | ModelDriver::A3952 | ModelDriver::A3954 | ModelDriver::A3968 => {
            let battery = json!({
                "leftPercent": device.battery.left,
                "rightPercent": device.battery.right,
                "casePercent": device.battery.case,
            });
            (dual_firmware_json(device), battery)
        }
        ModelDriver::A3330
        | ModelDriver::A3388
        | ModelDriver::A3876
        | ModelDriver::A3933
        | ModelDriver::A3939
        | ModelDriver::D1101 => {
            let mut battery = json!({
                "leftPercent": device.battery.left,
                "rightPercent": device.battery.right,
            });
            if device.model.capabilities().case_battery {
                battery["casePercent"] = json!(device.battery.case);
            }
            (dual_firmware_json(device), battery)
        }
        ModelDriver::A3909
        | ModelDriver::A3926
        | ModelDriver::A3930
        | ModelDriver::A3931
        | ModelDriver::A3935
        | ModelDriver::A3949
        | ModelDriver::A3951 => {
            let battery = json!({
                "leftPercent": device.battery.left,
                "rightPercent": device.battery.right,
            });
            (dual_firmware_json(device), battery)
        }
        ModelDriver::A3944 | ModelDriver::A3945 | ModelDriver::A3948 | ModelDriver::A3959 => {
            let mut battery = json!({
                "leftPercent": device.battery.left,
                "rightPercent": device.battery.right,
            });
            if device.model.capabilities().case_battery {
                battery["casePercent"] = json!(device.battery.case);
            }
            (dual_firmware_json(device), battery)
        }
    };
    let mut snapshot = json!({
        "model": device.model.code(),
        "firmware": firmware,
        "battery": battery,
    });
    if device.model == ModelDriver::A3116 {
        if let Some(volume) = device.volume {
            snapshot["volume"] = json!(volume);
        }
        if let Some(equalizer) = device.equalizer {
            snapshot["equalizer"] = json!({
                "presetId": equalizer.preset_id,
                "volumeAdjustments": equalizer.volume_adjustments,
            });
        }
        if let Some(auto_power_off) = device.auto_power_off {
            snapshot["autoPowerOff"] = json!({
                "enabled": auto_power_off.enabled,
                "duration": auto_power_off.duration,
            });
        }
        if let Some(enabled) = device.voice_prompt {
            snapshot["voicePrompt"] = json!(enabled);
        }
    }
    if let Some(mode) = device.sound_mode {
        snapshot["soundMode"] = json!(mode.code());
    }
    if let Some(enabled) = device.gaming_mode {
        snapshot["gamingMode"] = json!(enabled);
    }
    if let Some(ldac) = device.ldac {
        snapshot["ldac"] = json!(ldac);
    }
    if let Some(enabled) = device.wearing_detection {
        snapshot["wearingDetection"] = json!(enabled);
    }
    if let Some(enabled) = device.dual_connections {
        snapshot["dualConnections"] = json!(enabled);
    }
    if let Some(tws) = device.tws_status {
        snapshot["twsStatus"] = json!({
            "connected": tws.connected,
            "host": tws.host.code(),
        });
    }
    if let Some(cycle) = device.ambient_sound_mode_cycle {
        snapshot["ambientCycle"] = ambient_cycle_json(cycle);
    }
    if let Some(paired) = device.paired {
        snapshot["tws"] = json!({
            "connected": paired.tws.connected,
            "hostDevice": paired.tws.host.code(),
        });
        if let Some(auto_power_off) = device.auto_power_off {
            snapshot["autoPowerOff"] = json!({
                "enabled": auto_power_off.enabled,
                "durationIndex": auto_power_off.duration,
            });
        }
        if let Some(enabled) = paired.buttons_enabled {
            snapshot["buttonsEnabled"] = json!(enabled);
        }
        if let Some(enabled) = paired.ldac {
            snapshot["ldac"] = json!(enabled);
        }
        if let Some(lights) = paired.colorful_lights {
            let mut known = json!({
                "color": {
                    "red": lights.color.red,
                    "green": lights.color.green,
                    "blue": lights.color.blue,
                },
            });
            if let Some(enabled) = lights.enabled {
                known["enabled"] = json!(enabled);
            }
            if let Some(brightness) = lights.brightness {
                known["brightness"] = json!(brightness);
            }
            if let Some(minutes) = lights.auto_lights_off_minutes {
                known["autoLightsOffMinutes"] = json!(minutes);
            }
            if let Some(mode) = lights.mode {
                known["mode"] = json!(mode.code());
            }
            snapshot["colorfulLights"] = known;
        }
        if let Some(balance) = paired.volume_balance {
            snapshot["volumeBalance"] = json!(balance);
        }
        if let Some(enabled) = paired.low_battery_prompt {
            snapshot["lowBatteryPrompt"] = json!(enabled);
        }
        if let Some(enabled) = paired.touch_tone {
            snapshot["touchTone"] = json!(enabled);
        }
        if let Some(enabled) = paired.voice_prompt {
            snapshot["voicePrompt"] = json!(enabled);
        }
        if let Some(enabled) = paired.dual_connections_enabled {
            snapshot["dualConnections"] = json!(enabled);
        }
    }
    snapshot
}

fn ambient_cycle_json(cycle: AmbientSoundModeCycleState) -> Value {
    match cycle {
        AmbientSoundModeCycleState::Shared(cycle) => {
            json!({"shared": sound_mode_cycle_json(cycle)})
        }
        AmbientSoundModeCycleState::Tws {
            enabled,
            disconnected,
        } => json!({
            "tws": {
                "enabled": sound_mode_cycle_json(enabled),
                "disconnected": sound_mode_cycle_json(disconnected),
            },
        }),
    }
}

fn sound_mode_cycle_json(cycle: AmbientSoundModeCycle) -> Value {
    json!({
        "noiseCanceling": cycle.noise_canceling,
        "transparency": cycle.transparency,
        "normal": cycle.normal,
    })
}

fn dual_firmware_json(device: DeviceState) -> Value {
    json!({
        "left": device.firmware_left.map(|version| version.to_string()),
        "right": device.firmware_right.map(|version| version.to_string()),
    })
}

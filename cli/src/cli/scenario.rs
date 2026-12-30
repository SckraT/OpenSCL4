use openscl4_session::{
    A3954_BUTTONS, AmbientNoiseCancelingMode, AmbientSoundModeCycle, AmbientSoundModeCycleState,
    AutoPowerOff, AutoPowerOffSetting, Button, CaseFeatures, CaseLanguage, CommandError,
    CommandOutcome, ConnectionState, DISABLED_ACTION, DeviceState, EasyChatSetting,
    EasyChatWaitTime, EqualizerSetting, FamilyButton, Gesture, HostDevice, ModelDriver,
    PostSleepAudio, QuickPresetValues, SessionCommand, SessionError, SessionHandle, SessionRunner,
    SoundMode, SoundModeSetting, SpatialAudioMode, SpatialAudioMusicMode, SpatialAudioWrite,
    TransparencyMode, UnidentifiedReason, UnidentifiedState, VolumeLimitRefreshRate, registry,
};
use openscl4_transport::{ConnectTarget, RedactedMac};
use openscl4_transport_mock::{
    VirtualA3953, VirtualA3957, VirtualIncompatibleA3954, VirtualSoundcoreDevice,
    VirtualUnknownIdentity, VirtualUnknownTws,
};
use serde_json::{Value, json};

#[derive(Clone, Copy)]
pub(super) enum ScenarioAction {
    Read,
    CycleMode,
    CycleSettings,
    CyclePeers(usize),
    ResetButtons,
}

fn mock_conflict(message: impl std::fmt::Display) -> anyhow::Error {
    clap::Error::raw(
        clap::error::ErrorKind::ArgumentConflict,
        format!("{message}\n"),
    )
    .into()
}

pub(super) async fn handle(
    action: ScenarioAction,
    device: Option<&str>,
    mock_model: Option<ModelDriver>,
    scenario: Option<&str>,
) -> anyhow::Result<()> {
    if let Some(fixed) = scenario.filter(|scenario| *scenario != "multipoint")
        && mock_model.is_some()
    {
        return Err(mock_conflict(format_args!(
            "--mock-model cannot be combined with --mock-scenario {fixed}"
        )));
    }
    let mock_model = mock_model.unwrap_or(ModelDriver::A3954);
    let target = ConnectTarget {
        service: registry::service_id(mock_model),
        mac: RedactedMac::from_octets([0; 6]),
    };
    let handle = match device {
        Some(name) => start_bluetooth(name).await?,
        None => match scenario {
            Some("unknown-identity") => SessionRunner::start(VirtualUnknownIdentity, target),
            Some("incompatible-state") => SessionRunner::start(VirtualIncompatibleA3954, target),
            Some("unknown-tws") => SessionRunner::start(VirtualUnknownTws, target),
            Some("one-connected-peer") => {
                SessionRunner::start(VirtualSoundcoreDevice::with_one_connected_peer(), target)
            }
            Some("multipoint") => match mock_model {
                ModelDriver::A3953 => SessionRunner::start(VirtualA3953::with_multipoint(), target),
                ModelDriver::A3957 => SessionRunner::start(VirtualA3957, target),
                _ => {
                    return Err(mock_conflict(
                        "the multipoint scenario is available only with --mock-model A3953 or A3957",
                    ));
                }
            },
            _ => crate::virtual_device::start(mock_model, target),
        },
    };
    let output = read_scenario(&handle, action).await;
    let closed = handle.close().await;
    write_scenario_report(std::io::stdout(), output, closed)
}

/// Prints a completed scenario report before returning a close or validation
/// failure. In particular, a close timeout cannot hide whether a peer restore
/// succeeded or failed.
fn write_scenario_report(
    mut writer: impl std::io::Write,
    output: anyhow::Result<Value>,
    closed: Result<(), SessionError>,
) -> anyhow::Result<()> {
    let output = output?;
    writeln!(writer, "{output}")?;
    if let Some(error) = output
        .pointer("/resetButtons/error")
        .and_then(Value::as_str)
    {
        anyhow::bail!("{error}");
    }
    ensure_peer_cycle_completed(&output)?;
    ensure_write_cycles_completed(&output)?;
    closed?;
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
    anyhow::bail!("the Bluetooth scenario is available on Windows and Linux")
}

async fn read_scenario(handle: &SessionHandle, action: ScenarioAction) -> anyhow::Result<Value> {
    let snapshot = handle.confirmed_view().await?;
    let ConnectionState::Ready(initial) = snapshot.connection else {
        return match snapshot.connection {
            ConnectionState::Unidentified(_) if !matches!(action, ScenarioAction::Read) => {
                anyhow::bail!("device is read-only: the scenario cannot change settings")
            }
            ConnectionState::Unidentified(state) => Ok(unidentified_json(state)),
            _ => Err(SessionError::Closed.into()),
        };
    };

    let mut output = scenario_snapshot(handle, initial);
    match action {
        ScenarioAction::Read => {}
        ScenarioAction::CycleMode => {
            let (change, restore) = mode_cycle_commands(initial)?;
            let (cycle, _) = run_cycle_step(handle, change, restore, applied_json).await;
            if let Some(after) = handle.subscribe().borrow().last_confirmed {
                output = scenario_snapshot(handle, after);
            }
            output["modeCycle"] = cycle;
        }
        ScenarioAction::CycleSettings => {
            let cycle = settings_cycle(handle).await?;
            if let Some(after) = handle.subscribe().borrow().last_confirmed {
                output = scenario_snapshot(handle, after);
            }
            output["settingsCycle"] = cycle;
        }
        ScenarioAction::CyclePeers(slot) => {
            output["peerCycle"] = peer_cycle(handle, initial.model, slot).await?;
        }
        ScenarioAction::ResetButtons => {
            output["resetButtons"] = reset_buttons(handle, initial).await?;
        }
    }
    Ok(output)
}

/// The connection flags of the published peer list.
fn peer_flags(handle: &SessionHandle) -> Option<Vec<bool>> {
    handle
        .dual_connections_peers()
        .map(|peers| peers.iter().map(|peer| peer.connected).collect())
}

/// Whether the session sent a peer action frame and confirmed its result.
async fn apply_peer_action(
    handle: &SessionHandle,
    command: SessionCommand,
) -> anyhow::Result<bool> {
    match handle.dispatch(command)?.wait().await? {
        CommandOutcome::Applied(_) => Ok(true),
        CommandOutcome::AlreadyInState(_) => Ok(false),
        other => anyhow::bail!("the peer action returned an unexpected outcome: {other:?}"),
    }
}

/// Connects and disconnects back the explicitly selected remembered peer.
///
/// The zero-based position comes from `--peer-index`; the scenario never silently
/// chooses whichever disconnected source happens to be first. The cycle is
/// reversible only for a peer that starts disconnected: the controlling source
/// is not implicitly addressed and the chosen source returns to its remembered
/// state. The report contains only connection flags. The restore runs even
/// after a failed connect because an unconfirmed connect may have connected
/// the source. If the source connected independently, the scenario skips the
/// disconnect and reports an incomplete test.
async fn peer_cycle(
    handle: &SessionHandle,
    model: ModelDriver,
    slot: usize,
) -> anyhow::Result<Value> {
    if !model.capabilities().dual_connections_peer_connect {
        // The session dispatch would refuse with the same wording; the model
        // publishes no contract that confirms a peer action.
        anyhow::bail!("peer action has no confirmation contract for this device");
    }
    let peers = handle
        .dual_connections_peers()
        .ok_or_else(|| anyhow::anyhow!("the device publishes no confirmed peer list"))?;
    let initial = peers.iter().map(|peer| peer.connected).collect::<Vec<_>>();
    let selected = peers.get(slot).ok_or_else(|| {
        anyhow::anyhow!(
            "peer index {slot} is outside the confirmed list of {} peers",
            peers.len()
        )
    })?;
    if selected.connected {
        anyhow::bail!(
            "peer index {slot} is already connected; select a disconnected peer so the cycle can restore its state"
        );
    }
    let peer = selected.id;

    let mut cycle = serde_json::Map::new();
    cycle.insert("peer".into(), json!(slot));
    cycle.insert("initial".into(), json!(initial));

    let connected = apply_peer_action(handle, SessionCommand::ConnectPeer { id: peer }).await;
    let after_connect = peer_flags(handle);
    cycle.insert("afterConnect".into(), json!(after_connect));
    match &connected {
        Ok(false) => {
            cycle.insert(
                "connectError".into(),
                json!(
                    "the source already connected before the scenario could send its connect frame"
                ),
            );
            cycle.insert("restored".into(), Value::Null);
            return Ok(Value::Object(cycle));
        }
        Ok(true) if after_connect.is_none() => {
            cycle.insert(
                "connectError".into(),
                json!("the confirmed peer list became unavailable after connect"),
            );
        }
        Ok(true) => {}
        Err(error) => {
            cycle.insert("connectError".into(), json!(error.to_string()));
        }
    }
    let disconnect = apply_peer_action(handle, SessionCommand::DisconnectPeer { id: peer }).await;
    let after_disconnect = peer_flags(handle);
    cycle.insert("afterDisconnect".into(), json!(after_disconnect));
    let (restored, restore_error) = peer_restore_outcome(
        disconnect.map_err(|error| error.to_string()),
        after_disconnect.is_some(),
    );
    if let Some(error) = restore_error {
        cycle.insert("restoreError".into(), json!(error));
    }
    cycle.insert("restored".into(), json!(restored));
    Ok(Value::Object(cycle))
}

/// The restore verdict of the peer cycle.
///
/// `restored` is true only when the session confirmed a disconnect frame that
/// returned the selected source to its remembered state. A restore pre-read
/// that already finds the source disconnected sends no frame, so the cycle
/// cannot claim to have restored it: the report stays `restored: false` with
/// the `restoreError` reason and the command exits nonzero.
fn peer_restore_outcome(
    disconnect: Result<bool, String>,
    list_available: bool,
) -> (bool, Option<String>) {
    match disconnect {
        Ok(true) if list_available => (true, None),
        Ok(true) => (
            false,
            Some("the confirmed peer list became unavailable after disconnect".into()),
        ),
        Ok(false) => (
            false,
            Some(
                "the source was already disconnected when the restore checked its state; no restore frame was sent"
                    .into(),
            ),
        ),
        Err(error) => (false, Some(error)),
    }
}

/// Fails the run when the peer cycle left the test source connected or could
/// not confirm its connect step. The JSON report is already printed, so the
/// caller can see exactly which step failed and whether the remembered state
/// was reached again.
fn ensure_peer_cycle_completed(output: &Value) -> anyhow::Result<()> {
    let Some(cycle) = output.get("peerCycle") else {
        return Ok(());
    };
    if cycle.get("restored") == Some(&Value::Bool(false)) {
        anyhow::bail!(
            "the peer cycle could not confirm the restore. Check the test source is disconnected before rerunning"
        );
    }
    if let Some(error) = cycle
        .get("connectError")
        .or_else(|| cycle.get("restoreError"))
        .and_then(Value::as_str)
    {
        anyhow::bail!("{error}");
    }
    Ok(())
}

/// Reports an unsuccessful cycle after the caller has printed its JSON.
fn ensure_write_cycles_completed(output: &Value) -> anyhow::Result<()> {
    if let Some(result) = output.get("modeCycle") {
        ensure_cycle_step_completed("mode", result)?;
    }
    if let Some(Value::Object(cycle)) = output.get("settingsCycle") {
        for (setting, result) in cycle {
            ensure_cycle_step_completed(setting, result)?;
        }
    }
    Ok(())
}

fn ensure_cycle_step_completed(setting: &str, result: &Value) -> anyhow::Result<()> {
    if result.get("restoreError").is_some() {
        anyhow::bail!("the cycle did not restore {setting}. Check its value before rerunning");
    }
    if result.get("changeError").is_some() {
        anyhow::bail!(
            "the cycle could not confirm the {setting} change. Its original value was restored"
        );
    }
    Ok(())
}

/// Switches and restores every setting of the model the session can confirm.
///
/// The A3954 has its own measured setting block: the case toggles, the spatial
/// audio controls and their tracking variant, one button action, the
/// dual-connections flag, the sound leak compensation flag, the auto power off
/// value and the case language are each written to a different value and
/// restored. The A3953 and A3957 use their own reversible Liberty blocks; the
/// remaining models confirm their registered touch tone and button action, and
/// the A3951 also cycles its wearing-detection and LDAC flags. Every result
/// comes from a fresh state response; LDAC also needs a targeted read.
async fn settings_cycle(handle: &SessionHandle) -> anyhow::Result<Value> {
    let snapshot = handle.confirmed_view().await?;
    let ConnectionState::Ready(state) = snapshot.connection else {
        anyhow::bail!("device is not ready for the settings cycle");
    };
    if state.model == ModelDriver::A3954 {
        let commands = a3954_settings_cycle_commands(state)?;
        return Ok(run_settings_cycle(handle, commands, |setting, confirmed| {
            applied_json_named(setting, confirmed, true)
        })
        .await);
    }
    if matches!(state.model, ModelDriver::A3953 | ModelDriver::A3957) {
        let commands = liberty_settings_cycle_commands(state)?;
        let tws_connected = state.tws_connected == Some(true);
        return Ok(run_settings_cycle(handle, commands, |setting, confirmed| {
            applied_json_named(setting, confirmed, tws_connected)
        })
        .await);
    }
    if state.model == ModelDriver::A3949 {
        let gesture_button = a3949_gesture_button(&state);
        let commands = a3949_settings_cycle_commands(state)?;
        let mut cycle = run_settings_cycle(handle, commands, |setting, after| {
            a3949_settings_step_json(
                setting,
                after,
                state.tws_connected,
                gesture_button.unwrap_or(Button::Left),
            )
        })
        .await;
        if gesture_button.is_none()
            && let Value::Object(map) = &mut cycle
        {
            map.insert(
                "buttonAction".into(),
                json!({
                    "result": "Unavailable",
                    "reason": "the device reports no known host earbud for the gesture step",
                }),
            );
        }
        return Ok(cycle);
    }
    if matches!(state.model, ModelDriver::D1202 | ModelDriver::D1202C) {
        let commands = d1202_settings_cycle_commands(state)?;
        let tws_connected = state.tws_connected == Some(true);
        return Ok(run_settings_cycle(handle, commands, |setting, confirmed| {
            applied_json_named(setting, confirmed, tws_connected)
        })
        .await);
    }
    // The six-button dual-battery models address their buttons with the
    // TWS-aware `04 81` half-byte write, which the generic cycle below cannot
    // express; the scenario keeps the clean refusal instead of a partial write.
    if matches!(
        state.model,
        ModelDriver::A3936 | ModelDriver::A3952 | ModelDriver::A3968
    ) {
        anyhow::bail!(
            "the scenario settings cycle is not implemented for the six-button dual-battery models"
        );
    }
    if !state.model.capabilities().touch_tone_write
        && !state.model.capabilities().button_configuration_write
        && !state
            .model
            .capabilities()
            .ambient_noise_canceling_mode_write
    {
        anyhow::bail!("the scenario model has no touch-tone, button or A3954 settings");
    }
    let mut cycle = serde_json::Map::new();

    // The legacy temporary-ANC workaround changes the shared ambient block, so
    // the cycle needs a model whose legacy driver registers the sub-mode table.
    if state
        .model
        .capabilities()
        .ambient_noise_canceling_mode_write
        && let Some(original) = state.ambient_noise_canceling_mode()
    {
        let target = state
            .model
            .ambient_noise_canceling_modes()
            .iter()
            .copied()
            .find(|mode| *mode != original)
            .ok_or_else(|| anyhow::anyhow!("the device reports no alternative sub-mode"))?;
        let changed =
            apply_mode(handle, SessionCommand::SetAmbientNoiseCancelingMode(target)).await?;
        let restored = apply_mode(
            handle,
            SessionCommand::SetAmbientNoiseCancelingMode(original),
        )
        .await?;
        cycle.insert(
            "noiseCancelingSubmode".into(),
            json!({
                "changed": ambient_noise_canceling_json(changed, target),
                "restored": ambient_noise_canceling_json(restored, original),
            }),
        );
    }

    // The transparency sub-mode is the second selectable field of the shared
    // ambient block; only the A3931/A3935 and A3933/A3939 register it.
    if state.model.capabilities().ambient_transparency_mode_write
        && let Some(original) = state.ambient_transparency_mode()
    {
        let target = state
            .model
            .ambient_transparency_modes()
            .iter()
            .copied()
            .find(|mode| *mode != original)
            .ok_or_else(|| anyhow::anyhow!("the device reports no alternative sub-mode"))?;
        let changed = apply_mode(handle, SessionCommand::SetTransparencyMode(target)).await?;
        let restored = apply_mode(handle, SessionCommand::SetTransparencyMode(original)).await?;
        cycle.insert(
            "transparencySubmode".into(),
            json!({
                "changed": ambient_transparency_json(changed, target),
                "restored": ambient_transparency_json(restored, original),
            }),
        );
    }

    if state.model.capabilities().touch_tone_write
        && let Some(original) = state.touch_tone
    {
        let changed = apply_mode(handle, SessionCommand::SetTouchTone(!original)).await?;
        let restored = apply_mode(handle, SessionCommand::SetTouchTone(original)).await?;
        cycle.insert(
            "touchTone".into(),
            json!({
                "changed": bool_json("touchTone", changed.touch_tone, !original),
                "restored": bool_json("touchTone", restored.touch_tone, original),
            }),
        );
    }

    if state.model == ModelDriver::A3951 {
        // The A3951 registers the wearing-detection flag and the LDAC flag; the
        // latter is confirmed by the dedicated `01 7F` read plus the fresh state.
        if let Some(original) = state.wearing_detection {
            let changed =
                apply_mode(handle, SessionCommand::SetWearingDetection(!original)).await?;
            let restored =
                apply_mode(handle, SessionCommand::SetWearingDetection(original)).await?;
            cycle.insert(
                "wearingDetection".into(),
                json!({
                    "changed": bool_json("wearingDetection", changed.wearing_detection, !original),
                    "restored": bool_json("wearingDetection", restored.wearing_detection, original),
                }),
            );
        }
        if let Some(original) = state.ldac {
            let changed = apply_mode(handle, SessionCommand::SetLdac(!original)).await?;
            let restored = apply_mode(handle, SessionCommand::SetLdac(original)).await?;
            cycle.insert(
                "ldac".into(),
                json!({
                    "changed": bool_json("ldac", changed.ldac, !original),
                    "restored": bool_json("ldac", restored.ldac, original),
                }),
            );
        }
    }

    if state.model.capabilities().button_configuration_write {
        let button = Button::Left;
        let gesture = Gesture::Double;
        let tws_connected = state
            .tws_connected
            .ok_or_else(|| anyhow::anyhow!("the device reports no known TWS state"))?;
        if let Some(original) = state
            .buttons
            .and_then(|buttons| buttons.action(button, gesture, tws_connected))
        {
            let target = if original == 2 { 1 } else { 2 };
            let changed = apply_mode(
                handle,
                SessionCommand::SetButtonAction {
                    button,
                    gesture,
                    action: Some(target),
                },
            )
            .await?;
            let restored = apply_mode(
                handle,
                SessionCommand::SetButtonAction {
                    button,
                    gesture,
                    action: Some(original),
                },
            )
            .await?;
            cycle.insert(
                "buttonAction".into(),
                json!({
                    "changed": button_json(changed, button, gesture, target),
                    "restored": button_json(restored, button, gesture, original),
                }),
            );
        } else {
            // Enabling a disabled button is the legacy two-frame sequence, and
            // the registration has no reversible one-command disable: the cycle
            // leaves the button untouched instead of changing it one way.
            cycle.insert(
                "buttonAction".into(),
                json!({
                    "result": "Unavailable",
                    "reason": "the reported button is disabled and enabling it is not reversible with one session command",
                }),
            );
        }
    }

    Ok(Value::Object(cycle))
}

type SettingsCycleStep = (&'static str, SessionCommand, SessionCommand);

/// Stops after the first failed step and saves both results for the operator.
async fn run_settings_cycle(
    handle: &SessionHandle,
    commands: Vec<SettingsCycleStep>,
    report: impl Fn(&str, DeviceState) -> Value,
) -> Value {
    let mut cycle = serde_json::Map::new();
    for (setting, change, restore) in commands {
        let (result, failed) =
            run_cycle_step(handle, change, restore, |state| report(setting, state)).await;
        cycle.insert(setting.into(), result);
        if failed {
            break;
        }
    }
    Value::Object(cycle)
}

async fn run_cycle_step(
    handle: &SessionHandle,
    change: SessionCommand,
    restore: SessionCommand,
    report: impl Fn(DeviceState) -> Value,
) -> (Value, bool) {
    let changed = apply_setting(handle, change).await;
    // A write may have reached the device even if its read-back times out.
    let restored = apply_setting(handle, restore).await;
    let failed = changed.is_err() || restored.is_err();
    let mut result = serde_json::Map::new();
    for (outcome, success, failure) in [
        (changed, "changed", "changeError"),
        (restored, "restored", "restoreError"),
    ] {
        match outcome {
            Ok(state) => {
                result.insert(success.into(), report(state));
            }
            Err(error) => {
                result.insert(failure.into(), json!(error.to_string()));
            }
        }
    }
    (Value::Object(result), failed)
}

async fn apply_setting(
    handle: &SessionHandle,
    command: SessionCommand,
) -> anyhow::Result<DeviceState> {
    match handle.dispatch(command)?.wait().await? {
        CommandOutcome::Applied(state) => Ok(state),
        other => anyhow::bail!("the settings write returned an unexpected outcome: {other:?}"),
    }
}

/// The measured SoundcoreSignature preset the A3949 scenario capture reports.
const SIGNATURE_PRESET: EqualizerSetting = EqualizerSetting {
    preset_id: 0,
    volume_adjustments: [0, 0, 0, 0, 0, 0, 0, 0, 0, -120],
};

/// The A3949 gesture step addresses the present earbud.
///
/// With both earbuds connected the write targets the connected half of the
/// host entry. With one earbud the independent action lives in the
/// disconnected half of the present earbud, which the state reports as the
/// host device. An unknown host leaves the gesture step unavailable instead of
/// writing a half that cannot be confirmed from a fresh state.
fn a3949_gesture_button(state: &DeviceState) -> Option<Button> {
    match state.host_device {
        Some(HostDevice::Left) => Some(Button::Left),
        Some(HostDevice::Right) => Some(Button::Right),
        None => None,
    }
}

/// The legacy Piano preset body from `r50i_set_eq_matches_soundcore_app`.
const PIANO_PRESET: EqualizerSetting = EqualizerSetting {
    preset_id: 0x000e,
    volume_adjustments: [0, 30, 30, 20, 40, 50, 30, 40, 0, -120],
};

/// Plans the reversible A3949 writes before sending any of them.
fn a3949_settings_cycle_commands(state: DeviceState) -> anyhow::Result<Vec<SettingsCycleStep>> {
    let mut commands = Vec::new();

    if state.equalizer_write_available() {
        let original = state
            .equalizer
            .ok_or_else(|| anyhow::anyhow!("device reports no equalizer curve"))?;
        if !state.model.equalizer_is_writable(original) {
            anyhow::bail!(
                "the reported A3949 preset {} and curve cannot be restored",
                original.preset_id
            );
        }
        let target = if original == PIANO_PRESET {
            SIGNATURE_PRESET
        } else {
            PIANO_PRESET
        };
        commands.push((
            "equalizer",
            SessionCommand::ApplyQuickPreset(QuickPresetValues {
                equalizer: Some(target),
                ..QuickPresetValues::default()
            }),
            SessionCommand::ApplyQuickPreset(QuickPresetValues {
                equalizer: Some(original),
                ..QuickPresetValues::default()
            }),
        ));
    }

    if let Some(original) = state.touch_tone {
        commands.push((
            "touchTone",
            SessionCommand::SetTouchTone(!original),
            SessionCommand::SetTouchTone(original),
        ));
    }

    if state.model.capabilities().button_configuration_write
        && let Some(buttons) = state.buttons
        && let Some(button) = a3949_gesture_button(&state)
    {
        let gesture = Gesture::Single;
        let tws_connected = state
            .tws_connected
            .ok_or_else(|| anyhow::anyhow!("the device reports no known TWS state"))?;
        let original = buttons
            .status(button, gesture)
            .ok_or_else(|| {
                anyhow::anyhow!(
                    "the device reports no {} {} action",
                    button.code(),
                    gesture.code()
                )
            })?
            .action(tws_connected);
        let original = (original != DISABLED_ACTION).then_some(original);
        if original.is_some_and(|action| !state.model.button_action_supported(action)) {
            anyhow::bail!("the reported A3949 button action cannot be restored");
        }
        let target = if original == Some(2) { None } else { Some(2) };
        commands.push((
            "buttonAction",
            SessionCommand::SetButtonActionForTws {
                button,
                gesture,
                action: target,
                tws_connected,
            },
            SessionCommand::SetButtonActionForTws {
                button,
                gesture,
                action: original,
                tws_connected,
            },
        ));
    }

    Ok(commands)
}

/// Resets the model's button actions to the device defaults.
///
/// The reset is irreversible and has no readable post-reset value: the matching
/// acknowledgement is its only confirmation. It is kept out of the generic
/// `--cycle-settings` branch and needs the explicit `--reset-buttons` flag.
async fn reset_buttons(handle: &SessionHandle, state: DeviceState) -> anyhow::Result<Value> {
    if !state.model.capabilities().button_reset {
        anyhow::bail!("the model does not register the button-reset action");
    }
    match handle.dispatch(SessionCommand::ResetButtons)?.wait().await {
        Ok(CommandOutcome::Accepted(_)) => Ok(json!({"result": "Accepted"})),
        Ok(other) => anyhow::bail!("the reset action returned an unexpected outcome: {other:?}"),
        // The reset may already have taken effect. Report it before failing
        // the command, without retrying the irreversible operation.
        Err(error @ CommandError::Unconfirmed(_)) => {
            Ok(json!({"result": "Unconfirmed", "error": error.to_string()}))
        }
        Err(error) => Err(error.into()),
    }
}

fn a3949_settings_step_json(
    setting: &str,
    state: DeviceState,
    planned_tws: Option<bool>,
    button: Button,
) -> Value {
    match setting {
        "equalizer" => json!({
            "result": "Applied",
            "presetId": state.equalizer.map(|equalizer| equalizer.preset_id),
            "bands": state.equalizer.map(|equalizer| equalizer.volume_adjustments),
        }),
        "touchTone" => json!({"result": "Applied", "touchTone": state.touch_tone}),
        "buttonAction" => {
            let gesture = Gesture::Single;
            let action = state
                .buttons
                .zip(planned_tws)
                .and_then(|(buttons, tws)| buttons.action(button, gesture, tws))
                .filter(|action| *action != DISABLED_ACTION);
            json!({
                "result": "Applied",
                "button": button.code(),
                "gesture": gesture.code(),
                "action": action,
            })
        }
        _ => unreachable!("only the planned A3949 setting names are reported"),
    }
}

/// The A3954 settings cycle: each supported setting written to a different
/// value and restored to the confirmed original, one read-back at a time.
fn a3954_settings_cycle_commands(initial: DeviceState) -> anyhow::Result<Vec<SettingsCycleStep>> {
    // Disabling spatial audio needs the reported EQ and both earbuds.
    if initial.tws_connected != Some(true) || initial.equalizer.is_none() {
        anyhow::bail!(
            "the Liberty 4 Pro settings cycle requires both earbuds and a confirmed EQ curve"
        );
    }

    let mut commands = Vec::new();

    let features = initial
        .case_features
        .ok_or_else(|| anyhow::anyhow!("the device did not report its case features"))?;
    let toggled = CaseFeatures {
        atmospheric: !features.atmospheric,
        ..features
    };
    commands.push((
        "caseFeatures",
        SessionCommand::SetCaseFeatures(toggled),
        SessionCommand::SetCaseFeatures(features),
    ));

    let spatial_audio = initial
        .spatial_audio
        .ok_or_else(|| anyhow::anyhow!("the device did not report its spatial audio"))?;
    commands.push((
        "spatialAudio",
        SessionCommand::SetSpatialAudio(SpatialAudioWrite {
            enabled: !spatial_audio.enabled,
            mode: None,
            music_mode: None,
        }),
        SessionCommand::SetSpatialAudio(SpatialAudioWrite {
            enabled: spatial_audio.enabled,
            mode: None,
            music_mode: None,
        }),
    ));

    // The tracking control is part of the measured spatial-audio controls; a
    // change while it is off is the legacy two-write transition.
    let current_tracking = spatial_audio.music_mode.ok_or_else(|| {
        anyhow::anyhow!("the device did not report a spatial-audio stage variant")
    })?;
    let next_tracking = match current_tracking {
        SpatialAudioMusicMode::Fixed => SpatialAudioMusicMode::HeadTracking,
        SpatialAudioMusicMode::HeadTracking => SpatialAudioMusicMode::Fixed,
    };
    commands.push((
        "spatialAudioTracking",
        SessionCommand::SetSpatialAudioTracking(next_tracking),
        SessionCommand::SetSpatialAudioTracking(current_tracking),
    ));

    let buttons = initial
        .family_buttons
        .ok_or_else(|| anyhow::anyhow!("the device did not report its button configuration"))?;
    let button = FamilyButton::LeftDoublePress;
    let status = buttons
        .status(button)
        .ok_or_else(|| anyhow::anyhow!("the device did not report the {} action", button.code()))?;
    let original_action = status.connected_action;
    let toggled_action = if original_action == 0 { 1 } else { 0 };
    commands.push((
        "buttonAction",
        SessionCommand::SetFamilyButtonActionForTws {
            button,
            action: Some(toggled_action),
            tws_connected: true,
        },
        SessionCommand::SetFamilyButtonActionForTws {
            button,
            action: (original_action != DISABLED_ACTION).then_some(original_action),
            tws_connected: true,
        },
    ));

    let dual_connections = initial
        .dual_connections
        .ok_or_else(|| anyhow::anyhow!("the device did not report dual connections"))?;
    commands.push((
        "dualConnections",
        SessionCommand::SetDualConnections(!dual_connections),
        SessionCommand::SetDualConnections(dual_connections),
    ));

    let sound_leak_compensation = initial
        .sound_leak_compensation
        .ok_or_else(|| anyhow::anyhow!("the device did not report sound leak compensation"))?;
    commands.push((
        "soundLeakCompensation",
        SessionCommand::SetSoundLeakCompensation(!sound_leak_compensation),
        SessionCommand::SetSoundLeakCompensation(sound_leak_compensation),
    ));

    let auto_power_off = initial
        .auto_power_off
        .ok_or_else(|| anyhow::anyhow!("the device did not report auto power off"))?;
    let test_duration = if auto_power_off.enabled {
        (auto_power_off.duration + 1) % 4
    } else {
        auto_power_off.duration
    };
    commands.push((
        "autoPowerOff",
        SessionCommand::SetAutoPowerOff(AutoPowerOffSetting::Enabled(test_duration)),
        SessionCommand::SetAutoPowerOff(restore_auto_power_off(auto_power_off)),
    ));

    let case_language = initial
        .case_language
        .ok_or_else(|| anyhow::anyhow!("the device did not report its case language"))?;
    commands.push((
        "caseLanguage",
        SessionCommand::SetCaseLanguage(next_case_language(case_language)),
        SessionCommand::SetCaseLanguage(case_language),
    ));

    // Easy Chat carries both measured fields in one frame; each step changes one
    // field and the session preserves the other from the fresh state.
    let easy_chat = initial
        .easy_chat
        .ok_or_else(|| anyhow::anyhow!("the device did not report its Easy Chat value"))?;
    commands.push((
        "easyChat",
        SessionCommand::SetEasyChat(EasyChatSetting::Enabled(!easy_chat.enabled)),
        SessionCommand::SetEasyChat(EasyChatSetting::Enabled(easy_chat.enabled)),
    ));
    commands.push((
        "easyChatWaitTime",
        SessionCommand::SetEasyChat(EasyChatSetting::WaitTime(next_easy_chat_wait_time(
            easy_chat.wait_time,
        ))),
        SessionCommand::SetEasyChat(EasyChatSetting::WaitTime(easy_chat.wait_time)),
    ));

    let ambient_cycle = initial
        .settings
        .ambient_sound_mode_cycle
        .ok_or_else(|| anyhow::anyhow!("the device did not report its ambient sound mode cycle"))?;
    commands.push((
        "ambientSoundModeCycle",
        SessionCommand::SetAmbientSoundModeCycle(AmbientSoundModeCycle {
            normal: !ambient_cycle.normal,
            ..ambient_cycle
        }),
        SessionCommand::SetAmbientSoundModeCycle(ambient_cycle),
    ));

    let limiter = initial
        .settings
        .limit_high_volume
        .ok_or_else(|| anyhow::anyhow!("the device did not report its high-volume limiter"))?;
    if !initial
        .model
        .high_volume_limit_is_writable(limiter.db_limit)
    {
        anyhow::bail!(
            "the reported high-volume limit cannot be restored: {} dB",
            limiter.db_limit
        );
    }
    let changed_db_limit = if limiter.db_limit == 90 { 85 } else { 90 };
    commands.push((
        "limitHighVolume",
        SessionCommand::SetLimitHighVolume {
            enabled: !limiter.enabled,
            db_limit: changed_db_limit,
        },
        SessionCommand::SetLimitHighVolume {
            enabled: limiter.enabled,
            db_limit: limiter.db_limit,
        },
    ));

    let refresh_rate = limiter.refresh_rate;
    let changed_refresh_rate = match refresh_rate {
        VolumeLimitRefreshRate::RealTime => VolumeLimitRefreshRate::TenSeconds,
        VolumeLimitRefreshRate::TenSeconds | VolumeLimitRefreshRate::OneMinute => {
            VolumeLimitRefreshRate::RealTime
        }
    };
    commands.push((
        "limitHighVolumeRefreshRate",
        SessionCommand::SetLimitHighVolumeRefreshRate(changed_refresh_rate),
        SessionCommand::SetLimitHighVolumeRefreshRate(refresh_rate),
    ));

    let low_battery_prompt = initial
        .settings
        .low_battery_prompt
        .ok_or_else(|| anyhow::anyhow!("the device did not report its low-battery prompt"))?;
    commands.push((
        "lowBatteryPrompt",
        SessionCommand::SetLowBatteryPrompt(!low_battery_prompt),
        SessionCommand::SetLowBatteryPrompt(low_battery_prompt),
    ));

    let wearing_detection = initial
        .wearing_detection
        .ok_or_else(|| anyhow::anyhow!("the device did not report wearing detection"))?;
    commands.push((
        "wearingDetection",
        SessionCommand::SetWearingDetection(!wearing_detection),
        SessionCommand::SetWearingDetection(wearing_detection),
    ));

    let ldac = initial
        .ldac_enabled()
        .ok_or_else(|| anyhow::anyhow!("the device did not report its LDAC flag"))?;
    commands.push((
        "ldac",
        SessionCommand::SetLdac(!ldac),
        SessionCommand::SetLdac(ldac),
    ));

    Ok(commands)
}

/// Every reversible D1202 family setting, using only values its state reports.
///
/// The button write is the family's `04 81` frame for the fresh TWS half; the
/// reset is the acknowledgement-only action available only through the explicit
/// `--reset-buttons` flag. A spatial-audio mode change while the setting is off is
/// the family's two confirmed writes: the enabling `10 81` frame and the
/// equalizer reset.
fn d1202_settings_cycle_commands(initial: DeviceState) -> anyhow::Result<Vec<SettingsCycleStep>> {
    let mut commands = Vec::new();

    if let Some(touch_tone) = initial.touch_tone {
        commands.push((
            "touchTone",
            SessionCommand::SetTouchTone(!touch_tone),
            SessionCommand::SetTouchTone(touch_tone),
        ));
    }

    let tws_connected = initial
        .tws_connected
        .ok_or_else(|| anyhow::anyhow!("the device reports no known TWS state"))?;
    let buttons = initial
        .family_buttons
        .ok_or_else(|| anyhow::anyhow!("the device did not report its button configuration"))?;
    let button = FamilyButton::LeftDoublePress;
    let status = buttons
        .status(button)
        .ok_or_else(|| anyhow::anyhow!("the device reported no {} action", button.code()))?;
    let original_action = status.action(tws_connected);
    if original_action != DISABLED_ACTION {
        commands.push((
            "buttonAction",
            SessionCommand::SetFamilyButtonActionForTws {
                button,
                action: Some(if original_action == 0 { 1 } else { 0 }),
                tws_connected,
            },
            SessionCommand::SetFamilyButtonActionForTws {
                button,
                action: Some(original_action),
                tws_connected,
            },
        ));
    }

    let spatial_audio = initial
        .spatial_audio
        .ok_or_else(|| anyhow::anyhow!("the device did not report its spatial audio"))?;
    commands.push((
        "spatialAudio",
        SessionCommand::SetSpatialAudio(SpatialAudioWrite {
            enabled: !spatial_audio.enabled,
            mode: None,
            music_mode: None,
        }),
        SessionCommand::SetSpatialAudio(SpatialAudioWrite {
            enabled: spatial_audio.enabled,
            mode: None,
            music_mode: None,
        }),
    ));
    let changed_mode = match spatial_audio.mode {
        SpatialAudioMode::Music => SpatialAudioMode::Movie,
        _ => SpatialAudioMode::Music,
    };
    commands.push((
        "spatialAudioMode",
        SessionCommand::SetSpatialAudio(SpatialAudioWrite {
            enabled: spatial_audio.enabled,
            mode: Some(changed_mode),
            music_mode: None,
        }),
        SessionCommand::SetSpatialAudio(SpatialAudioWrite {
            enabled: spatial_audio.enabled,
            mode: Some(spatial_audio.mode),
            music_mode: None,
        }),
    ));

    let dual_connections = initial
        .dual_connections
        .ok_or_else(|| anyhow::anyhow!("the device did not report dual connections"))?;
    commands.push((
        "dualConnections",
        SessionCommand::SetDualConnections(!dual_connections),
        SessionCommand::SetDualConnections(dual_connections),
    ));

    let low_battery_prompt = initial
        .settings
        .low_battery_prompt
        .ok_or_else(|| anyhow::anyhow!("the device did not report its low-battery prompt"))?;
    commands.push((
        "lowBatteryPrompt",
        SessionCommand::SetLowBatteryPrompt(!low_battery_prompt),
        SessionCommand::SetLowBatteryPrompt(low_battery_prompt),
    ));

    let ldac = initial
        .ldac_enabled()
        .ok_or_else(|| anyhow::anyhow!("the device did not report its LDAC flag"))?;
    commands.push((
        "ldac",
        SessionCommand::SetLdac(!ldac),
        SessionCommand::SetLdac(ldac),
    ));

    let auto_power_off = initial
        .auto_power_off
        .ok_or_else(|| anyhow::anyhow!("the device did not report auto power off"))?;
    let test_duration = if auto_power_off.enabled {
        (auto_power_off.duration + 1) % 4
    } else {
        auto_power_off.duration
    };
    commands.push((
        "autoPowerOff",
        SessionCommand::SetAutoPowerOff(AutoPowerOffSetting::Enabled(test_duration)),
        SessionCommand::SetAutoPowerOff(restore_auto_power_off(auto_power_off)),
    ));

    let limiter = initial
        .settings
        .limit_high_volume
        .ok_or_else(|| anyhow::anyhow!("the device did not report its high-volume limiter"))?;
    if !initial
        .model
        .high_volume_limit_is_writable(limiter.db_limit)
    {
        anyhow::bail!(
            "the reported high-volume limit cannot be restored: {} dB",
            limiter.db_limit
        );
    }
    commands.push((
        "limitHighVolume",
        SessionCommand::SetLimitHighVolume {
            enabled: !limiter.enabled,
            db_limit: if limiter.db_limit == 90 { 85 } else { 90 },
        },
        SessionCommand::SetLimitHighVolume {
            enabled: limiter.enabled,
            db_limit: limiter.db_limit,
        },
    ));
    commands.push((
        "limitHighVolumeRefreshRate",
        SessionCommand::SetLimitHighVolumeRefreshRate(match limiter.refresh_rate {
            VolumeLimitRefreshRate::RealTime => VolumeLimitRefreshRate::TenSeconds,
            VolumeLimitRefreshRate::TenSeconds | VolumeLimitRefreshRate::OneMinute => {
                VolumeLimitRefreshRate::RealTime
            }
        }),
        SessionCommand::SetLimitHighVolumeRefreshRate(limiter.refresh_rate),
    ));

    Ok(commands)
}

/// Every reversible Liberty setting, using only values reported by its own state.
fn liberty_settings_cycle_commands(initial: DeviceState) -> anyhow::Result<Vec<SettingsCycleStep>> {
    let mut commands = Vec::new();
    let ambient_cycle = initial
        .settings
        .ambient_sound_mode_cycle
        .ok_or_else(|| anyhow::anyhow!("the device did not report its ambient sound mode cycle"))?;
    commands.push((
        "ambientSoundModeCycle",
        SessionCommand::SetAmbientSoundModeCycle(AmbientSoundModeCycle {
            normal: !ambient_cycle.normal,
            ..ambient_cycle
        }),
        SessionCommand::SetAmbientSoundModeCycle(ambient_cycle),
    ));
    let auto_power_off = initial
        .auto_power_off
        .ok_or_else(|| anyhow::anyhow!("the device did not report auto power off"))?;
    let test_duration = if auto_power_off.enabled {
        (auto_power_off.duration + 1) % 4
    } else {
        auto_power_off.duration
    };
    commands.push((
        "autoPowerOff",
        SessionCommand::SetAutoPowerOff(AutoPowerOffSetting::Enabled(test_duration)),
        SessionCommand::SetAutoPowerOff(restore_auto_power_off(auto_power_off)),
    ));
    push_liberty_flag(
        &mut commands,
        "wearingDetection",
        initial.wearing_detection,
        SessionCommand::SetWearingDetection,
    )?;
    push_liberty_flag(
        &mut commands,
        "wearingTone",
        initial.settings.wearing_tone,
        SessionCommand::SetWearingTone,
    )?;
    push_liberty_flag(
        &mut commands,
        "lowBatteryPrompt",
        initial.settings.low_battery_prompt,
        SessionCommand::SetLowBatteryPrompt,
    )?;
    push_liberty_flag(
        &mut commands,
        "dualConnections",
        initial.dual_connections,
        SessionCommand::SetDualConnections,
    )?;
    push_liberty_flag(
        &mut commands,
        "ldac",
        initial.ldac_enabled(),
        SessionCommand::SetLdac,
    )?;

    let button = FamilyButton::LeftDoublePress;
    let tws_connected = initial
        .tws_connected
        .ok_or_else(|| anyhow::anyhow!("the device did not report its TWS state"))?;
    let original = initial
        .family_buttons
        .and_then(|buttons| buttons.status(button))
        .map(|status| status.action(tws_connected))
        .ok_or_else(|| anyhow::anyhow!("the device did not report its left double-press action"))?;
    let changed = if original == 0 { 1 } else { 0 };
    commands.push((
        "buttonAction",
        SessionCommand::SetFamilyButtonActionForTws {
            button,
            action: Some(changed),
            tws_connected,
        },
        SessionCommand::SetFamilyButtonActionForTws {
            button,
            action: (original != DISABLED_ACTION).then_some(original),
            tws_connected,
        },
    ));

    if initial.model == ModelDriver::A3953 {
        let spatial_audio = initial
            .spatial_audio
            .ok_or_else(|| anyhow::anyhow!("the device did not report its spatial audio"))?;
        commands.push((
            "spatialAudio",
            SessionCommand::SetSpatialAudio(SpatialAudioWrite {
                enabled: !spatial_audio.enabled,
                mode: None,
                music_mode: None,
            }),
            SessionCommand::SetSpatialAudio(SpatialAudioWrite {
                enabled: spatial_audio.enabled,
                mode: None,
                music_mode: None,
            }),
        ));
        let content = match spatial_audio.mode {
            SpatialAudioMode::Music => SpatialAudioMode::Movie,
            _ => SpatialAudioMode::Music,
        };
        commands.push((
            "spatialAudioContent",
            SessionCommand::SetSpatialAudioContent(content),
            SessionCommand::SetSpatialAudioContent(spatial_audio.mode),
        ));
        let sensitivity = initial
            .press_sensitivity
            .ok_or_else(|| anyhow::anyhow!("the device did not report its press sensitivity"))?;
        commands.push((
            "pressSensitivity",
            SessionCommand::SetPressSensitivity(if sensitivity == 3 { 2 } else { 3 }),
            SessionCommand::SetPressSensitivity(sensitivity),
        ));
        push_liberty_flag(
            &mut commands,
            "ambientSoundPrompt",
            initial.settings.ambient_sound_prompt,
            SessionCommand::SetAmbientSoundPrompt,
        )?;
    } else {
        push_liberty_flag(
            &mut commands,
            "touchTone",
            initial.touch_tone,
            SessionCommand::SetTouchTone,
        )?;
        push_liberty_flag(
            &mut commands,
            "soundLeakCompensation",
            initial.sound_leak_compensation,
            SessionCommand::SetSoundLeakCompensation,
        )?;
        let limiter = initial
            .settings
            .limit_high_volume
            .ok_or_else(|| anyhow::anyhow!("the device did not report its high-volume limiter"))?;
        if !initial
            .model
            .high_volume_limit_is_writable(limiter.db_limit)
        {
            anyhow::bail!(
                "the reported high-volume limit cannot be restored: {} dB",
                limiter.db_limit
            );
        }
        commands.push((
            "limitHighVolume",
            SessionCommand::SetLimitHighVolume {
                enabled: !limiter.enabled,
                db_limit: if limiter.db_limit == 90 { 85 } else { 90 },
            },
            SessionCommand::SetLimitHighVolume {
                enabled: limiter.enabled,
                db_limit: limiter.db_limit,
            },
        ));
        let refresh_rate = limiter.refresh_rate;
        let changed_refresh_rate = match refresh_rate {
            VolumeLimitRefreshRate::RealTime => VolumeLimitRefreshRate::TenSeconds,
            VolumeLimitRefreshRate::TenSeconds | VolumeLimitRefreshRate::OneMinute => {
                VolumeLimitRefreshRate::RealTime
            }
        };
        commands.push((
            "limitHighVolumeRefreshRate",
            SessionCommand::SetLimitHighVolumeRefreshRate(changed_refresh_rate),
            SessionCommand::SetLimitHighVolumeRefreshRate(refresh_rate),
        ));
    }
    Ok(commands)
}

fn push_liberty_flag(
    commands: &mut Vec<SettingsCycleStep>,
    name: &'static str,
    original: Option<bool>,
    command: fn(bool) -> SessionCommand,
) -> anyhow::Result<()> {
    let original = original.ok_or_else(|| anyhow::anyhow!("the device did not report {name}"))?;
    commands.push((name, command(!original), command(original)));
    Ok(())
}

fn restore_auto_power_off(value: AutoPowerOff) -> AutoPowerOffSetting {
    if value.enabled {
        AutoPowerOffSetting::Enabled(value.duration)
    } else {
        AutoPowerOffSetting::Disabled
    }
}

fn next_case_language(language: CaseLanguage) -> CaseLanguage {
    match language {
        CaseLanguage::Japanese => CaseLanguage::English,
        CaseLanguage::English => CaseLanguage::Chinese,
        CaseLanguage::Chinese => CaseLanguage::Japanese,
    }
}

/// The next wait time of the legacy three-value Easy Chat enum.
fn next_easy_chat_wait_time(wait_time: EasyChatWaitTime) -> EasyChatWaitTime {
    match wait_time {
        EasyChatWaitTime::FiveSeconds => EasyChatWaitTime::TenSeconds,
        EasyChatWaitTime::TenSeconds => EasyChatWaitTime::FifteenSeconds,
        EasyChatWaitTime::FifteenSeconds => EasyChatWaitTime::FiveSeconds,
    }
}

/// The published Easy Chat value: enable flag and wait time in seconds.
fn easy_chat_json(easy_chat: openscl4_session::EasyChat) -> Value {
    json!({
        "enabled": easy_chat.enabled,
        "waitTimeSeconds": easy_chat.wait_time.seconds(),
    })
}

/// The applied result of one A3954 setting, read from its fresh snapshot.
fn applied_json_named(setting: &str, state: DeviceState, tws_connected: bool) -> Value {
    let mut applied = json!({"result": "Applied"});
    match setting {
        "caseFeatures" => {
            if let Some(features) = state.case_features {
                applied["caseFeatures"] = json!({
                    "atmospheric": features.atmospheric,
                    "remoteCamera": features.remote_camera,
                    "findDevice": features.find_device,
                    "caseSpatialAudio": features.case_spatial_audio,
                });
            }
        }
        "spatialAudio" => {
            if let Some(spatial_audio) = state.spatial_audio {
                applied["spatialAudio"] = spatial_audio_json(spatial_audio);
            }
        }
        "spatialAudioMode" => {
            applied["spatialAudioMode"] = json!(state.spatial_audio.map(|audio| audio.mode.code()));
        }
        "spatialAudioTracking" => {
            if let Some(spatial_audio) = state.spatial_audio {
                applied["spatialAudioTracking"] =
                    json!(spatial_audio.music_mode.map(|mode| mode.code()));
            }
        }
        "spatialAudioContent" => {
            if let Some(spatial_audio) = state.spatial_audio {
                applied["spatialAudioContent"] = json!(spatial_audio.mode.code());
            }
        }
        "easyChat" => {
            if let Some(easy_chat) = state.easy_chat {
                applied["easyChat"] = easy_chat_json(easy_chat);
            }
        }
        "easyChatWaitTime" => {
            applied["easyChatWaitTime"] = json!(
                state
                    .easy_chat
                    .map(|easy_chat| easy_chat.wait_time.seconds())
            );
        }
        "pressSensitivity" => {
            applied["pressSensitivity"] = json!(state.press_sensitivity);
        }
        "touchTone" => {
            applied["touchTone"] = json!(state.touch_tone);
        }
        "wearingTone" => {
            applied["wearingTone"] = json!(state.settings.wearing_tone);
        }
        "ambientSoundPrompt" => {
            applied["ambientSoundPrompt"] = json!(state.settings.ambient_sound_prompt);
        }
        "buttonAction" => {
            let button = FamilyButton::LeftDoublePress;
            let observed = state
                .family_buttons
                .and_then(|buttons| buttons.status(button))
                .map(|status| status.action(tws_connected));
            applied["buttonAction"] = json!(observed);
        }
        "dualConnections" => {
            applied["dualConnections"] = json!(state.dual_connections);
        }
        "soundLeakCompensation" => {
            applied["soundLeakCompensation"] = json!(state.sound_leak_compensation);
        }
        "autoPowerOff" => {
            if let Some(auto_power_off) = state.auto_power_off {
                applied["autoPowerOff"] = json!({
                    "enabled": auto_power_off.enabled,
                    "duration": auto_power_off.duration,
                });
            }
        }
        "caseLanguage" => {
            applied["caseLanguage"] = json!(state.case_language.map(CaseLanguage::code));
        }
        "ambientSoundModeCycle" => {
            applied["ambientSoundModeCycle"] = json!(
                state
                    .settings
                    .ambient_sound_mode_cycle
                    .map(|cycle| cycle.encode())
            );
        }
        "limitHighVolume" => {
            if let Some(limiter) = state.settings.limit_high_volume {
                applied["limitHighVolume"] = json!({
                    "enabled": limiter.enabled,
                    "dbLimit": limiter.db_limit,
                    "refreshRate": limiter.refresh_rate.code(),
                });
            }
        }
        "limitHighVolumeRefreshRate" => {
            applied["limitHighVolumeRefreshRate"] = json!(
                state
                    .settings
                    .limit_high_volume
                    .map(|limiter| limiter.refresh_rate.code())
            );
        }
        "lowBatteryPrompt" => {
            applied["lowBatteryPrompt"] = json!(state.settings.low_battery_prompt);
        }
        "wearingDetection" => {
            applied["wearingDetection"] = json!(state.wearing_detection);
        }
        "ldac" => {
            applied["ldac"] = json!(state.ldac_enabled());
        }
        _ => {}
    }
    applied
}

fn bool_json(field: &str, observed: Option<bool>, requested: bool) -> Value {
    json!({
        "result": if observed == Some(requested) { "Applied" } else { "Unconfirmed" },
        field: observed,
    })
}

fn ambient_noise_canceling_json(state: DeviceState, requested: AmbientNoiseCancelingMode) -> Value {
    let observed = state.ambient_noise_canceling_mode();
    json!({
        "result": if observed == Some(requested) { "Applied" } else { "Unconfirmed" },
        "noiseCancelingSubmode": observed.map(AmbientNoiseCancelingMode::code),
    })
}

fn ambient_transparency_json(state: DeviceState, requested: TransparencyMode) -> Value {
    let observed = state.ambient_transparency_mode();
    json!({
        "result": if observed == Some(requested) { "Applied" } else { "Unconfirmed" },
        "transparencySubmode": observed.map(TransparencyMode::code),
    })
}

fn button_json(state: DeviceState, button: Button, gesture: Gesture, requested: u8) -> Value {
    let observed = state
        .buttons
        .zip(state.tws_connected)
        .and_then(|(buttons, tws_connected)| buttons.action(button, gesture, tws_connected));
    json!({
        "result": if observed == Some(requested) { "Applied" } else { "Unconfirmed" },
        "button": button.code(),
        "gesture": gesture.code(),
        "action": observed,
    })
}

/// The published form of the shared spatial-audio controls.
///
/// The stage variant is only present on a model that reports one; the D1202
/// family carries no stage variant and keeps the field out of the snapshot.
fn spatial_audio_json(controls: openscl4_session::SpatialAudioState) -> Value {
    let mut audio = json!({
        "enabled": controls.enabled,
        "mode": controls.mode.code(),
    });
    if let Some(music_mode) = controls.music_mode {
        audio["musicMode"] = json!(music_mode.code());
    }
    audio
}

/// The device snapshot plus the masked peer list when the model publishes one.
///
/// Every peer entry keeps its connection state and the opaque `PeerId` that
/// addresses it; the scenario publishes the connection flags in device order and
/// never an address or a name.
fn scenario_snapshot(handle: &SessionHandle, device: DeviceState) -> Value {
    let mut snapshot = snapshot_json(device);
    if let Some(peers) = handle.dual_connections_peers() {
        snapshot["dualConnectionsPeers"] =
            json!(peers.iter().map(|peer| peer.connected).collect::<Vec<_>>());
    }
    snapshot
}

fn mode_cycle_commands(initial: DeviceState) -> anyhow::Result<(SessionCommand, SessionCommand)> {
    if initial.model == ModelDriver::D1301 {
        let sleep_audio = initial
            .sleep_audio
            .ok_or_else(|| anyhow::anyhow!("device model is read-only in the scenario"))?;
        // The action is retained while the switch is off, so a disabled device
        // cycles the switch instead of a value the scenario could not observe.
        let enabled = sleep_audio
            .enabled
            .ok_or_else(|| anyhow::anyhow!("the device did not report a confirmed sleep switch"))?;
        return if enabled {
            let changed = match sleep_audio.action {
                PostSleepAudio::Pause => PostSleepAudio::PlayLocal,
                PostSleepAudio::PlayLocal => PostSleepAudio::Pause,
            };
            Ok((
                SessionCommand::SetPostSleepAudio(changed),
                SessionCommand::SetPostSleepAudio(sleep_audio.action),
            ))
        } else {
            Ok((
                SessionCommand::SetAutoSwitchOnceAsleep(true),
                SessionCommand::SetAutoSwitchOnceAsleep(false),
            ))
        };
    }
    if let Some(original) = initial.gaming_mode
        && initial.model.capabilities().gaming_mode_write
    {
        return Ok((
            SessionCommand::SetGamingMode(!original),
            SessionCommand::SetGamingMode(original),
        ));
    }
    let Some(original_mode) = initial.sound_mode else {
        anyhow::bail!("device model is read-only in the scenario");
    };
    if let Some(original) = initial.sound_mode_setting() {
        let target = match original_mode {
            SoundMode::NoiseCanceling | SoundMode::Transparency => SoundModeSetting::NORMAL,
            SoundMode::Normal => SoundModeSetting::NOISE_CANCELING,
            _ => anyhow::bail!("the scenario cycles normal and noise canceling modes"),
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
            "the scenario cannot restore the reported ambient mode of {}",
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
        _ => anyhow::bail!("the scenario cycles the supported ambient modes"),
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
        other => panic!("expected an applied state write, got {other:?}"),
    };
    Ok(state)
}

fn applied_json(state: DeviceState) -> Value {
    if let Some(enabled) = state.gaming_mode {
        return json!({"result": "Applied", "gamingMode": enabled});
    }
    if let Some(sleep_audio) = state.sleep_audio {
        return json!({
            "result": "Applied",
            "sleepAudio": {
                "enabled": sleep_audio.enabled,
                "action": sleep_audio.action.code(),
            },
        });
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
            UnidentifiedReason::AmbiguousModel => "ambiguousModel",
            UnidentifiedReason::IncompatibleState => "incompatibleState",
        },
    })
}

fn snapshot_json(device: DeviceState) -> Value {
    let (firmware, battery) = match device.model {
        ModelDriver::A3004
        | ModelDriver::A3005
        | ModelDriver::A3027
        | ModelDriver::A3030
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
        ModelDriver::A3936
        | ModelDriver::A3947
        | ModelDriver::D1202
        | ModelDriver::D1202C
        | ModelDriver::A3952
        | ModelDriver::A3953
        | ModelDriver::A3954
        | ModelDriver::A3955
        | ModelDriver::A3957
        | ModelDriver::A3968 => {
            let mut battery = json!({
                "leftPercent": device.battery.left,
                "rightPercent": device.battery.right,
                "casePercent": device.battery.case,
            });
            let mut firmware = dual_firmware_json(device);
            if device.model == ModelDriver::A3954 {
                firmware["case"] = json!(device.firmware_case.map(|version| version.to_string()));
                if let Some(casing) = device.battery_charging {
                    battery["charging"] = json!(casing);
                }
            }
            (firmware, battery)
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
        ModelDriver::D1301 => (
            json!({
                "left": device.firmware_left.map(|version| version.to_string()),
                "right": device.firmware_right.map(|version| version.to_string()),
            }),
            json!({
                "leftPercent": device.battery.left,
                "rightPercent": device.battery.right,
            }),
        ),
        ModelDriver::A3031
        | ModelDriver::A3909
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
    // The D1202 family reports its remaining connection settings in the
    // measured state; they are published under the shared names.
    if matches!(device.model, ModelDriver::D1202 | ModelDriver::D1202C) {
        if let Some(touch_tone) = device.touch_tone {
            snapshot["touchTone"] = json!(touch_tone);
        }
        if let Some(enabled) = device.settings.low_battery_prompt {
            snapshot["lowBatteryPrompt"] = json!(enabled);
        }
        if let Some(auto_power_off) = device.auto_power_off {
            snapshot["autoPowerOff"] = json!({
                "enabled": auto_power_off.enabled,
                "durationIndex": auto_power_off.duration,
            });
        }
        if let Some(limit) = device.settings.limit_high_volume {
            snapshot["limitHighVolume"] = json!({
                "enabled": limit.enabled,
                "dbLimit": limit.db_limit,
                "refreshRate": limit.refresh_rate.code(),
            });
        }
    }
    if let Some(mode) = device.sound_mode {
        snapshot["soundMode"] = json!(mode.code());
    }
    // Only the families that register the shared ambient sub-mode expose it as
    // a setting; the other ambient-block models report a fixed byte the legacy
    // registration does not offer.
    if device
        .model
        .capabilities()
        .ambient_noise_canceling_mode_write
        && let Some(mode) = device.ambient_noise_canceling_mode()
    {
        snapshot["noiseCancelingSubmode"] = json!(mode.code());
    }
    if device.model.capabilities().ambient_transparency_mode_write
        && let Some(mode) = device.ambient_transparency_mode()
    {
        snapshot["transparencySubmode"] = json!(mode.code());
    }
    if let Some(enabled) = device.gaming_mode {
        snapshot["gamingMode"] = json!(enabled);
    }
    if let Some(spatial_audio) = device.spatial_audio {
        snapshot["spatialAudio"] = spatial_audio_json(spatial_audio);
    }
    // The atmospheric-pressure reading is a read-only information value in the
    // legacy registration; the legacy display unit is a standard atmosphere.
    if let Some(pressure) = device.air_pressure {
        snapshot["airPressureAtm"] = json!(pressure.to_string());
    }
    if let Some(press_sensitivity) = device.press_sensitivity {
        snapshot["pressSensitivity"] = json!(press_sensitivity);
    }
    if let Some(ldac) = device.ldac {
        snapshot["ldac"] = json!(ldac);
    }
    if let Some(enabled) = device.wearing_detection {
        snapshot["wearingDetection"] = json!(enabled);
    }
    // The A3027/A3030 pair and the A3031 report their read-only connection
    // surface directly; the other families publish the same information under
    // `twsStatus` or `tws`.
    if matches!(
        device.model,
        ModelDriver::A3027 | ModelDriver::A3030 | ModelDriver::A3031
    ) {
        if let Some(connected) = device.tws_connected {
            snapshot["twsConnected"] = json!(connected);
        }
        if let Some(host_device) = device.host_device {
            snapshot["hostDevice"] = json!(host_device.code());
        }
        if let Some(enabled) = device.touch_tone {
            snapshot["touchTone"] = json!(enabled);
        }
        if let Some(enabled) = device.side_tone {
            snapshot["sideTone"] = json!(enabled);
        }
    }
    if device.model == ModelDriver::A3954 {
        a3954_settings_json(&mut snapshot, device);
    } else if device.model == ModelDriver::A3949 {
        a3949_settings_json(&mut snapshot, device);
    } else if matches!(device.model, ModelDriver::A3953 | ModelDriver::A3957) {
        liberty_settings_json(&mut snapshot, device);
    } else if let Some(enabled) = device.dual_connections {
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
    if let Some(mode) = device.listening_mode {
        snapshot["listeningMode"] = json!(mode.code());
    }
    if let Some(mode) = device.default_listening_mode {
        snapshot["defaultListeningMode"] = json!(mode.code());
    }
    if let Some(enabled) = device.noise_canceling {
        snapshot["noiseCanceling"] = json!(enabled);
    }
    if let Some(sleep_audio) = device.sleep_audio {
        snapshot["sleepAudio"] = json!({
            "enabled": sleep_audio.enabled,
            "action": sleep_audio.action.code(),
        });
    }
    snapshot
}

/// Reports the settings shared by the Liberty 4 and Liberty 5 state layouts.
fn liberty_settings_json(snapshot: &mut Value, device: DeviceState) {
    if let Some(cycle) = device.settings.ambient_sound_mode_cycle {
        snapshot["ambientSoundModeCycle"] = json!(cycle.encode());
    }
    if let Some(limit) = device.settings.limit_high_volume {
        snapshot["limitHighVolume"] = json!({
            "enabled": limit.enabled,
            "dbLimit": limit.db_limit,
            "refreshRate": limit.refresh_rate.code(),
        });
    }
    if let Some(enabled) = device.settings.wearing_tone {
        snapshot["wearingTone"] = json!(enabled);
    }
    if let Some(enabled) = device.settings.ambient_sound_prompt {
        snapshot["ambientSoundPrompt"] = json!(enabled);
    }
    if let Some(enabled) = device.settings.low_battery_prompt {
        snapshot["lowBatteryPrompt"] = json!(enabled);
    }
    if let Some(ldac) = device.ldac_enabled() {
        snapshot["ldac"] = json!(ldac);
    }
    if let Some(auto_power_off) = device.auto_power_off {
        snapshot["autoPowerOff"] = json!({
            "enabled": auto_power_off.enabled,
            "duration": auto_power_off.duration,
        });
    }
    if let Some(enabled) = device.sound_leak_compensation {
        snapshot["soundLeakCompensation"] = json!(enabled);
    }
    if let Some(enabled) = device.touch_tone {
        snapshot["touchTone"] = json!(enabled);
    }
    if let Some(enabled) = device.dual_connections {
        snapshot["dualConnections"] = json!(enabled);
    }
    family_buttons_json(snapshot, device);
    if let Some(connected) = device.tws_connected {
        snapshot["twsConnected"] = json!(connected);
    }
}

/// Reports the A3954 settings that the session reads from the measured state.
fn a3954_settings_json(snapshot: &mut Value, device: DeviceState) {
    if let Some(cycle) = device.settings.ambient_sound_mode_cycle {
        snapshot["ambientSoundModeCycle"] = json!(cycle.encode());
    }
    if let Some(limit) = device.settings.limit_high_volume {
        snapshot["limitHighVolume"] = json!({
            "enabled": limit.enabled,
            "dbLimit": limit.db_limit,
            "refreshRate": limit.refresh_rate.code(),
        });
    }
    if let Some(enabled) = device.settings.low_battery_prompt {
        snapshot["lowBatteryPrompt"] = json!(enabled);
    }
    if let Some(ldac) = device.ldac_enabled() {
        snapshot["ldac"] = json!(ldac);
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
    if let Some(features) = device.case_features {
        snapshot["caseFeatures"] = json!({
            "atmospheric": features.atmospheric,
            "remoteCamera": features.remote_camera,
            "findDevice": features.find_device,
            "caseSpatialAudio": features.case_spatial_audio,
        });
    }
    if let Some(enabled) = device.sound_leak_compensation {
        snapshot["soundLeakCompensation"] = json!(enabled);
    }
    if let Some(easy_chat) = device.easy_chat {
        snapshot["easyChat"] = easy_chat_json(easy_chat);
    }
    if let Some(language) = device.case_language {
        snapshot["caseLanguage"] = json!(language.code());
    }
    if let Some(enabled) = device.dual_connections {
        snapshot["dualConnections"] = json!(enabled);
    }
    family_buttons_json(snapshot, device);
    if let Some(connected) = device.tws_connected {
        snapshot["twsConnected"] = json!(connected);
    }
}

/// The legacy A3949 button order: left and right single, double, then long.
const A3949_BUTTON_GESTURES: [(Button, Gesture); 6] = [
    (Button::Left, Gesture::Single),
    (Button::Right, Gesture::Single),
    (Button::Left, Gesture::Double),
    (Button::Right, Gesture::Double),
    (Button::Left, Gesture::Long),
    (Button::Right, Gesture::Long),
];

/// Reports the A3949 settings that the read-only snapshot compares across
/// sessions: TWS state, the EQ preset and its bands, touch tone and both gesture
/// halves of every button entry. No serial or address is exposed.
fn a3949_settings_json(snapshot: &mut Value, device: DeviceState) {
    if let Some(connected) = device.tws_connected {
        let mut tws = json!({"connected": connected});
        if let Some(host) = device.host_device {
            tws["host"] = json!(host.code());
        }
        snapshot["twsStatus"] = tws;
    }
    if let Some(equalizer) = device.equalizer {
        snapshot["equalizer"] = json!({
            "presetId": equalizer.preset_id,
            "bands": equalizer.volume_adjustments,
        });
    }
    if let Some(enabled) = device.touch_tone {
        snapshot["touchTone"] = json!(enabled);
    }
    if let Some(buttons) = device.buttons {
        let actions: Vec<Value> = A3949_BUTTON_GESTURES
            .into_iter()
            .map(|(button, gesture)| {
                let status = buttons.status(button, gesture);
                json!({
                    "button": button.code(),
                    "gesture": gesture.code(),
                    "connected": status.map(|status| status.action(true)),
                    "disconnected": status.map(|status| status.action(false)),
                })
            })
            .collect();
        snapshot["buttonActions"] = json!(actions);
    }
}

fn family_buttons_json(snapshot: &mut Value, device: DeviceState) {
    if let Some(buttons) = device.family_buttons {
        let mut actions = serde_json::Map::new();
        for button in A3954_BUTTONS
            .into_iter()
            .filter(|button| device.model.button_supported(*button))
        {
            // A button whose action byte carries an unrecognized id is
            // unavailable on its own; the rest of the configuration stays
            // reported.
            let value = buttons.status(button).map_or(Value::Null, |status| {
                json!([status.connected_action, status.disconnected_action])
            });
            actions.insert(button.code().to_string(), value);
        }
        snapshot["buttons"] = json!(actions);
    }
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

#[cfg(test)]
mod tests {
    use std::collections::VecDeque;

    use openscl4_protocol::{Direction, encode_frame};
    use openscl4_session::IoStage;
    use openscl4_transport_mock::{VirtualA3062, VirtualA3330, VirtualA3949};

    use super::*;

    mod capture_replay {
        include!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../core/crates/session/tests/support/capture_replay.rs"
        ));
    }

    #[tokio::test(start_paused = true)]
    async fn d1202_family_never_sends_the_reset_frame_without_the_explicit_action() {
        use async_trait::async_trait;
        use bytes::Bytes;
        use openscl4_transport::{
            LinkRx, LinkTx, TransportError, TransportLink, TransportProvider,
        };
        use openscl4_transport_mock::{VirtualD1202, VirtualD1202C};
        use std::sync::{Arc, Mutex};

        // Record the real outgoing command pairs from the session; preserve the
        // opened service UUID, which distinguishes the D1202 family models.
        type Sent = Arc<Mutex<Vec<[u8; 2]>>>;
        struct Recording<P>(P, Sent);
        struct RecordedLink(Box<dyn TransportLink>, Sent);
        struct RecordedTx(Box<dyn LinkTx>, Sent);
        #[async_trait]
        impl<P: TransportProvider> TransportProvider for Recording<P> {
            async fn connect(
                &self,
                target: &ConnectTarget,
            ) -> Result<Box<dyn TransportLink>, TransportError> {
                Ok(Box::new(RecordedLink(
                    self.0.connect(target).await?,
                    self.1.clone(),
                )))
            }
        }
        impl TransportLink for RecordedLink {
            fn service_uuid(&self) -> Option<[u8; 16]> {
                self.0.service_uuid()
            }
            fn split(self: Box<Self>) -> (Box<dyn LinkTx>, Box<dyn LinkRx>) {
                let (tx, rx) = self.0.split();
                (Box::new(RecordedTx(tx, self.1)), rx)
            }
        }
        #[async_trait]
        impl LinkTx for RecordedTx {
            async fn send(&mut self, data: Bytes) -> Result<(), TransportError> {
                let command = data
                    .get(5..7)
                    .expect("command pair")
                    .try_into()
                    .expect("two command bytes");
                self.1.lock().expect("sent frames").push(command);
                self.0.send(data).await
            }
            async fn close(&mut self) {
                self.0.close().await;
            }
        }
        async fn check(provider: impl TransportProvider) {
            let sent = Sent::default();
            let handle = SessionRunner::start(
                Recording(provider, sent.clone()),
                ConnectTarget::from_mac(RedactedMac::from_octets([0; 6])),
            );
            let read = read_scenario(&handle, ScenarioAction::Read)
                .await
                .expect("read-only scenario");
            assert!(read.get("resetButtons").is_none());
            let cycle = read_scenario(&handle, ScenarioAction::CycleSettings)
                .await
                .expect("settings cycle");
            assert!(cycle["settingsCycle"].get("resetButtons").is_none());
            {
                let commands = sent.lock().expect("sent frames");
                assert!(
                    commands.contains(&[0x04, 0x81]),
                    "the gesture was actually written"
                );
                assert!(
                    !commands.contains(&[0x04, 0x82]),
                    "the settings cycle must never reset buttons"
                );
            }
            let reset = read_scenario(&handle, ScenarioAction::ResetButtons)
                .await
                .expect("explicit reset");
            assert_eq!(reset["resetButtons"]["result"], "Accepted");
            handle.close().await.expect("close the virtual link");
            assert_eq!(
                sent.lock()
                    .expect("sent frames")
                    .iter()
                    .filter(|command| **command == [0x04, 0x82])
                    .count(),
                1
            );
        }
        check(VirtualD1202).await;
        check(VirtualD1202C).await;
    }

    #[tokio::test]
    async fn a3949_mode_cycle_restores_when_the_change_read_back_fails() {
        const OFF: &[u8] = include_bytes!("../../../core/data/a3949-gaming-off.bin");
        const ON: &[u8] = include_bytes!("../../../core/data/a3949-gaming-on.bin");
        let request = |command, body: &[u8]| {
            encode_frame(Direction::Outbound, command, body).expect("outbound frame")
        };
        let state = request([0x01, 0x01], &[]);
        let mode = [0x01, 0x87];
        let ack = encode_frame(Direction::Inbound, mode, &[]).expect("mode ACK");
        let replay = capture_replay::Replay(VecDeque::from([
            (request([0x01, 0x05], &[]), None),
            (state.clone(), Some(bytes::Bytes::from_static(OFF))),
            (state.clone(), Some(bytes::Bytes::from_static(OFF))),
            (request(mode, &[1]), Some(ack.clone())),
            (state.clone(), Some(bytes::Bytes::from_static(OFF))),
            (state.clone(), None),
            // The first write reached the device. Restore from the fresh reply.
            (state.clone(), Some(bytes::Bytes::from_static(ON))),
            (request(mode, &[0]), Some(ack)),
            (state, Some(bytes::Bytes::from_static(OFF))),
        ]));
        let target = ConnectTarget::from_mac(RedactedMac::from_octets([0; 6]));
        let handle = SessionRunner::start(replay, target);
        let report = read_scenario(&handle, ScenarioAction::CycleMode).await;
        let closed = handle.close().await;
        let mut printed = Vec::new();
        write_scenario_report(&mut printed, report, closed)
            .expect_err("the change was unconfirmed");
        let report: Value = serde_json::from_slice(&printed).expect("printed mode report");
        assert!(report["modeCycle"]["changeError"].is_string());
        assert_eq!(
            report["modeCycle"]["restored"],
            json!({
                "result": "Applied", "gamingMode": false,
            })
        );
        assert_eq!(report["gamingMode"], false);
    }

    #[tokio::test]
    async fn a3949_cycle_restores_after_a_failed_read_back_and_stops() {
        let captured = include_bytes!("../../../core/data/a3949-state.bin");
        let baseline = &captured[9..captured.len() - 1];
        let mut changed = baseline.to_vec();
        changed[72] = 1;
        let request = |command, body: &[u8]| {
            encode_frame(Direction::Outbound, command, body).expect("outbound frame")
        };
        let reply = |command, body: &[u8]| {
            encode_frame(Direction::Inbound, command, body).expect("inbound frame")
        };
        let state = [0x01, 0x01];
        let tone = [0x01, 0x83];
        let replay = capture_replay::Replay(VecDeque::from([
            (request([0x01, 0x05], &[]), None),
            (request(state, &[]), Some(reply(state, baseline))),
            (request(state, &[]), Some(reply(state, baseline))),
            (request(tone, &[1]), Some(reply(tone, &[]))),
            // The first read-back is stale and the next read gets no response.
            (request(state, &[]), Some(reply(state, baseline))),
            (request(state, &[]), None),
            // The write reached the device. Restore from the now-fresh state.
            (request(state, &[]), Some(reply(state, &changed))),
            (request(tone, &[0]), Some(reply(tone, &[]))),
            (request(state, &[]), Some(reply(state, baseline))),
        ]));
        let target = ConnectTarget::from_mac(RedactedMac::from_octets([0; 6]));
        let handle = SessionRunner::start(replay, target);
        handle.confirmed_view().await.expect("confirmed startup");
        let report = run_settings_cycle(
            &handle,
            vec![
                (
                    "touchTone",
                    SessionCommand::SetTouchTone(true),
                    SessionCommand::SetTouchTone(false),
                ),
                (
                    "buttonAction",
                    SessionCommand::SetButtonAction {
                        button: Button::Left,
                        gesture: Gesture::Single,
                        action: Some(2),
                    },
                    SessionCommand::SetButtonAction {
                        button: Button::Left,
                        gesture: Gesture::Single,
                        action: None,
                    },
                ),
            ],
            |setting, after| a3949_settings_step_json(setting, after, Some(true), Button::Left),
        )
        .await;

        assert!(report["touchTone"]["changeError"].is_string());
        assert_eq!(
            report["touchTone"]["restored"],
            json!({"result": "Applied", "touchTone": false})
        );
        assert_eq!(report.get("buttonAction"), None);
        handle.close().await.expect("consume the entire replay");
    }

    #[test]
    fn a3949_cycle_refuses_a_curve_it_cannot_restore() {
        let captured = include_bytes!("../../../core/data/a3949-state.bin");
        let mut body = captured[9..captured.len() - 1].to_vec();
        body[34] = 0x79;
        let initial = ModelDriver::A3949.decode_state(&body).expect("A3949 state");
        assert!(initial.equalizer_write_available());
        let error = a3949_settings_cycle_commands(initial)
            .expect_err("the initial curve cannot be written back");
        assert!(
            error
                .to_string()
                .contains("preset 0 and curve cannot be restored")
        );
    }

    #[test]
    fn a3949_one_earbud_cycle_targets_the_present_earbud_gesture() {
        let captured = include_bytes!("../../../core/data/a3949-state.bin");
        let mut body = captured[9..captured.len() - 1].to_vec();
        // One earbud: the left level is absent and the pair reports disconnected.
        body[1] = 0;
        body[2] = u8::MAX;
        let state = ModelDriver::A3949
            .decode_state(&body)
            .expect("one-earbud A3949 state");
        assert_eq!(state.battery.left, None);
        assert_eq!(state.battery.right, Some(80));
        assert_eq!(state.tws_connected, Some(false));

        let commands = a3949_settings_cycle_commands(state).expect("one-earbud plan");
        assert!(
            !commands.iter().any(|(setting, ..)| *setting == "equalizer"),
            "EQ is unavailable with one earbud"
        );
        let (_, change, restore) = commands
            .iter()
            .find(|(setting, ..)| *setting == "buttonAction")
            .expect("the present earbud gesture step");
        for command in [change, restore] {
            let SessionCommand::SetButtonActionForTws {
                button, gesture, ..
            } = command
            else {
                panic!("the A3949 gesture step must address a TWS half");
            };
            assert_eq!(
                *button,
                Button::Right,
                "the present earbud is the right one"
            );
            assert_eq!(*gesture, Gesture::Single);
        }
    }

    #[test]
    fn a3949_gesture_side_follows_the_host_when_both_levels_are_reported() {
        let captured = include_bytes!("../../../core/data/a3949-state.bin");
        let mut body = captured[9..captured.len() - 1].to_vec();
        body[1] = 0;
        let state = ModelDriver::A3949
            .decode_state(&body)
            .expect("disconnected A3949 state");
        assert_eq!(state.host_device, Some(HostDevice::Right));
        assert_eq!(state.tws_connected, Some(false));
        assert_eq!(state.battery.left, Some(100));
        assert_eq!(state.battery.right, Some(80));

        let commands = a3949_settings_cycle_commands(state).expect("disconnected plan");
        let (_, change, _) = commands
            .iter()
            .find(|(setting, ..)| *setting == "buttonAction")
            .expect("the host earbud gesture step");
        let SessionCommand::SetButtonActionForTws { button, .. } = change else {
            panic!("the A3949 gesture step must address a TWS half");
        };
        assert_eq!(*button, Button::Right, "the host earbud is the right one");
    }

    #[test]
    fn a3949_unknown_host_skips_the_gesture_step() {
        let captured = include_bytes!("../../../core/data/a3949-state.bin");
        let mut body = captured[9..captured.len() - 1].to_vec();
        body[0] = 7;
        body[1] = 0;
        let state = ModelDriver::A3949
            .decode_state(&body)
            .expect("unknown-host A3949 state");
        assert_eq!(state.host_device, None);
        let commands = a3949_settings_cycle_commands(state).expect("plan without a gesture");
        assert!(
            !commands
                .iter()
                .any(|(setting, ..)| *setting == "buttonAction"),
            "an unknown host leaves the gesture step unavailable"
        );
    }

    #[tokio::test]
    async fn a_close_error_preserves_the_acknowledged_button_reset() {
        let target = ConnectTarget::from_mac(RedactedMac::from_octets([0; 6]));
        let handle = SessionRunner::start(VirtualA3949, target);
        let report = read_scenario(&handle, ScenarioAction::ResetButtons).await;
        handle.close().await.expect("close virtual link");
        let mut printed = Vec::new();
        let failure = write_scenario_report(
            &mut printed,
            report,
            Err(SessionError::Timeout(IoStage::Close)),
        );
        assert!(failure.is_err());
        let json: Value = serde_json::from_slice(&printed).expect("reset report");
        assert_eq!(json["resetButtons"]["result"], "Accepted");
    }

    #[tokio::test(start_paused = true)]
    async fn a_missing_button_reset_ack_prints_an_unconfirmed_report_and_fails() {
        use bytes::Bytes;

        // The A3949 reset from the session's a3949_parity fixture is sent
        // exactly once. Withhold its ACK, leaving the transport open.
        let state = Bytes::from_static(include_bytes!("../../../core/data/a3949-gaming-off.bin"));
        let request = encode_frame(Direction::Outbound, [1, 1], &[]).expect("state read");
        let replay = capture_replay::Replay(VecDeque::from([
            (
                encode_frame(Direction::Outbound, [1, 5], &[]).expect("identity"),
                None,
            ),
            (request.clone(), Some(state.clone())),
            (request, Some(state)),
            (
                Bytes::from_static(b"\x08\xee\0\0\0\x04\x82\x0a\0\x86"),
                None,
            ),
        ]));
        let target = ConnectTarget::from_mac(RedactedMac::from_octets([0; 6]));
        let handle = SessionRunner::start(replay, target);
        let report = read_scenario(&handle, ScenarioAction::ResetButtons).await;
        handle.close().await.expect("close virtual link");
        let mut printed = Vec::new();
        let failure = write_scenario_report(&mut printed, report, Ok(())).expect_err("missing ACK");
        let output: Value = serde_json::from_slice(&printed).expect("printed reset report");
        assert_eq!(output["model"], "A3949");
        assert_eq!(output["resetButtons"]["result"], "Unconfirmed");
        assert_eq!(output["resetButtons"]["error"], failure.to_string());
        assert!(failure.to_string().contains("could not be confirmed"));
    }

    #[tokio::test]
    async fn reset_buttons_is_available_for_every_model_that_registers_the_action() {
        // The explicit reset flag is not limited to A3949: any model that
        // registers the reset action accepts it outside the settings cycle.
        let target = ConnectTarget::from_mac(RedactedMac::from_octets([0; 6]));
        let handle = SessionRunner::start(VirtualA3330, target);
        let report = read_scenario(&handle, ScenarioAction::ResetButtons).await;
        let closed = handle.close().await;
        let mut printed = Vec::new();
        write_scenario_report(&mut printed, report, closed)
            .expect("the acknowledged reset completes");
        let json: Value = serde_json::from_slice(&printed).expect("reset report");
        assert_eq!(json["resetButtons"]["result"], "Accepted");
    }

    #[test]
    fn a3954_cycle_preserves_the_saved_duration_when_auto_power_off_is_inactive() {
        let captured = include_bytes!("../../../core/data/a3954-state.bin");
        let mut body = captured[9..captured.len() - 1].to_vec();
        body[143] = 0;
        let baseline = ModelDriver::A3954.decode_state(&body).expect("A3954 state");
        assert_eq!(
            baseline.auto_power_off,
            Some(AutoPowerOff {
                enabled: false,
                duration: 2
            })
        );
        let commands = a3954_settings_cycle_commands(baseline).expect("reversible settings");
        let (_, change, restore) = commands
            .into_iter()
            .find(|(setting, _, _)| *setting == "autoPowerOff")
            .expect("auto power-off step");
        assert!(matches!(
            change,
            SessionCommand::SetAutoPowerOff(AutoPowerOffSetting::Enabled(2))
        ));
        assert!(matches!(
            restore,
            SessionCommand::SetAutoPowerOff(AutoPowerOffSetting::Disabled)
        ));
    }

    #[test]
    fn a3954_cycle_refuses_a_baseline_it_cannot_restore() {
        let captured = include_bytes!("../../../core/data/a3954-state.bin");
        let mut body = captured[9..captured.len() - 1].to_vec();
        body[1] = 0;
        let one_earbud = ModelDriver::A3954
            .decode_state(&body)
            .expect("one-earbud state");
        let error = a3954_settings_cycle_commands(one_earbud).expect_err("confirmed EQ required");
        assert!(error.to_string().contains("both earbuds"));

        body[1] = 1;
        body[146] = 93;
        let unusual_limit = ModelDriver::A3954
            .decode_state(&body)
            .expect("limiter state");
        let error =
            a3954_settings_cycle_commands(unusual_limit).expect_err("writable limit required");
        assert!(error.to_string().contains("93 dB"));
    }

    #[test]
    fn liberty_5_scenario_restores_the_original_action_in_the_selected_tws_half() {
        let captured = include_bytes!("../../../core/data/a3957-state.bin");
        let mut body = captured[9..captured.len() - 1].to_vec();
        assert_eq!(body[112], 0x32);
        for (tws_connected, original) in [(true, 2), (false, 3)] {
            body[1] = u8::from(tws_connected);
            let baseline = ModelDriver::A3957.decode_state(&body).expect("A3957 state");
            let (_, change, restore) = liberty_settings_cycle_commands(baseline)
                .expect("reversible settings")
                .into_iter()
                .find(|(setting, _, _)| *setting == "buttonAction")
                .expect("gesture step");

            for (command, expected_action) in [(change, 0), (restore, original)] {
                assert!(
                    matches!(
                        command,
                        SessionCommand::SetFamilyButtonActionForTws {
                            button: FamilyButton::LeftDoublePress,
                            action: Some(action),
                            tws_connected: expected_tws,
                        } if action == expected_action && expected_tws == tws_connected
                    ),
                    "{command:?}"
                );
            }
        }
    }

    #[tokio::test]
    async fn a_source_connected_outside_the_scenario_does_not_pass_the_cycle() {
        let target = ConnectTarget::from_mac(RedactedMac::from_octets([0; 6]));
        let handle = SessionRunner::start(VirtualA3062, target);
        handle.confirmed_view().await.expect("confirmed startup");
        let peers = handle.dual_connections_peers().expect("startup peer list");
        assert!(!peers[1].connected);
        // A separate command connects the source just before the scenario pre-read.
        // On this single-thread runtime the scenario starts with the startup list.
        let other_connect = handle
            .dispatch(SessionCommand::ConnectPeer { id: peers[1].id })
            .expect("queued external connect");
        let output = read_scenario(&handle, ScenarioAction::CyclePeers(1)).await;
        other_connect
            .wait()
            .await
            .expect("external connect applied");
        assert_eq!(peer_flags(&handle), Some(vec![true, true]));
        let closed = handle.close().await;
        let mut printed = Vec::new();
        let error = write_scenario_report(&mut printed, output, closed)
            .expect_err("the scenario skipped its connect frame");
        assert!(error.to_string().contains("already connected"));
        let report: Value = serde_json::from_slice(&printed).expect("printed failure JSON");
        assert_eq!(report["peerCycle"]["restored"], Value::Null);
        assert_eq!(report["peerCycle"]["afterConnect"], json!([true, true]));
    }

    #[tokio::test]
    async fn a_lost_peer_list_after_connect_reports_the_failed_restore() {
        let target = ConnectTarget::from_mac(RedactedMac::from_octets([0; 6]));
        let handle = SessionRunner::start(VirtualA3062, target);
        handle.confirmed_view().await.expect("confirmed startup");
        let mut state = handle.subscribe();
        let scenario = read_scenario(&handle, ScenarioAction::CyclePeers(1));
        tokio::pin!(scenario);
        // Pause the caller as soon as the session confirms the connect.
        tokio::select! {
            biased;
            confirmed = state.wait_for(|view| {
                view.peers.as_ref().is_some_and(|peers| peers[1].connected)
            }) => {
                let _ = confirmed.expect("published connected peer");
            }
            _ = &mut scenario => panic!("the scenario finished before its connect was observed"),
        }
        let closed = handle.close().await;
        let mut printed = Vec::new();
        let result = write_scenario_report(&mut printed, scenario.await, closed);

        assert!(result.is_err());
        let report: Value = serde_json::from_slice(&printed).expect("printed failure JSON");
        assert_eq!(report["peerCycle"]["restored"], false);
        assert_eq!(report["peerCycle"]["restoreError"], "session closed");
    }

    #[tokio::test(start_paused = true)]
    async fn a_reordered_confirmed_list_cycles_the_selected_peer_identity() {
        // The hardware run reported the same flags at the same positions while
        // the device reorders its remembered sources between connections. The
        // scenario binds `--peer-index` to the opaque identity once, so the cycle
        // must still select, connect and restore that peer after the move.
        let target = ConnectTarget::from_mac(RedactedMac::from_octets([0; 6]));
        let handle = SessionRunner::start(VirtualA3062::with_reordered_peers(), target);
        let report = read_scenario(&handle, ScenarioAction::CyclePeers(1)).await;
        let closed = handle.close().await;
        let mut printed = Vec::new();
        write_scenario_report(&mut printed, report, closed)
            .expect("the reordered list still restores the selected source");
        let report: Value = serde_json::from_slice(&printed).expect("scenario JSON");
        assert_eq!(
            report["peerCycle"],
            json!({
                "peer": 1,
                "initial": [true, false],
                // The confirmation list serves the selected source first.
                "afterConnect": [true, true],
                "afterDisconnect": [false, true],
                "restored": true,
            }),
            "the selected identity keeps its flag through the reorder"
        );
    }

    #[tokio::test(start_paused = true)]
    async fn a_replaced_peer_identity_is_reported_instead_of_cycling_the_peer_at_its_position() {
        // The record at the selected position is another remembered device by
        // the time the action resolves. The scenario must report the identity
        // change and the unconfirmed restore, never connect the peer that took
        // the position (the strict mock would confirm such a frame and the
        // cycle would look successful).
        let target = ConnectTarget::from_mac(RedactedMac::from_octets([0; 6]));
        let handle = SessionRunner::start(VirtualA3062::replacing_the_selected_peer(), target);
        let report = read_scenario(&handle, ScenarioAction::CyclePeers(1)).await;
        let closed = handle.close().await;
        let mut printed = Vec::new();
        let error = write_scenario_report(&mut printed, report, closed)
            .expect_err("a replaced identity must not pass the cycle");
        assert!(
            error
                .to_string()
                .contains("the peer cycle could not confirm the restore"),
            "{error}"
        );
        let report: Value = serde_json::from_slice(&printed).expect("printed failure JSON");
        assert_eq!(
            report["peerCycle"]["connectError"],
            "the submitted peer is no longer in the confirmed peer list"
        );
        assert_eq!(report["peerCycle"]["afterConnect"], json!([true, false]));
        assert_eq!(report["peerCycle"]["afterDisconnect"], json!([true, false]));
        assert_eq!(report["peerCycle"]["restored"], false);
        assert_eq!(
            report["peerCycle"]["restoreError"],
            "the requested peer is not in the confirmed peer list"
        );
    }

    #[tokio::test(start_paused = true)]
    async fn an_unconfirmed_confirmation_reports_the_hardware_failure_without_a_guessed_restore() {
        // The recorded A3062 hardware report: the pre-read admitted the frame,
        // the device never delivered a complete confirmation list, so the
        // action is a typed unconfirmed failure, the list stays unavailable and
        // the restore is rejected before any frame rather than guessed.
        let target = ConnectTarget::from_mac(RedactedMac::from_octets([0; 6]));
        let handle = SessionRunner::start(VirtualA3062::without_peer_list_confirmation(), target);
        let report = read_scenario(&handle, ScenarioAction::CyclePeers(1)).await;
        let closed = handle.close().await;
        let mut printed = Vec::new();
        let error = write_scenario_report(&mut printed, report, closed)
            .expect_err("an unconfirmed confirmation must fail the cycle");
        assert_eq!(
            error.to_string(),
            "the peer cycle could not confirm the restore. Check the test source is disconnected before rerunning"
        );
        let report: Value = serde_json::from_slice(&printed).expect("printed failure JSON");
        assert_eq!(
            report["peerCycle"],
            json!({
                "peer": 1,
                "initial": [true, false],
                "afterConnect": null,
                "afterDisconnect": null,
                "connectError": "device write could not be confirmed: session timed out during Receive",
                "restoreError": "the confirmed peer list is unavailable",
                "restored": false,
            }),
            "the report keeps the observed hardware failure shape"
        );
    }

    #[test]
    fn a_confirmed_restore_no_op_does_not_report_restored() {
        // The restore pre-read already found the source disconnected, so no
        // restore frame was sent: the report must not claim a restore.
        let (restored, error) = peer_restore_outcome(Ok(false), true);
        assert!(!restored);
        assert!(
            error
                .as_deref()
                .is_some_and(|error| error.contains("no restore frame was sent")),
            "{error:?}"
        );
        // A confirmed disconnect frame with the fresh list available restores.
        assert_eq!(peer_restore_outcome(Ok(true), true), (true, None));
        // A confirmed frame whose list is unavailable, or a failed action, is
        // never reported as restored.
        assert!(!peer_restore_outcome(Ok(true), false).0);
        assert!(!peer_restore_outcome(Err("session closed".into()), true).0);
        assert_eq!(
            peer_restore_outcome(Err("session closed".into()), true).1,
            Some("session closed".into())
        );
    }

    #[test]
    fn a_close_failure_does_not_hide_the_peer_restore_report() {
        let report = json!({
            "peerCycle": {
                "peer": 1,
                "afterConnect": [true, true],
                "afterDisconnect": [true, false],
                "restored": true,
            }
        });
        let mut printed = Vec::new();
        let result = write_scenario_report(
            &mut printed,
            Ok(report.clone()),
            Err(SessionError::Timeout(IoStage::Close)),
        );

        assert!(result.is_err());
        assert_eq!(
            serde_json::from_slice::<Value>(&printed).expect("printed scenario JSON"),
            report
        );
    }

    #[test]
    fn a_restore_failure_is_reported_before_the_command_fails() {
        let report = json!({
            "peerCycle": {
                "peer": 1,
                "restoreError": "read timed out",
                "restored": false,
            }
        });
        let mut printed = Vec::new();
        let result = write_scenario_report(&mut printed, Ok(report.clone()), Ok(()));

        assert!(result.is_err());
        assert_eq!(
            serde_json::from_slice::<Value>(&printed).expect("printed failure JSON"),
            report
        );
    }

    #[test]
    fn a_settings_restore_failure_is_reported_before_the_command_fails() {
        let report = json!({
            "settingsCycle": {
                "ldac": {
                    "changeError": "write timed out",
                    "restoreError": "read timed out",
                }
            }
        });
        let mut printed = Vec::new();
        let result = write_scenario_report(&mut printed, Ok(report.clone()), Ok(()));

        let error = result.expect_err("an unrestored setting must fail the scenario");
        assert!(error.to_string().contains("did not restore ldac"));
        assert_eq!(
            serde_json::from_slice::<Value>(&printed).expect("printed failure JSON"),
            report
        );
    }
}

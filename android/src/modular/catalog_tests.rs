//! Bridge tests of the shared settings catalog and the typed setting write.
//!
//! Every test drives the exported `ModularSessionService` the same way Kotlin
//! does: it subscribes to confirmed revisions and submits a typed catalog
//! write bound to the snapshot's token and revision. The virtual transports are
//! wrapped in a recorder, so the outbound frames and the independently reported
//! state of the same write are asserted separately.

use std::{
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

use async_trait::async_trait;
use bytes::Bytes;
use openscl4_models::{
    BUTTON_RESET_COMMAND, LDAC_COMMAND, SIDE_TONE_COMMAND, SOUND_MODE_COMMAND, SoundMode,
    SoundModeSetting,
};
use openscl4_transport::{
    ConnectTarget, LinkRx, LinkTx, RedactedMac, TransportError, TransportLink, TransportProvider,
};
use openscl4_transport_mock::{
    VirtualA3062, VirtualA3876, VirtualA3909, VirtualD1301, VirtualSoundcoreDevice,
    VirtualUnknownIdentity,
};
use openscq30_lib::settings::Setting;

use super::{
    catalog::{ModularCatalogEntry, ModularSettingKind},
    service::{ModularSessionService, virtual_a3954_target},
    types::{
        ModularCommandFailure, ModularConnection, ModularRejection, ModularSessionFailure,
        ModularSessionView, ModularSnapshot, ModularTransportFailure, ModularWriteResult,
    },
};
use crate::{client::ClientSettingAvailability, serializable::AvailabilityReason};

const READY_TIMEOUT: Duration = Duration::from_secs(20);
const AUTO_SWITCH_ONCE_ASLEEP_COMMAND: [u8; 2] = [0x15, 0x8F];
const SLEEP_CONTROL_COMMAND: [u8; 2] = [0x15, 0x85];

/// Frames sent through one recorded link, in transport order.
#[derive(Clone, Default)]
struct SentFrames(Arc<Mutex<Vec<Vec<u8>>>>);

impl SentFrames {
    fn push(&self, data: &[u8]) {
        self.0
            .lock()
            .expect("the recorded frames are never poisoned")
            .push(data.to_vec());
    }

    fn frames(&self) -> Vec<Vec<u8>> {
        self.0
            .lock()
            .expect("the recorded frames are never poisoned")
            .clone()
    }

    fn count(&self) -> usize {
        self.0
            .lock()
            .expect("the recorded frames are never poisoned")
            .len()
    }

    /// Frames whose command part (after the five-byte frame prefix) is `command`.
    fn with_command(&self, command: [u8; 2]) -> Vec<Vec<u8>> {
        self.frames()
            .into_iter()
            .filter(|frame| frame.get(5..7) == Some(command.as_slice()))
            .collect()
    }

    /// The body of each recorded frame with `command`, without header or checksum.
    fn bodies(&self, command: [u8; 2]) -> Vec<Vec<u8>> {
        self.with_command(command)
            .into_iter()
            .map(|frame| frame_body(&frame).to_vec())
            .collect()
    }
}

/// A Soundcore frame carries a nine-byte header and the additive checksum byte.
fn frame_body(frame: &[u8]) -> &[u8] {
    assert!(
        frame.len() >= 10,
        "a complete checksummed frame: {frame:02x?}"
    );
    &frame[9..frame.len() - 1]
}

/// A provider that records every outbound frame before forwarding it to the
/// virtual device.
struct RecordingProvider<P> {
    inner: P,
    frames: SentFrames,
}

#[async_trait]
impl<P: TransportProvider> TransportProvider for RecordingProvider<P> {
    async fn connect(
        &self,
        target: &ConnectTarget,
    ) -> Result<Box<dyn TransportLink>, TransportError> {
        let link = self.inner.connect(target).await?;
        Ok(Box::new(RecordingLink {
            inner: link,
            frames: self.frames.clone(),
        }))
    }
}

struct RecordingLink {
    inner: Box<dyn TransportLink>,
    frames: SentFrames,
}

impl TransportLink for RecordingLink {
    fn split(self: Box<Self>) -> (Box<dyn LinkTx>, Box<dyn LinkRx>) {
        let (tx, rx) = self.inner.split();
        (
            Box::new(RecordingTx {
                inner: tx,
                frames: self.frames,
            }),
            rx,
        )
    }
}

struct RecordingTx {
    inner: Box<dyn LinkTx>,
    frames: SentFrames,
}

#[async_trait]
impl LinkTx for RecordingTx {
    async fn send(&mut self, data: Bytes) -> Result<(), TransportError> {
        self.frames.push(&data);
        self.inner.send(data).await
    }

    async fn close(&mut self) {
        self.inner.close().await;
    }
}

/// A provider that closes the link as soon as the given write frame has left.
///
/// The virtual device still receives the frame, but no acknowledgement or
/// read-back can reach the session afterwards: the transport reports the
/// disconnect at the next read. This reproduces a write interrupted by the
/// loss of the link.
struct CutLinkAfterWrite<P> {
    inner: P,
    command: [u8; 2],
    cut: Arc<AtomicBool>,
    error: TransportError,
}

#[async_trait]
impl<P: TransportProvider> TransportProvider for CutLinkAfterWrite<P> {
    async fn connect(
        &self,
        target: &ConnectTarget,
    ) -> Result<Box<dyn TransportLink>, TransportError> {
        let link = self.inner.connect(target).await?;
        Ok(Box::new(CutLink {
            inner: link,
            command: self.command,
            cut: Arc::clone(&self.cut),
            error: self.error,
        }))
    }
}

struct CutLink {
    inner: Box<dyn TransportLink>,
    command: [u8; 2],
    cut: Arc<AtomicBool>,
    error: TransportError,
}

impl TransportLink for CutLink {
    fn split(self: Box<Self>) -> (Box<dyn LinkTx>, Box<dyn LinkRx>) {
        let (tx, rx) = self.inner.split();
        (
            Box::new(CutTx {
                inner: tx,
                command: self.command,
                cut: Arc::clone(&self.cut),
                error: self.error,
            }),
            Box::new(CutRx {
                inner: rx,
                cut: self.cut,
                error: self.error,
            }),
        )
    }
}

struct CutTx {
    inner: Box<dyn LinkTx>,
    command: [u8; 2],
    cut: Arc<AtomicBool>,
    error: TransportError,
}

#[async_trait]
impl LinkTx for CutTx {
    async fn send(&mut self, data: Bytes) -> Result<(), TransportError> {
        if self.cut.load(Ordering::SeqCst) {
            return Err(self.error);
        }
        let is_cut_write = data.get(5..7) == Some(self.command.as_slice());
        let result = self.inner.send(data).await;
        if is_cut_write {
            self.cut.store(true, Ordering::SeqCst);
        }
        result
    }

    async fn close(&mut self) {
        self.inner.close().await;
    }
}

struct CutRx {
    inner: Box<dyn LinkRx>,
    cut: Arc<AtomicBool>,
    error: TransportError,
}

#[async_trait]
impl LinkRx for CutRx {
    async fn recv(&mut self) -> Result<Bytes, TransportError> {
        if self.cut.load(Ordering::SeqCst) {
            return Err(self.error);
        }
        self.inner.recv().await
    }
}

fn open_recorded(
    provider: impl TransportProvider + 'static,
    target: ConnectTarget,
) -> (Arc<ModularSessionService>, SentFrames) {
    let frames = SentFrames::default();
    let service = ModularSessionService::new();
    service
        .open_with(
            RecordingProvider {
                inner: provider,
                frames: frames.clone(),
            },
            target,
        )
        .expect("the virtual session opens");
    (service, frames)
}

fn open_a3954() -> (Arc<ModularSessionService>, SentFrames) {
    open_recorded(VirtualSoundcoreDevice, virtual_a3954_target())
}

fn open_a3062() -> (Arc<ModularSessionService>, SentFrames) {
    open_recorded(
        VirtualA3062,
        ConnectTarget {
            mac: RedactedMac::from_octets([0; 6]),
            service: None,
        },
    )
}

fn model_target() -> ConnectTarget {
    ConnectTarget {
        mac: RedactedMac::from_octets([0; 6]),
        service: None,
    }
}

fn wait_for(
    service: &ModularSessionService,
    predicate: impl Fn(&ModularSessionView) -> bool,
) -> ModularSessionView {
    let deadline = Instant::now() + READY_TIMEOUT;
    loop {
        let view = service.current_view();
        if predicate(&view) {
            return view;
        }
        assert!(
            Instant::now() < deadline,
            "the session did not publish the expected view before the timeout (revision {}, {:?})",
            view.revision,
            view.connection
        );
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn wait_for_ready(service: &ModularSessionService) -> ModularSessionView {
    wait_for(service, |view| {
        matches!(view.connection, ModularConnection::Ready { .. })
    })
}

fn snapshot_of(view: &ModularSessionView) -> &ModularSnapshot {
    match &view.connection {
        ModularConnection::Ready { snapshot } => snapshot,
        other => panic!("expected a ready snapshot, got {other:?}"),
    }
}

fn catalog_entry<'a>(
    view: &'a ModularSessionView,
    setting_id: &str,
) -> Option<&'a ModularCatalogEntry> {
    snapshot_of(view)
        .catalog
        .iter()
        .find(|entry| entry.setting_id.0.to_string() == setting_id)
}

fn bool_json(value: bool) -> String {
    format!("{{\"type\":\"bool\",\"value\":{value}}}")
}

fn string_json(value: &str) -> String {
    format!("{{\"type\":\"string\",\"value\":\"{value}\"}}")
}

fn i32_json(value: i32) -> String {
    format!("{{\"type\":\"i32\",\"value\":{value}}}")
}

/// Submits a catalog write bound to the snapshot's token and revision.
fn write_setting(
    service: &ModularSessionService,
    view: &ModularSessionView,
    setting_id: &str,
    value_json: &str,
) -> ModularWriteResult {
    service
        .write_setting(
            view.session_token,
            view.revision,
            setting_id.to_owned(),
            value_json.to_owned(),
        )
        .expect("a write against a confirmed snapshot is a typed result")
}

fn expect_applied(result: ModularWriteResult) -> ModularSnapshot {
    match result {
        ModularWriteResult::Applied { snapshot } => snapshot,
        other => panic!("expected a read-back confirmation, got {other:?}"),
    }
}

#[test]
fn the_confirmed_snapshot_publishes_the_shared_catalog_on_its_revision() {
    let (service, _frames) = open_a3954();
    let view = wait_for_ready(&service);
    assert!(view.session_token > 0, "an open session carries a token");
    assert!(view.revision > 0, "the ready revision is published");
    let snapshot = snapshot_of(&view);
    assert!(
        !snapshot.catalog.is_empty(),
        "the confirmed state has a catalog"
    );

    let ldac = catalog_entry(&view, "ldac").expect("the A3954 reports LDAC");
    assert_eq!(ldac.kind, ModularSettingKind::Control);
    assert_eq!(ldac.category.0.to_string(), "miscellaneous");
    assert_eq!(ldac.setting_id.0.to_string(), "ldac");
    assert_eq!(ldac.availability, ClientSettingAvailability::Available);
    let Setting::Toggle {
        value: ldac_enabled,
    } = &ldac.setting.0
    else {
        panic!("LDAC is a toggle: {:?}", ldac.setting.0);
    };
    assert_eq!(
        *ldac_enabled,
        snapshot
            .ldac
            .expect("the pilot LDAC projection reports the flag")
            .enabled,
        "the catalog row and the pilot projection read the same confirmed state"
    );

    let mode = catalog_entry(&view, "ambientSoundMode").expect("the A3954 reports its mode");
    let Setting::Select { setting, value } = &mode.setting.0 else {
        panic!("the mode is a select: {:?}", mode.setting.0);
    };
    assert_eq!(
        setting
            .options
            .iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>(),
        vec!["Normal", "NoiseCanceling", "Transparency"]
    );
    assert_eq!(value.as_ref(), "NoiseCanceling");
    assert_eq!(
        snapshot.mode,
        Some(super::types::ModularSoundMode::NoiseCanceling)
    );

    // `false` stays a boolean value, `None` stays an absent selection and a
    // missing catalog row is neither of them.
    let cycle = catalog_entry(&view, "normalModeInCycle").expect("the mode cycle is reported");
    let Setting::Toggle {
        value: cycle_enabled,
    } = &cycle.setting.0
    else {
        panic!("the cycle flag is a toggle: {:?}", cycle.setting.0);
    };
    assert!(!*cycle_enabled, "a false toggle is published as false");
    let triple = catalog_entry(&view, "leftTriplePress").expect("the triple press is reported");
    let Setting::OptionalSelect {
        value: triple_value,
        ..
    } = &triple.setting.0
    else {
        panic!(
            "the button gesture is an optional select: {:?}",
            triple.setting.0
        );
    };
    assert_eq!(
        *triple_value, None,
        "an unassigned gesture is absent, not a string"
    );
    let profile =
        catalog_entry(&view, "presetEqualizerProfile").expect("the profile select exists");
    let Setting::PresetEqualizerProfileSelect {
        presets,
        value: profile_value,
        ..
    } = &profile.setting.0
    else {
        panic!("the preset select is published: {:?}", profile.setting.0);
    };
    assert_eq!(presets.len(), 22);
    assert_eq!(
        *profile_value, None,
        "a custom curve selects no factory profile"
    );

    let firmware = catalog_entry(&view, "firmwareVersionLeft").expect("the firmware is reported");
    assert_eq!(firmware.kind, ModularSettingKind::Information);
    assert_eq!(firmware.category.0.to_string(), "deviceInformation");
    assert_eq!(
        firmware.setting.0,
        Setting::Information {
            value: "04.29".into(),
            translated_value: "04.29".into(),
        }
    );
    assert_eq!(firmware.availability, ClientSettingAvailability::Available);

    let reset =
        catalog_entry(&view, "resetButtonsToDefault").expect("the button reset action exists");
    assert_eq!(reset.kind, ModularSettingKind::Action);
    assert_eq!(reset.category.0.to_string(), "general");
    assert_eq!(reset.setting.0, Setting::Action);

    // A row the model does not report, a model-specific setting of another
    // model and a targeted read outside this catalog's state scope are absent.
    assert!(catalog_entry(&view, "noiseCancelingMode").is_none());
    assert!(catalog_entry(&view, "sideTone").is_none());
    assert!(catalog_entry(&view, "autoStopTimer").is_none());
    assert!(catalog_entry(&view, "alarm1Time").is_none());

    // Every id is the legacy camelCase spelling and round-trips through SettingId.
    let mut ids = Vec::with_capacity(snapshot.catalog.len());
    for entry in &snapshot.catalog {
        let id = entry.setting_id.0;
        let spelling = id.to_string();
        assert_eq!(
            spelling
                .parse::<openscq30_lib::settings::SettingId>()
                .expect("a valid setting id"),
            id
        );
        let expected_kind = match &entry.setting.0 {
            Setting::Information { .. } => ModularSettingKind::Information,
            Setting::Action | Setting::ImportString { .. } => ModularSettingKind::Action,
            _ => ModularSettingKind::Control,
        };
        assert_eq!(
            entry.kind, expected_kind,
            "{spelling} is classified by its shared variant"
        );
        ids.push(spelling);
    }
    let unique: std::collections::HashSet<_> = ids.iter().collect();
    assert_eq!(unique.len(), ids.len(), "catalog ids are unique");
    assert!(ids.iter().any(|id| id == "ldac"));

    let _ = service.close_session();
}

#[test]
fn the_shared_availability_rule_reaches_the_catalog_and_refuses_before_a_frame() {
    let (service, frames) = open_recorded(VirtualA3909, model_target());
    let view = wait_for_ready(&service);
    let unavailable = ClientSettingAvailability::Unavailable {
        reason: AvailabilityReason::RequiresBothEarbuds,
    };
    for id in ["volumeAdjustments", "presetEqualizerProfile"] {
        let entry = catalog_entry(&view, id).expect("the A3909 reports the curve setting");
        assert_eq!(
            entry.availability, unavailable,
            "{id} follows the shared one-earbud rule"
        );
    }
    let curves = match &catalog_entry(&view, "volumeAdjustments")
        .expect("the curve is reported")
        .setting
        .0
    {
        Setting::Equalizer { value, .. } => value.clone(),
        other => panic!("the curve is an equalizer: {other:?}"),
    };
    let value = serde_json::json!({"type": "i16Vec", "value": curves}).to_string();
    let before = frames.count();
    let result = write_setting(&service, &view, "volumeAdjustments", &value);
    assert_eq!(
        result,
        ModularWriteResult::Rejected {
            reason: ModularRejection::UnavailableSetting,
        }
    );
    assert_eq!(
        frames.count(),
        before,
        "an unavailable catalog setting sends no write frame"
    );
    let _ = service.close_session();
}

#[test]
fn an_a3954_ldac_catalog_toggle_is_confirmed_by_fresh_state_and_reversible() {
    let (service, frames) = open_a3954();
    let ready = wait_for_ready(&service);
    let ldac = catalog_entry(&ready, "ldac").expect("the A3954 reports LDAC");
    let Setting::Toggle {
        value: initially_enabled,
    } = &ldac.setting.0
    else {
        panic!("LDAC is a toggle");
    };
    let initially_enabled = *initially_enabled;

    let result = write_setting(&service, &ready, "ldac", &bool_json(!initially_enabled));
    let snapshot = expect_applied(result);
    let confirmed = snapshot.ldac.expect("the state still reports LDAC").enabled;
    assert_eq!(
        confirmed, !initially_enabled,
        "the fresh read-back confirms the toggle"
    );
    let entry = snapshot
        .catalog
        .iter()
        .find(|entry| entry.setting_id.0.to_string() == "ldac")
        .expect("the confirmed snapshot carries the catalog");
    assert_eq!(
        entry.setting.0,
        Setting::Toggle { value: confirmed },
        "the confirmed catalog row reports the same fresh value"
    );
    assert_eq!(
        frames.bodies(LDAC_COMMAND),
        vec![vec![u8::from(!initially_enabled)]],
        "the catalog command writes the measured LDAC flag"
    );
    let changed = wait_for(&service, |view| {
        view.revision > ready.revision
            && matches!(
                &view.connection,
                ModularConnection::Ready { snapshot }
                    if snapshot.ldac.is_some_and(|ldac| ldac.enabled == !initially_enabled)
            )
    });
    assert_eq!(changed.session_token, ready.session_token);

    // Restore the original value on the revision the fresh state published.
    let result = write_setting(&service, &changed, "ldac", &bool_json(initially_enabled));
    let snapshot = expect_applied(result);
    assert_eq!(
        snapshot.ldac.expect("the state still reports LDAC").enabled,
        initially_enabled
    );
    assert_eq!(
        frames.bodies(LDAC_COMMAND),
        vec![
            vec![u8::from(!initially_enabled)],
            vec![u8::from(initially_enabled)]
        ],
        "the restore is one more measured LDAC frame with the original value"
    );
    let restored = wait_for(&service, |view| {
        view.revision > changed.revision
            && matches!(
                &view.connection,
                ModularConnection::Ready { snapshot }
                    if snapshot.ldac.is_some_and(|ldac| ldac.enabled == initially_enabled)
            )
    });
    assert_eq!(
        catalog_entry(&restored, "ldac")
            .map(|entry| entry.setting.0.clone())
            .expect("the catalog is on the restored revision"),
        Setting::Toggle {
            value: initially_enabled
        }
    );
    let _ = service.close_session();
}

#[test]
fn a3954_mode_write_restores_the_remembered_strength_through_the_shared_catalog() {
    let (service, frames) = open_a3954();
    let ready = wait_for_ready(&service);
    assert_eq!(snapshot_of(&ready).mode_position, Some(11));
    assert_eq!(
        catalog_entry(&ready, "ambientSoundMode").map(|entry| entry.setting.0.clone()),
        Some(Setting::Select {
            setting: openscq30_lib::settings::Select {
                options: ["Normal", "NoiseCanceling", "Transparency"]
                    .iter()
                    .map(|option| std::borrow::Cow::Borrowed(*option))
                    .collect(),
                localized_options: ["Normal", "Noise canceling", "Transparency"]
                    .iter()
                    .map(|label| (*label).to_owned())
                    .collect(),
            },
            value: std::borrow::Cow::Borrowed("NoiseCanceling"),
        })
    );

    let changed = expect_applied(write_setting(
        &service,
        &ready,
        "ambientSoundMode",
        &string_json("Normal"),
    ));
    assert_eq!(changed.mode, Some(super::types::ModularSoundMode::Normal));
    assert_eq!(changed.mode_position, Some(6));
    assert_eq!(
        frames.bodies(SOUND_MODE_COMMAND),
        vec![vec![2, 6, 0, 1]],
        "the shared command translates Normal to its measured mode and position"
    );

    let normal = wait_for(&service, |view| {
        view.revision > ready.revision
            && matches!(
                &view.connection,
                ModularConnection::Ready { snapshot } if snapshot.mode_position == Some(6)
            )
    });
    let restored = expect_applied(write_setting(
        &service,
        &normal,
        "ambientSoundMode",
        &string_json("NoiseCanceling"),
    ));
    assert_eq!(
        restored.mode_position,
        Some(11),
        "selecting the mode again restores the strength remembered from the confirmed state"
    );
    assert_eq!(
        frames.bodies(SOUND_MODE_COMMAND),
        vec![vec![2, 6, 0, 1], vec![0, 11, 0, 1]],
        "the restore frame carries the remembered position, not the legacy minimum"
    );
    let _ = service.close_session();
}

#[test]
fn a3062_side_tone_is_a_different_catalog_setting_confirmed_by_fresh_state() {
    let (service, frames) = open_a3062();
    let ready = wait_for_ready(&service);
    assert!(
        catalog_entry(&ready, "sideTone").is_some(),
        "the A3062 reports its side-tone toggle"
    );
    let side_tone = catalog_entry(&ready, "sideTone").expect("the side tone exists");
    let Setting::Toggle {
        value: initially_enabled,
    } = &side_tone.setting.0
    else {
        panic!("the side tone is a toggle: {:?}", side_tone.setting.0);
    };
    let initially_enabled = *initially_enabled;

    let changed = expect_applied(write_setting(
        &service,
        &ready,
        "sideTone",
        &bool_json(!initially_enabled),
    ));
    let entry = changed
        .catalog
        .iter()
        .find(|entry| entry.setting_id.0.to_string() == "sideTone")
        .expect("the fresh snapshot carries its catalog");
    assert_eq!(
        entry.setting.0,
        Setting::Toggle {
            value: !initially_enabled
        }
    );
    assert_eq!(
        frames.bodies(SIDE_TONE_COMMAND),
        vec![vec![u8::from(!initially_enabled)]],
        "the A3062 side-tone write uses its own measured command"
    );
    let next = wait_for(&service, |view| {
        view.revision > ready.revision
            && matches!(
                &view.connection,
                ModularConnection::Ready { snapshot }
                    if snapshot
                        .catalog
                        .iter()
                        .any(|entry| entry.setting_id.0.to_string() == "sideTone"
                            && entry.setting.0 == Setting::Toggle { value: !initially_enabled })
            )
    });
    let restored = expect_applied(write_setting(
        &service,
        &next,
        "sideTone",
        &bool_json(initially_enabled),
    ));
    let entry = restored
        .catalog
        .iter()
        .find(|entry| entry.setting_id.0.to_string() == "sideTone")
        .expect("the restored snapshot carries its catalog");
    assert_eq!(
        entry.setting.0,
        Setting::Toggle {
            value: initially_enabled
        }
    );
    assert_eq!(
        frames.bodies(SIDE_TONE_COMMAND),
        vec![
            vec![u8::from(!initially_enabled)],
            vec![u8::from(initially_enabled)]
        ]
    );
    let _ = service.close_session();
}

#[test]
fn a_sleep_audio_value_already_in_state_is_reported_without_a_write_frame() {
    let (service, frames) = open_recorded(VirtualD1301, model_target());
    let ready = wait_for_ready(&service);
    let entry =
        catalog_entry(&ready, "autoSwitchOnceAsleep").expect("the D1301 reports sleep audio");
    assert_eq!(entry.kind, ModularSettingKind::Control);
    let Setting::Select { value, .. } = &entry.setting.0 else {
        panic!("the sleep audio choice is a select: {:?}", entry.setting.0);
    };
    let initially_selected = value.to_string();
    assert_eq!(initially_selected, "PauseAudio");

    // The shared command starts with the enable flag; the fresh pre-read finds
    // the configured action already in effect and the session reports
    // AlreadyInState without sending the enable write.
    let result = write_setting(
        &service,
        &ready,
        "autoSwitchOnceAsleep",
        &string_json(&initially_selected),
    );
    let ModularWriteResult::AlreadyInState { snapshot } = result else {
        panic!("the same confirmed sleep-audio choice is AlreadyInState, got {result:?}");
    };
    assert!(
        snapshot.catalog.iter().any(|entry| {
            entry.setting_id.0.to_string() == "autoSwitchOnceAsleep"
                && matches!(
                    &entry.setting.0,
                    Setting::Select { value, .. } if value.as_ref() == initially_selected
                )
        }),
        "the confirmed catalog keeps the unchanged choice"
    );
    assert!(
        frames
            .with_command(AUTO_SWITCH_ONCE_ASLEEP_COMMAND)
            .is_empty(),
        "AlreadyInState sends no enable write frame"
    );

    // AlreadyInState publishes no new revision, so the same snapshot revision
    // still binds the next action. Another action is the second command of the
    // shared two-step write: the enable flag already matches, so only the
    // measured sleep-control frame is sent, and its fresh read-back confirms
    // the action.
    let changed = expect_applied(write_setting(
        &service,
        &ready,
        "autoSwitchOnceAsleep",
        &string_json("PlayLocalAudio"),
    ));
    assert!(changed.catalog.iter().any(|entry| {
        entry.setting_id.0.to_string() == "autoSwitchOnceAsleep"
            && matches!(
                &entry.setting.0,
                Setting::Select { value, .. } if value.as_ref() == "PlayLocalAudio"
            )
    }));
    assert!(
        frames
            .with_command(AUTO_SWITCH_ONCE_ASLEEP_COMMAND)
            .is_empty(),
        "the switch was already enabled, so its fresh pre-read sends no frame"
    );
    assert_eq!(
        frames.bodies(SLEEP_CONTROL_COMMAND),
        vec![vec![0xFF, 0xFF, 0xFF, 1]],
        "the post-sleep action is the measured sleep-control frame for PlayLocalAudio"
    );
    let paused = wait_for(&service, |view| view.revision > ready.revision);
    let restored = expect_applied(write_setting(
        &service,
        &paused,
        "autoSwitchOnceAsleep",
        &string_json(&initially_selected),
    ));
    assert!(restored.catalog.iter().any(|entry| {
        entry.setting_id.0.to_string() == "autoSwitchOnceAsleep"
            && matches!(
                &entry.setting.0,
                Setting::Select { value, .. } if value.as_ref() == initially_selected
            )
    }));
    assert_eq!(
        frames.bodies(SLEEP_CONTROL_COMMAND),
        vec![vec![0xFF, 0xFF, 0xFF, 1], vec![0xFF, 0xFF, 0xFF, 0]],
        "restoring the action sends the measured frame with the original action"
    );
    let _ = service.close_session();
}

#[test]
fn an_acknowledged_action_is_accepted_and_not_reported_as_applied() {
    let (service, frames) = open_a3954();
    let ready = wait_for_ready(&service);
    let result = write_setting(&service, &ready, "resetButtonsToDefault", &bool_json(true));
    let ModularWriteResult::Accepted { snapshot } = result else {
        panic!("the acknowledged button reset is Accepted, got {result:?}");
    };
    assert_eq!(snapshot.model, "A3954");
    assert_eq!(
        frames.bodies(BUTTON_RESET_COMMAND),
        vec![Vec::<u8>::new()],
        "the reset action is one acknowledged frame without a body"
    );
    // The value is a write-only action: there is no readable reset value and the
    // action is not presented as an Applied change of a setting.
    assert_eq!(
        catalog_entry(&ready, "resetButtonsToDefault").map(|entry| entry.kind),
        Some(ModularSettingKind::Action)
    );
    let _ = service.close_session();
}

#[test]
fn a_lost_confirmation_is_a_typed_failure_and_keeps_the_devices_fresh_state() {
    let provider = VirtualSoundcoreDevice::with_first_sound_mode_mismatch(
        SoundModeSetting {
            mode: SoundMode::NoiseCanceling,
            position: 10,
        },
        SoundModeSetting {
            mode: SoundMode::NoiseCanceling,
            position: 8,
        },
    );
    let (service, frames) = open_recorded(provider, virtual_a3954_target());
    let ready = wait_for_ready(&service);
    assert_eq!(snapshot_of(&ready).mode_position, Some(10));
    assert_eq!(
        catalog_entry(&ready, "ambientSoundMode").map(|entry| entry.setting.0.clone()),
        Some(Setting::Select {
            setting: openscq30_lib::settings::Select {
                options: ["Normal", "NoiseCanceling", "Transparency"]
                    .iter()
                    .map(|option| std::borrow::Cow::Borrowed(*option))
                    .collect(),
                localized_options: ["Normal", "Noise canceling", "Transparency"]
                    .iter()
                    .map(|label| (*label).to_owned())
                    .collect(),
            },
            value: std::borrow::Cow::Borrowed("NoiseCanceling"),
        })
    );

    let result = write_setting(&service, &ready, "ambientSoundMode", &string_json("Normal"));
    assert_eq!(
        result,
        ModularWriteResult::Failed {
            failure: ModularCommandFailure::Unconfirmed,
        },
        "an acknowledged write whose read-back disagrees is Unconfirmed, never Applied"
    );
    assert_eq!(
        frames.bodies(SOUND_MODE_COMMAND),
        vec![vec![2, 6, 0, 0]],
        "the write reached the wire before the device reported a different state"
    );
    let after = wait_for(&service, |view| {
        view.revision > ready.revision
            && matches!(
                &view.connection,
                ModularConnection::Ready { snapshot } if snapshot.mode_position == Some(8)
            )
    });
    assert_eq!(
        snapshot_of(&after).mode,
        Some(super::types::ModularSoundMode::NoiseCanceling),
        "the screen keeps the state the device actually reported"
    );
    let _ = service.close_session();
}

#[test]
fn a_link_lost_after_the_write_frame_is_disconnected_and_keeps_the_last_confirmed_state() {
    let cut = Arc::new(AtomicBool::new(false));
    let provider = CutLinkAfterWrite {
        inner: VirtualSoundcoreDevice,
        command: LDAC_COMMAND,
        cut: Arc::clone(&cut),
        error: TransportError::Disconnected,
    };
    let (service, frames) = open_recorded(provider, virtual_a3954_target());
    let ready = wait_for_ready(&service);
    let Setting::Toggle {
        value: initially_enabled,
    } = &catalog_entry(&ready, "ldac")
        .expect("the A3954 reports LDAC")
        .setting
        .0
    else {
        panic!("LDAC is a toggle");
    };
    let initially_enabled = *initially_enabled;

    let result = write_setting(&service, &ready, "ldac", &bool_json(!initially_enabled));
    assert_eq!(
        result,
        ModularWriteResult::Failed {
            failure: ModularCommandFailure::Disconnected,
        },
        "a link lost after the write frame is Disconnected, not Applied"
    );
    assert_eq!(
        frames.bodies(LDAC_COMMAND),
        vec![vec![u8::from(!initially_enabled)]],
        "the write frame did leave before the link was lost"
    );
    let failed = wait_for(&service, |view| {
        matches!(view.connection, ModularConnection::Failed { .. })
    });
    let ModularConnection::Failed {
        last_confirmed: Some(snapshot),
        ..
    } = failed.connection
    else {
        panic!("the failed revision retains the last confirmed snapshot: {failed:?}");
    };
    assert_eq!(
        snapshot
            .ldac
            .expect("the retained snapshot reports LDAC")
            .enabled,
        initially_enabled,
        "the interrupted write is not shown as applied"
    );
    assert!(
        snapshot
            .catalog
            .iter()
            .any(|entry| entry.setting_id.0.to_string() == "ldac"
                && entry.setting.0
                    == Setting::Toggle {
                        value: initially_enabled
                    }),
        "the retained catalog still carries the last confirmed value"
    );
    // A failed session is closed best-effort; its typed close failure is the
    // already observed link loss.
    let _ = service.close_session();
}

#[test]
fn a_link_closed_after_the_write_frame_interrupts_the_confirmation() {
    let cut = Arc::new(AtomicBool::new(false));
    let provider = CutLinkAfterWrite {
        inner: VirtualSoundcoreDevice,
        command: LDAC_COMMAND,
        cut: Arc::clone(&cut),
        error: TransportError::Closed,
    };
    let (service, frames) = open_recorded(provider, virtual_a3954_target());
    let ready = wait_for_ready(&service);
    let Setting::Toggle {
        value: initially_enabled,
    } = &catalog_entry(&ready, "ldac")
        .expect("the A3954 reports LDAC")
        .setting
        .0
    else {
        panic!("LDAC is a toggle");
    };
    let result = write_setting(&service, &ready, "ldac", &bool_json(!initially_enabled));
    let ModularWriteResult::Failed {
        failure: ModularCommandFailure::ConfirmationInterrupted { failure },
    } = result
    else {
        panic!("a closed link after the write frame interrupts the confirmation, got {result:?}");
    };
    assert!(
        matches!(
            failure,
            ModularSessionFailure::Transport {
                failure: ModularTransportFailure::Closed | ModularTransportFailure::Disconnected,
                ..
            } | ModularSessionFailure::Closed
        ),
        "the interruption carries the typed link cause: {failure:?}"
    );
    assert_eq!(
        frames.bodies(LDAC_COMMAND),
        vec![vec![u8::from(!initially_enabled)]],
        "the write frame left before the confirmation was interrupted"
    );
    let _ = service.close_session();
}

#[test]
fn stale_tokens_revisions_and_invalid_requests_are_refused_before_any_frame() {
    let (service, frames) = open_a3954();
    let ready = wait_for_ready(&service);
    let Setting::Toggle {
        value: initially_enabled,
    } = &catalog_entry(&ready, "ldac")
        .expect("the A3954 reports LDAC")
        .setting
        .0
    else {
        panic!("LDAC is a toggle");
    };
    let initially_enabled = *initially_enabled;
    let before = frames.count();

    // Stale revision: the next revision of the snapshot has not been requested.
    let stale_revision = service
        .write_setting(
            ready.session_token,
            ready.revision + 1,
            "ldac".to_owned(),
            bool_json(!initially_enabled),
        )
        .expect("a typed refusal");
    assert_eq!(
        stale_revision,
        ModularWriteResult::Rejected {
            reason: ModularRejection::StaleRevision,
        }
    );
    // Stale token: a token that does not name the active service session.
    let stale_token = service
        .write_setting(
            ready.session_token + 1,
            ready.revision,
            "ldac".to_owned(),
            bool_json(!initially_enabled),
        )
        .expect("a typed refusal");
    assert_eq!(
        stale_token,
        ModularWriteResult::Rejected {
            reason: ModularRejection::StaleSession,
        }
    );

    // Unknown setting id, a setting absent from this model, a read-only row, a
    // malformed value, a wrong value type, an unknown option and an out-of-range
    // number are all typed refusals before a frame can leave.
    for (id, value, reason) in [
        (
            "somethingNew",
            bool_json(true),
            ModularRejection::UnsupportedSetting,
        ),
        (
            "noiseCancelingMode",
            string_json("Adaptive"),
            ModularRejection::UnsupportedSetting,
        ),
        (
            "firmwareVersionLeft",
            string_json("04.29"),
            ModularRejection::UnsupportedSetting,
        ),
        (
            "ldac",
            "{not json".to_owned(),
            ModularRejection::InvalidValue,
        ),
        (
            "ldac",
            "{\"type\":\"somethingElse\",\"value\":1}".to_owned(),
            ModularRejection::InvalidValue,
        ),
        ("ldac", string_json("true"), ModularRejection::InvalidValue),
        (
            "ambientSoundMode",
            bool_json(true),
            ModularRejection::InvalidValue,
        ),
        (
            "ambientSoundMode",
            string_json("Bogus"),
            ModularRejection::InvalidValue,
        ),
        (
            "limitHighVolumeDbLimit",
            i32_json(50),
            ModularRejection::InvalidValue,
        ),
        (
            "limitHighVolumeDbLimit",
            i32_json(91),
            ModularRejection::InvalidValue,
        ),
        (
            "resetButtonsToDefault",
            bool_json(false),
            ModularRejection::InvalidValue,
        ),
    ] {
        let result = write_setting(&service, &ready, id, &value);
        assert_eq!(
            result,
            ModularWriteResult::Rejected { reason },
            "{id} with {value} is refused with its typed reason"
        );
    }
    assert_eq!(
        frames.count(),
        before,
        "every refused request leaves without sending a frame"
    );
    assert_eq!(
        snapshot_of(&ready)
            .ldac
            .expect("LDAC is still reported")
            .enabled,
        initially_enabled
    );

    // A successful write advances the confirmed revision; the earlier revision
    // can no longer write even with the same token.
    let changed = expect_applied(write_setting(
        &service,
        &ready,
        "ldac",
        &bool_json(!initially_enabled),
    ));
    assert_eq!(
        changed.ldac.expect("LDAC reported").enabled,
        !initially_enabled
    );
    let advanced = wait_for(&service, |view| {
        view.revision > ready.revision
            && matches!(
                &view.connection,
                ModularConnection::Ready { snapshot }
                    if snapshot.ldac.is_some_and(|ldac| ldac.enabled == !initially_enabled)
            )
    });
    let ldac_frames = frames.with_command(LDAC_COMMAND).len();
    let old_revision = service
        .write_setting(
            advanced.session_token,
            ready.revision,
            "ldac".to_owned(),
            bool_json(initially_enabled),
        )
        .expect("a typed refusal");
    assert_eq!(
        old_revision,
        ModularWriteResult::Rejected {
            reason: ModularRejection::StaleRevision,
        }
    );
    assert_eq!(
        frames.with_command(LDAC_COMMAND).len(),
        ldac_frames,
        "the stale revision cannot send another write frame"
    );

    // A new service session has a new token even when its own revisions start
    // over; the old token is a typed StaleSession against the new session.
    let old_token = ready.session_token;
    let _ = service.close_session();
    service.open().expect("reopen the virtual A3954");
    let reopened = wait_for_ready(&service);
    assert!(
        reopened.session_token > old_token,
        "a reopened session never reuses the previous token"
    );
    let stale_after_reopen = service
        .write_setting(
            old_token,
            reopened.revision,
            "ldac".to_owned(),
            bool_json(initially_enabled),
        )
        .expect("a typed refusal");
    assert_eq!(
        stale_after_reopen,
        ModularWriteResult::Rejected {
            reason: ModularRejection::StaleSession,
        }
    );
    let restored = expect_applied(write_setting(
        &service,
        &reopened,
        "ldac",
        &bool_json(initially_enabled),
    ));
    assert_eq!(
        restored.ldac.expect("LDAC reported").enabled,
        initially_enabled
    );
    let _ = service.close_session();
}

#[test]
fn an_unknown_model_stays_read_only_without_a_catalog_or_a_write() {
    let (service, frames) = open_recorded(VirtualUnknownIdentity, model_target());
    let read_only = wait_for(&service, |view| {
        matches!(view.connection, ModularConnection::ReadOnly { .. })
    });
    let ModularConnection::ReadOnly {
        reason,
        model,
        last_confirmed,
    } = &read_only.connection
    else {
        panic!("expected a read-only connection: {read_only:?}");
    };
    assert_eq!(
        *reason,
        super::types::ModularReadOnlyReason::UnknownIdentity
    );
    assert_eq!(*model, None);
    assert!(
        last_confirmed.is_none(),
        "no state is invented for an unknown model"
    );
    assert!(read_only.session_token > 0);
    let before = frames.count();
    let result = service
        .write_setting(
            read_only.session_token,
            read_only.revision,
            "ldac".to_owned(),
            bool_json(false),
        )
        .expect("a typed refusal");
    assert_eq!(
        result,
        ModularWriteResult::Rejected {
            reason: ModularRejection::ReadOnly,
        }
    );
    assert_eq!(
        frames.count(),
        before,
        "an unknown model sends no write frame"
    );
    let _ = service.close_session();
}

#[test]
fn no_device_identifier_reaches_the_catalog_snapshot() {
    let (service, _frames) = open_a3954();
    let view = wait_for_ready(&service);
    let debug = format!("{view:?}");
    assert!(!debug.contains("DEMO0000000"));
    assert!(
        !debug
            .split(|character: char| !character.is_ascii_hexdigit() && character != ':')
            .any(|token| {
                let parts: Vec<&str> = token.split(':').collect();
                parts.len() == 6 && parts.iter().all(|part| part.len() == 2)
            }),
        "the catalog snapshot must not carry a Bluetooth address"
    );
    let _ = service.close_session();
}

#[test]
fn a_3876_zero_range_value_stays_distinct_from_a_false_toggle() {
    let (service, _frames) = open_recorded(VirtualA3876, model_target());
    let view = wait_for_ready(&service);
    let balance = catalog_entry(&view, "volumeBalance").expect("the A3876 reports volume balance");
    assert_eq!(
        balance.setting.0,
        Setting::I32Range {
            setting: openscq30_lib::settings::Range {
                range: -6..=6,
                step: 1,
            },
            value: 0,
        }
    );
    assert_eq!(balance.kind, ModularSettingKind::Control);
    let toggle = snapshot_of(&view)
        .catalog
        .iter()
        .find(|entry| matches!(entry.setting.0, Setting::Toggle { value: false }))
        .expect("the A3876 also reports a false toggle");
    assert_ne!(
        toggle.setting.0, balance.setting.0,
        "zero and false keep their own typed values"
    );
    // The zero value is a valid write of the range.
    let result = write_setting(&service, &view, "volumeBalance", &i32_json(0));
    assert!(
        matches!(
            result,
            ModularWriteResult::Applied { .. } | ModularWriteResult::AlreadyInState { .. }
        ),
        "zero passes the range validation: {result:?}"
    );
    let _ = service.close_session();
}

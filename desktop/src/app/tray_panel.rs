//! The tray panel's transport-free view contract and its shared presentation rules.
//!
//! W1 defines what a tray panel or menu may show and which actions it offers; W5/W6 execute the actions through the
//! existing session paths, W3 renders the contract and W7 connects the window. The types here carry only safe,
//! localized presentation data: no MAC, serial, source name or transport reaches them and the `Debug`
//! implementations never print an identifier.

use std::{
    fmt,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
};

use openscl4_models::{DeviceState, ModelDriver};
use openscq30_i18n::Translate;
use openscq30_lib::{
    DeviceModel,
    client::{
        availability::{AvailabilityReason, SettingAvailability, setting_availability},
        battery::{BatteryLabel, DeviceBattery, with_missing_earbud},
        catalog::{self, Readout},
        sound_mode::ambient_mode_label,
    },
    settings::{Setting, SettingId},
};

use crate::{
    controller::DeviceSnapshot,
    model::{battery::is_only_one_earbud_connected, device_art::DeviceArt},
    overview, rows, view,
};

/// The connection stage the tray shows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TrayPanelConnection {
    /// No device target is selected.
    #[default]
    NoDevice,
    /// The selected target is being opened or synchronized.
    Connecting,
    /// The session confirmed a snapshot for the selected target; its data is current and writes are allowed.
    Ready,
    /// The link is recovering; the last confirmed snapshot stays visible and every write is closed.
    Recovering,
    /// The target is not connected; the last confirmed snapshot may still be shown, marked by this stage, and no
    /// write is admitted.
    Disconnected,
    /// The last attempt failed; the view offers Retry and writes are closed.
    Failed,
}

/// The battery slot of a reading. The panel names the slot; the battery rules own the values.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TrayBatterySlot {
    /// The left earbud.
    Left,
    /// The right earbud.
    Right,
    /// The charging case.
    Case,
    /// The single battery of the whole device.
    Device,
}

/// One battery reading: `None` is an unknown charge, while `Some(0)` is a real zero percent.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TrayPanelBattery {
    pub slot: TrayBatterySlot,
    pub percent: Option<u8>,
}

/// One sound mode the device offers. `key` is the stable protocol value (never an index), `label` is localized.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TrayPanelMode {
    pub key: String,
    pub label: String,
    pub enabled: bool,
}

/// How a saved quick preset relates to the confirmed state.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TrayPresetState {
    /// The device does not have the preset's enabled values.
    #[default]
    NotApplied,
    /// The device has the preset's enabled values.
    MatchesCurrent,
    /// The preset was applied last on this connection and its enabled values still match.
    AppliedLast,
}

/// One saved quick preset. `key` names the record (not an index); `name` is the user's saved name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TrayPanelPreset {
    pub key: String,
    pub name: String,
    pub state: TrayPresetState,
    pub enabled: bool,
    /// An opaque version token of the saved record this view offered. It changes when the record's content is
    /// replaced under the same name, so a request admitted from an older view cannot apply the replacement. It is
    /// never rendered and never carries the saved values themselves.
    pub revision: u64,
}

/// The reported result of a tray command. The values only grow by adding variants; 0, 1 and 2 are the Slint state
/// indices W3 renders.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TrayPanelNotice {
    #[default]
    None,
    /// A command or a saved-preset application did not succeed for a reason that does not fit the sound-mode
    /// distinctions below.
    CommandFailed,
    PartialPreset,
    /// A sound-mode change was refused before a frame was written: the device kept its previous value.
    ModeRejected,
    /// A sound-mode change may have reached the device (sent, timed out, or the link or its confirmation was lost)
    /// without being confirmed: the current value is unknown.
    ModeUnconfirmed,
}

/// One setting a saved quick preset writes, named by the shared setting id.
///
/// The localized name is produced by [`Self::label`] in the app's current language instead of being stored with the
/// result, so a language change re-localizes the same result. `setting` is the stable key (its `&'static str`
/// spelling is the localization key the window already uses for the presets page).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TrayPresetField {
    /// The shared setting identifier naming the preset field.
    pub setting: SettingId,
}

impl TrayPresetField {
    /// A preset field of `setting`.
    pub const fn new(setting: SettingId) -> Self {
        Self { setting }
    }

    /// The setting's localized name in the app's current language.
    pub fn label(&self) -> String {
        self.setting.translate()
    }
}

/// Why a saved quick preset stopped before confirming every enabled field.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TrayPresetStopReason {
    /// The device did not confirm the requested value of the field (a read-back mismatch or a refusal).
    NotConfirmed,
    /// The field was unavailable in the confirmed device state, so no write frame was sent for it. `reason` is the
    /// shared availability cause (for example one earbud for an LDAC field) and can be localized the same way the
    /// settings pages localize it.
    Unavailable { reason: AvailabilityReason },
    /// The write was interrupted before it could be confirmed; `may_have_written` says whether the unfinished write
    /// may have reached the device.
    Interrupted { may_have_written: bool },
    /// The command failed without a typed per-field result; no field of the stop is known.
    Failed,
}

/// The typed result of the last tray preset application that did not end in a full success.
///
/// It accompanies [`TrayPanelNotice::CommandFailed`] and [`TrayPanelNotice::PartialPreset`]. In a partial result the
/// device confirmed `confirmed_fields` and did not confirm `unconfirmed_field` for `reason`; the confirmed fields are
/// changes the panel may name, and the preset is not marked applied. For the modular session `unconfirmed_field` is
/// where the sequential application stopped; the legacy client applies its fields as one batch, so there it is the
/// first non-`Applied` outcome and not necessarily a chronological stop. `notice` is repeated here so a renderer
/// holding only this value can choose the wording. A full success clears the result.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TrayPresetResult {
    /// The saved preset key/name the result belongs to.
    pub preset: String,
    /// The notice shown for this result: `CommandFailed` or `PartialPreset`.
    pub notice: TrayPanelNotice,
    /// The fields the device confirmed, in application order; empty for a plain failure.
    pub confirmed_fields: Vec<TrayPresetField>,
    /// The first field the device did not confirm; `None` when every reported outcome was `Applied` (for example a
    /// link that dropped after the last field).
    pub unconfirmed_field: Option<TrayPresetField>,
    /// Why the field was not confirmed (or why the result is incomplete).
    pub reason: TrayPresetStopReason,
}

/// Which tray command family last wrote [`TrayPanelView::notice`].
///
/// The panel has one notice slot: a later command's notice replaces an earlier one. [`TrayPresetResult`] describes
/// the current notice only while this owner is `Preset`; W7 must not show stale preset detail for a `Mode` notice.
/// Both producers — the sound-mode notice and the preset progress — stamp every notice change from the one
/// [`TrayNoticeClock`] their window shares; the later sequence owns `notice_owner` and `notice_sequence`, and a
/// success that clears an older notice also advances the sequence of its family.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TrayPanelNoticeOwner {
    /// The sound-mode command of W5 produced the notice.
    Mode,
    /// A saved-preset application of W6 produced the notice.
    Preset,
}

/// The one monotonic notice clock the sound-mode notice and the preset progress of a window share.
///
/// A notice change of either family — a failure, a partial preset result, a success that clears an earlier notice, a
/// refused action or a reset — takes the next value. The view adapters compare the two producers' last values and
/// show only the later one's notice, so a success clears the other family's older notice and an old result cannot
/// come back after it was replaced. Clones share the counter, which lets the pilot's asynchronous mode completion
/// stamp from the same clock as the preset progress.
#[derive(Clone, Debug, Default)]
pub struct TrayNoticeClock(Arc<AtomicU64>);

impl TrayNoticeClock {
    /// The next sequence value; strictly later than every value this clock handed out before.
    pub fn tick(&self) -> u64 {
        self.0.fetch_add(1, Ordering::Relaxed) + 1
    }
}

/// The per-connection progress of the tray's preset action: the preset waiting to confirm and the last typed result.
///
/// Both backends own one. The W6 handlers call [`Self::begin`] when the existing preset path accepted a request and
/// update it only from that command's typed completion ([`Self::succeed`], [`Self::finish`]); the view adapters copy
/// it into [`TrayPanelView::pending_preset`], [`TrayPanelView::notice`] and [`TrayPanelView::preset_result`].
/// A connection that stops being `Ready` calls [`Self::connection_left_ready`]: the pending mark goes at once while a
/// result the session still reports is admitted when it arrives. A new target or attempt calls [`Self::reset`],
/// which drops the pending mark, the in-flight identity and the result. A progress made with [`Self::default`]
/// stamps its own clock; the window constructs it with [`Self::with_clock`] to share the clock with the mode notice.
#[derive(Clone, Debug, Default)]
pub struct TrayPresetProgress {
    /// The preset the view shows as waiting to confirm; cleared when the connection stage stops being Ready.
    pending: Option<String>,
    /// The preset whose command is running, kept through a link loss until its typed result arrives or the attempt
    /// ends. It makes a late result of an earlier attempt or another target inadmissible.
    active: Option<String>,
    result: Option<TrayPresetResult>,
    /// The enabled fields of the tracked preset that the modular path could not write (its `skipped` count).
    skipped: u32,
    /// The sequence of the last preset notice change from the shared [`TrayNoticeClock`]: every `begin`, `succeed`,
    /// `finish` and `reset` takes the next value. The view carries it so a renderer can order the preset notice
    /// against the sound-mode notice.
    sequence: u64,
    /// The clock shared with the window's sound-mode notice (see [`TrayNoticeClock`]).
    clock: TrayNoticeClock,
}

impl TrayPresetProgress {
    /// Preset progress whose notice changes are stamped from `clock`, the same clock the window's sound-mode notice
    /// uses. [`Self::default`] keeps a clock of its own for tests that inspect one producer alone.
    pub fn with_clock(clock: TrayNoticeClock) -> Self {
        Self {
            clock,
            ..Self::default()
        }
    }

    /// The preset key the view shows as pending, when one is in flight on a Ready connection.
    pub fn pending(&self) -> Option<&str> {
        self.pending.as_deref()
    }

    /// The typed result of the last preset application that failed or stopped partially.
    pub fn result(&self) -> Option<&TrayPresetResult> {
        self.result.as_ref()
    }

    /// How many enabled fields of the tracked preset were outside the modular write path; 0 when every enabled field
    /// was requested. It stays after a successful application (the preset was applied with those fields left out)
    /// and clears when a new application starts or the tracker resets.
    pub fn skipped(&self) -> u32 {
        self.skipped
    }

    /// The sequence of the last preset notice change; see [`TrayPanelNoticeOwner`].
    pub fn sequence(&self) -> u64 {
        self.sequence
    }

    fn advance(&mut self) {
        self.sequence = self.clock.tick();
    }

    /// Records the number of enabled fields the modular write path leaves out for the preset being applied.
    pub fn set_skipped(&mut self, skipped: u32) {
        self.skipped = skipped;
    }

    /// The existing preset path accepted an application of `preset`: it becomes pending and the previous result and
    /// skipped count are cleared. The caller records the count of enabled fields outside the modular write path with
    /// [`Self::set_skipped`] right after `begin`.
    pub fn begin(&mut self, preset: &str) {
        self.pending = Some(preset.to_owned());
        self.active = Some(preset.to_owned());
        self.result = None;
        self.skipped = 0;
        self.advance();
    }

    /// The connection stopped being Ready: the pending mark goes, the in-flight command may still report its typed
    /// result. The result remains while the view is stale; it is replaced by the result or a new application.
    pub fn connection_left_ready(&mut self) {
        self.pending = None;
    }

    /// The tracked application of `preset` succeeded: the pending mark and any previous result clear. Returns whether
    /// this progress was following that preset; a report of another target or attempt changes nothing.
    pub fn succeed(&mut self, preset: &str) -> bool {
        if self.active.as_deref() != Some(preset) {
            return false;
        }
        self.pending = None;
        self.active = None;
        self.result = None;
        self.advance();
        true
    }

    /// The tracked application of `preset` ended with the typed result `notice` and the fields `confirmed_fields`,
    /// leaving `unconfirmed_field` unconfirmed for `reason`. Returns whether this progress was following that preset.
    pub fn finish(
        &mut self,
        preset: &str,
        notice: TrayPanelNotice,
        confirmed_fields: Vec<TrayPresetField>,
        unconfirmed_field: Option<TrayPresetField>,
        reason: TrayPresetStopReason,
    ) -> bool {
        if self.active.as_deref() != Some(preset) {
            return false;
        }
        debug_assert_ne!(notice, TrayPanelNotice::None);
        self.pending = None;
        self.active = None;
        self.result = Some(TrayPresetResult {
            preset: preset.to_owned(),
            notice,
            confirmed_fields,
            unconfirmed_field,
            reason,
        });
        self.advance();
        true
    }

    /// Forgets the pending mark, the in-flight preset and the result (a new target, a new attempt or an explicit
    /// disconnect).
    pub fn reset(&mut self) {
        self.pending = None;
        self.active = None;
        self.result = None;
        self.skipped = 0;
        self.advance();
    }
}

/// An opaque stamp of the target attempt and connection generation a view was built for.
///
/// The release window fills `target` with its `tray_epoch` and `attempt` with `0` (the legacy controller exposes no
/// session generation); the modular pilot fills `target` with its attempt `epoch` and `attempt` with the
/// `SessionView.generation`. The counters are not device data and its `Debug` never prints them.
///
/// W5/W6/W7 capture the stamp through [`TrayPanelView::admit`] (`TrayPanelRequest`), keep it while the command is
/// pending, and check [`TrayPanelView::still_admits`] against the current view before sending or applying a result.
/// [`TrayPanelView::accepts`] admits a new action only on a live, not-busy view. When the target changes or a new
/// connection generation starts the stamp changes, so an action from before the switch is rejected even when the new
/// target offers the same mode or preset key (two devices of one model).
#[derive(Clone, Copy, Default, PartialEq, Eq, Hash)]
pub struct TrayPanelStamp {
    target: u64,
    attempt: u64,
}

impl TrayPanelStamp {
    /// Builds a stamp from opaque target-attempt and connection-generation counters; neither is an identifier.
    pub const fn new(target: u64, attempt: u64) -> Self {
        Self { target, attempt }
    }
}

impl fmt::Debug for TrayPanelStamp {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("TrayPanelStamp(..)")
    }
}

/// The common tray panel view for the panel and the menu. Every field is safe to show: no transport, MAC, serial,
/// source name or personal path belongs here.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TrayPanelView {
    /// The safe localized model name, such as "Liberty 4 Pro". Empty without a device target.
    pub device_name: String,
    /// The stock illustration key; `None` means the shared/Headphones illustration.
    pub art: Option<DeviceArt>,
    /// The connection stage; only `Ready` makes the confirmed data current and admits writes.
    pub connection: TrayPanelConnection,
    /// The last confirmed battery readings; retained as stale through `Recovering` and `Disconnected`.
    pub batteries: Vec<TrayPanelBattery>,
    /// The offered sound modes, in the device's order.
    pub modes: Vec<TrayPanelMode>,
    /// The index of the confirmed current mode; `None` when the device reports no confirmed mode.
    pub mode_index: Option<usize>,
    /// The saved quick presets of the confirmed model.
    pub presets: Vec<TrayPanelPreset>,
    /// The mode key a command is waiting to confirm; never counted as the confirmed selection.
    pub pending_mode: Option<String>,
    /// The preset key a command is waiting to confirm.
    pub pending_preset: Option<String>,
    /// The last command result shown in the panel; `None` after a success, a new selection or a reset, including
    /// when that event cleared the other command family's older notice.
    pub notice: TrayPanelNotice,
    /// Which command family last wrote the shown notice; `None` when no notice is shown.
    pub notice_owner: Option<TrayPanelNoticeOwner>,
    /// The sequence of the latest notice change from the shared [`TrayNoticeClock`]; the larger value is the later
    /// event. A success that clears an earlier notice also advances it. W7 uses it with [`Self::notice_owner`] to
    /// tell the current notice from an older result the other producer still stores.
    pub notice_sequence: u64,
    /// How many enabled fields of the preset last applied were outside the modular write path (0 when every enabled
    /// field was requested). W7 shows the existing "Settings not applied: {}." wording for a non-zero count; it stays
    /// after a successful application and clears when a new application starts or the target changes.
    pub preset_skipped: u32,
    /// The typed detail of the last preset result: the preset, the fields the device confirmed before a partial
    /// stop, the field it did not confirm and why. `None` on success, before any result and after a reset. It stays
    /// stored while a later sound-mode notice is shown; W7 renders it only through [`Self::preset_notice`].
    pub preset_result: Option<TrayPresetResult>,
    /// Whether the Connect action is available.
    pub can_connect: bool,
    /// Whether the Retry action is available.
    pub can_retry: bool,
    /// The opaque target/attempt stamp of this view; W3 does not render it, W5/W6/W7 compare it through
    /// [`Self::admit`]/[`Self::still_admits`]/[`Self::accepts`].
    pub stamp: TrayPanelStamp,
}

impl TrayPanelView {
    /// Whether a command is waiting to confirm; a pending mode or preset is not the confirmed selection.
    pub fn busy(&self) -> bool {
        self.pending_mode.is_some() || self.pending_preset.is_some()
    }

    /// Whether the view shows current confirmed data and admits writes.
    pub fn is_current(&self) -> bool {
        self.connection == TrayPanelConnection::Ready
    }

    /// The typed preset result while the preset command owns the shown notice.
    ///
    /// A later mode notice can replace [`Self::notice`] while an older preset result remains stored; W7 must render
    /// preset details only through this accessor (or the same owner check) so it does not name a stale preset.
    pub fn preset_notice(&self) -> Option<&TrayPresetResult> {
        if self.notice_owner == Some(TrayPanelNoticeOwner::Preset) {
            self.preset_result.as_ref()
        } else {
            None
        }
    }

    /// Whether this view offers `action`, ignoring whether a command is already pending.
    fn offers(&self, action: &TrayPanelAction) -> bool {
        match action {
            TrayPanelAction::Open | TrayPanelAction::Quit => true,
            TrayPanelAction::Connect => self.can_connect,
            TrayPanelAction::Retry => self.can_retry,
            TrayPanelAction::ChooseMode(key) => {
                self.is_current()
                    && self
                        .modes
                        .iter()
                        .any(|mode| mode.enabled && mode.key == *key)
            }
            TrayPanelAction::ApplyPreset(key) => {
                self.is_current()
                    && self
                        .presets
                        .iter()
                        .any(|preset| preset.enabled && preset.key == *key)
            }
        }
    }

    /// Whether this view currently admits a new `action`.
    ///
    /// Open and Quit are always available. Connect needs `can_connect`, Retry needs `can_retry`; a mode or preset
    /// write needs a current (`Ready`) view, a not-busy view, and an offered, enabled entry with that stable key.
    /// A key that belonged to a previous target or has been removed is rejected.
    pub fn accepts(&self, action: &TrayPanelAction) -> bool {
        match action {
            TrayPanelAction::Open | TrayPanelAction::Quit => true,
            _ => !self.busy() && self.offers(action),
        }
    }

    /// Admits `action` and stamps it with this view's target and connection generation. A handler keeps the
    /// returned request while the command is pending and checks [`Self::still_admits`] against the current view
    /// before letting its result or a queued click reach the session.
    pub fn admit(&self, action: TrayPanelAction) -> Option<TrayPanelRequest> {
        if !self.accepts(&action) {
            return None;
        }
        let preset_revision = match &action {
            TrayPanelAction::ApplyPreset(key) => self
                .presets
                .iter()
                .find(|preset| preset.key == *key && preset.enabled)
                .map_or(0, |preset| preset.revision),
            _ => 0,
        };
        Some(TrayPanelRequest {
            action,
            stamp: self.stamp,
            preset_revision,
        })
    }

    /// Admits a main-window Retry of the failed sound mode `key` while only a preset is pending.
    ///
    /// A mode already waiting for its own completion refuses the Retry; a non-ready link or an unoffered or
    /// disabled mode also refuses it. A pending preset does not own the failed mode's retry and does not
    /// block this admission: the retry is shown as a deferred pending mode, keeping this view's target
    /// stamp and the tray panel busy until the preset's typed end, when the Backend revalidates it against
    /// the confirmed state before dispatching anything.
    pub fn admit_mode_retry(&self, key: &str) -> Option<TrayPanelRequest> {
        if self.pending_mode.is_some() {
            return None;
        }
        let action = TrayPanelAction::ChooseMode(key.to_owned());
        if !self.offers(&action) {
            return None;
        }
        Some(TrayPanelRequest {
            action,
            stamp: self.stamp,
            preset_revision: 0,
        })
    }

    /// Whether this view is still the generation that admitted `request` and still offers its action.
    ///
    /// Unlike [`Self::accepts`] this ignores `busy`: the pending command is the request being checked, and a result
    /// of that request must still reach a session of the same target generation.
    pub fn still_admits(&self, request: &TrayPanelRequest) -> bool {
        if self.stamp != request.stamp || !self.offers(&request.action) {
            return false;
        }
        match &request.action {
            TrayPanelAction::ApplyPreset(key) => self.presets.iter().any(|preset| {
                preset.key == *key && preset.enabled && preset.revision == request.preset_revision
            }),
            _ => true,
        }
    }
}

/// The stable mode key of the optional Airplane Mode tile in the tray panel and menu.
pub const TRAY_AIRPLANE_MODE_KEY: &str = "AirplaneMode";

/// Applies the user's Airplane Mode tray-item choice to a view.
///
/// With `visible == true` the view is unchanged. With `visible == false` only the `AirplaneMode` mode is removed:
/// every other mode keeps its order, key and enabled flag. The confirmed mode index is resolved again by its key,
/// so indices after the removed tile shift; it becomes `None` when the confirmed mode itself was the hidden one (or
/// no confirmed mode existed). A pending hidden mode stays in `pending_mode`: the tile is no longer drawn, but
/// `busy()` remains true and every other action stays disabled until the accepted command's result arrives.
pub fn apply_airplane_mode_visibility(view: &mut TrayPanelView, visible: bool) {
    if visible {
        return;
    }
    let selected_key = view
        .mode_index
        .and_then(|index| view.modes.get(index))
        .map(|mode| mode.key.clone());
    view.modes.retain(|mode| mode.key != TRAY_AIRPLANE_MODE_KEY);
    view.mode_index =
        selected_key.and_then(|key| view.modes.iter().position(|mode| mode.key == key));
}

/// A tray action together with the stamp of the view that offered it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TrayPanelRequest {
    pub action: TrayPanelAction,
    pub stamp: TrayPanelStamp,
    /// The saved record's version token when this request was admitted; only meaningful for `ApplyPreset`.
    pub preset_revision: u64,
}

/// The events the panel and the menu can ask the application to perform. W7 routes them; W5/W6 execute them through
/// the existing session paths. Modes and presets travel by their stable key, never by a list index.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TrayPanelAction {
    /// Show and raise the main window.
    Open,
    /// Quit the app, releasing the session and its transport.
    Quit,
    /// Connect the selected target again.
    Connect,
    /// Repeat the action that failed.
    Retry,
    /// Select the sound mode with this stable key.
    ChooseMode(String),
    /// Apply the saved quick preset with this stable key.
    ApplyPreset(String),
}

/// The release client's model for a modular driver, derived from the shared public code rather than a second table.
pub fn device_model(model: ModelDriver) -> Option<DeviceModel> {
    format!("Soundcore{}", model.code()).parse().ok()
}

/// The safe localized name and stock illustration key of a confirmed modular state.
pub fn state_name_art(state: &DeviceState) -> (String, Option<DeviceArt>) {
    match device_model(state.model) {
        Some(model) => (view::model_name(model), view::model_art(model)),
        None => (state.model.code().to_owned(), None),
    }
}

/// The battery readings of a legacy snapshot through the shared overview battery rule and missing-earbud rule.
pub fn batteries_from_snapshot(snapshot: &DeviceSnapshot) -> Vec<TrayPanelBattery> {
    let one_earbud = is_only_one_earbud_connected(&snapshot.settings);
    overview::batteries(snapshot, one_earbud)
        .into_iter()
        .map(|battery| TrayPanelBattery {
            slot: match battery.label {
                0 => TrayBatterySlot::Left,
                1 => TrayBatterySlot::Right,
                2 => TrayBatterySlot::Case,
                _ => TrayBatterySlot::Device,
            },
            percent: battery
                .known
                .then(|| (battery.progress.clamp(0.0, 1.0) * 100.0).round() as u8),
        })
        .collect()
}

fn battery_slot(label: BatteryLabel) -> TrayBatterySlot {
    match label {
        BatteryLabel::Left => TrayBatterySlot::Left,
        BatteryLabel::Right => TrayBatterySlot::Right,
        BatteryLabel::Case => TrayBatterySlot::Case,
        BatteryLabel::Battery => TrayBatterySlot::Device,
    }
}

/// The battery readings of a confirmed modular state.
///
/// A slot the model has (its TWS sides, its case when the model reports one, or its single device battery) keeps its
/// place with an unknown charge when the state reports no level; `with_missing_earbud` supplies the missing side of
/// a one-earbud reading. The percent itself comes from the confirmed state, so a real zero stays `Some(0)`.
pub fn batteries_from_state(state: &DeviceState) -> Vec<TrayPanelBattery> {
    let capabilities = state.model.capabilities();
    let has_earbuds = state.tws_connected.is_some()
        || state.battery.left.is_some()
        || state.battery.right.is_some();
    let mut batteries = Vec::new();
    let mut add = |label: BatteryLabel, percent: Option<u8>| {
        batteries.push(DeviceBattery {
            label,
            value: percent.map_or_else(|| "—".to_owned(), |percent| format!("{percent}%")),
            progress: percent.map(|percent| f32::from(percent) / 100.0),
        });
    };
    if has_earbuds {
        add(BatteryLabel::Left, state.battery.left);
        add(BatteryLabel::Right, state.battery.right);
    }
    if capabilities.case_battery || state.battery.case.is_some() {
        add(BatteryLabel::Case, state.battery.case);
    }
    if state.battery.device.is_some() || !has_earbuds {
        add(BatteryLabel::Battery, state.battery.device);
    }
    with_missing_earbud(batteries, state.tws_connected == Some(false))
        .into_iter()
        .map(|battery| TrayPanelBattery {
            slot: battery_slot(battery.label),
            percent: battery
                .progress
                .map(|progress| (progress.clamp(0.0, 1.0) * 100.0).round() as u8),
        })
        .collect()
}

/// The sound modes of a confirmed modular state through the shared catalog's `AmbientSoundMode` entry, whose option
/// order and model filter are the shared sound-mode rules. Labels use the shared localized ambient-mode names.
pub fn modes_from_state(state: &DeviceState, enabled: bool) -> (Vec<TrayPanelMode>, Option<usize>) {
    let Some(Setting::Select { setting, value }) =
        catalog::setting(state, &Readout::default(), SettingId::AmbientSoundMode)
    else {
        return (Vec::new(), None);
    };
    let index = setting.options.iter().position(|option| option == &value);
    let modes = setting
        .options
        .iter()
        .map(|option| {
            let key = option.to_string();
            let label = ambient_mode_label(&key).unwrap_or_else(|| key.clone());
            TrayPanelMode {
                key,
                label,
                enabled,
            }
        })
        .collect();
    (modes, index)
}

/// The sound modes of a legacy snapshot through the shared `rows::mode_view` rule; a mode is only enabled while the
/// view is live and the shared setting availability allows a write.
pub fn modes_from_snapshot(
    snapshot: &DeviceSnapshot,
    scale_preferred: bool,
    enabled: bool,
) -> (Vec<TrayPanelMode>, Option<usize>) {
    let Some(view) = rows::mode_view(snapshot, scale_preferred) else {
        return (Vec::new(), None);
    };
    let setting_id: &'static str = SettingId::AmbientSoundMode.into();
    let writable = enabled
        && matches!(
            setting_availability(&snapshot.settings, setting_id),
            SettingAvailability::Available
        );
    let modes: Vec<TrayPanelMode> = view
        .options
        .into_iter()
        .map(|option| TrayPanelMode {
            key: option.value.to_string(),
            label: option.label.to_string(),
            enabled: writable,
        })
        .collect();
    let index = usize::try_from(view.index)
        .ok()
        .filter(|index| *index < modes.len());
    (modes, index)
}

/// The stable key of the confirmed sound mode of a legacy snapshot, through the shared `rows::mode_view` rule.
///
/// The panel shows this key, never the index: the list can change its order or its set between two snapshots (the
/// A3954's legacy registration and the modular catalog already order the same three modes differently).
pub fn confirmed_mode_key(snapshot: &DeviceSnapshot, scale_preferred: bool) -> Option<String> {
    let view = rows::mode_view(snapshot, scale_preferred)?;
    usize::try_from(view.index)
        .ok()
        .and_then(|index| view.options.get(index))
        .map(|option| option.value.to_string())
}

/// The `ambientSoundMode` option index of `key` in the snapshot's current mode list.
///
/// The release window's row edit is addressed by index, so the handler resolves the stable panel key against the
/// list of the confirmed snapshot at the moment of the write and never reuses the position of an older view.
pub fn mode_option_index(
    snapshot: &DeviceSnapshot,
    scale_preferred: bool,
    key: &str,
) -> Option<usize> {
    let view = rows::mode_view(snapshot, scale_preferred)?;
    view.options
        .iter()
        .position(|option| option.value.as_str() == key)
}

/// The saved quick presets of a legacy snapshot with the shared `overview::presets` status mapping. The detail words
/// are not part of the panel; only the name, the shared state and whether the preset has enabled fields matter.
pub fn presets_from_snapshot(snapshot: &DeviceSnapshot, enabled: bool) -> Vec<TrayPanelPreset> {
    let words = crate::presets::OnOff { on: "", off: "" };
    overview::presets(snapshot, snapshot.last_applied_preset.as_deref(), words)
        .into_iter()
        .zip(snapshot.presets.iter())
        .map(|(preset, saved)| {
            let name = preset.name.to_string();
            TrayPanelPreset {
                key: name.clone(),
                name,
                state: match preset.status {
                    2 if enabled => TrayPresetState::AppliedLast,
                    1 | 2 => TrayPresetState::MatchesCurrent,
                    _ => TrayPresetState::NotApplied,
                },
                enabled: enabled && preset.enabled_count > 0,
                revision: preset_content_revision(saved),
            }
        })
        .collect()
}

/// An opaque fingerprint of one saved record's contents, used only to tell a replacement of the same name from the
/// record an action was admitted for. The values themselves never enter the view or a log.
pub fn preset_content_revision<T: serde::Serialize>(preset: &T) -> u64 {
    use std::hash::{Hash, Hasher};

    let bytes = serde_json::to_vec(preset).unwrap_or_default();
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    bytes.hash(&mut hasher);
    hasher.finish()
}

#[cfg(test)]
mod tests {
    use std::borrow::Cow;

    use macaddr::MacAddr6;
    use openscl4_models::{DeviceState, ModelDriver};
    use openscl4_protocol::FrameDecoder;
    use openscq30_lib::{
        DeviceModel,
        client::{SettingMap, sound_mode::ambient_mode_label},
        settings::{Select, Setting, SettingId, Value},
        storage::{QuickPreset, QuickPresetField},
    };

    use super::*;
    use crate::controller::DeviceSnapshot;
    use crate::model::device_art::DeviceArt;

    fn information(raw: &str, shown: &str) -> Setting {
        Setting::Information {
            value: raw.to_owned(),
            translated_value: shown.to_owned(),
        }
    }

    fn ambient(value: &str) -> Setting {
        Setting::Select {
            setting: Select {
                options: ["NoiseCanceling", "Transparency", "Normal"]
                    .into_iter()
                    .map(Cow::Borrowed)
                    .collect(),
                localized_options: ["Noise canceling", "Transparency", "Normal"]
                    .into_iter()
                    .map(str::to_owned)
                    .collect(),
            },
            value: value.to_owned().into(),
        }
    }

    fn snapshot(model: DeviceModel, settings: SettingMap) -> DeviceSnapshot {
        DeviceSnapshot {
            mac_address: MacAddr6::nil(),
            model,
            is_demo: false,
            categories: Vec::new(),
            settings,
            presets: Vec::new(),
            last_applied_preset: None,
        }
    }

    fn decode(model: ModelDriver, bytes: &[u8]) -> DeviceState {
        let mut decoder = FrameDecoder::default();
        decoder.push(bytes);
        let frame = decoder
            .next_frame()
            .expect("the fixture frame decodes")
            .expect("a complete frame");
        model
            .decode_state(&frame.body)
            .expect("the fixture is valid for its driver")
    }

    fn a3954_state() -> DeviceState {
        decode(
            ModelDriver::A3954,
            include_bytes!(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/../core/data/a3954-pilot-state.bin"
            )),
        )
    }

    fn a3949_state() -> DeviceState {
        decode(
            ModelDriver::A3949,
            include_bytes!(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/../core/data/a3949-pilot-state.bin"
            )),
        )
    }

    fn a3062_state() -> DeviceState {
        decode(
            ModelDriver::A3062,
            include_bytes!(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/../core/data/a3062-pilot-state.bin"
            )),
        )
    }

    fn mode(key: &str, label: &str, enabled: bool) -> TrayPanelMode {
        TrayPanelMode {
            key: key.into(),
            label: label.into(),
            enabled,
        }
    }

    fn preset(key: &str, state: TrayPresetState, enabled: bool) -> TrayPanelPreset {
        TrayPanelPreset {
            key: key.into(),
            name: key.into(),
            state,
            enabled,
            revision: 0,
        }
    }

    /// A ready Liberty 4 Pro example for W3: both modes and presets offered, one preset applied last and still in
    /// effect, another matching the current settings, and an empty disabled one.
    fn sample_view() -> TrayPanelView {
        TrayPanelView {
            device_name: "Liberty 4 Pro".into(),
            art: Some(DeviceArt::LibertyStem),
            connection: TrayPanelConnection::Ready,
            batteries: vec![
                TrayPanelBattery {
                    slot: TrayBatterySlot::Left,
                    percent: Some(99),
                },
                TrayPanelBattery {
                    slot: TrayBatterySlot::Right,
                    percent: Some(100),
                },
                TrayPanelBattery {
                    slot: TrayBatterySlot::Case,
                    percent: Some(100),
                },
            ],
            modes: vec![
                mode("NoiseCanceling", "Noise canceling", true),
                mode("Transparency", "Transparency", true),
                mode("Normal", "Normal", true),
            ],
            mode_index: Some(0),
            presets: vec![
                preset("Work", TrayPresetState::AppliedLast, true),
                preset("Commute", TrayPresetState::MatchesCurrent, true),
                preset("Empty", TrayPresetState::NotApplied, false),
            ],
            pending_mode: None,
            pending_preset: None,
            notice: TrayPanelNotice::None,
            notice_owner: None,
            notice_sequence: 0,
            preset_skipped: 0,
            preset_result: None,
            can_connect: false,
            can_retry: false,
            stamp: TrayPanelStamp::new(7, 3),
        }
    }

    #[test]
    fn the_empty_view_is_no_device_and_busy_only_while_a_command_is_pending() {
        let view = TrayPanelView::default();
        assert_eq!(TrayPanelConnection::NoDevice, view.connection);
        assert_eq!(TrayPanelNotice::None, view.notice);
        assert_eq!(None, view.mode_index);
        assert!(view.batteries.is_empty());
        assert!(view.modes.is_empty());
        assert!(view.presets.is_empty());
        assert!(!view.busy());
        assert!(!view.is_current());
        assert!(!view.accepts(&TrayPanelAction::Connect));
        assert!(!view.accepts(&TrayPanelAction::Retry));
        assert!(view.accepts(&TrayPanelAction::Open));
        assert!(view.accepts(&TrayPanelAction::Quit));

        let mut pending_mode = view.clone();
        pending_mode.pending_mode = Some("Normal".into());
        assert!(pending_mode.busy());
        let mut pending_preset = view.clone();
        pending_preset.pending_preset = Some("Work".into());
        assert!(pending_preset.busy());
        pending_mode.pending_preset = Some("Work".into());
        assert!(pending_mode.busy());
    }

    #[test]
    fn open_and_quit_are_always_offered_but_writes_need_a_live_ready_view() {
        let view = sample_view();
        assert!(view.is_current());
        assert!(view.accepts(&TrayPanelAction::ChooseMode("Normal".into())));
        assert!(view.accepts(&TrayPanelAction::ApplyPreset("Work".into())));
        assert!(view.accepts(&TrayPanelAction::Open));
        assert!(view.accepts(&TrayPanelAction::Quit));
        assert!(!view.accepts(&TrayPanelAction::ChooseMode("AirplaneMode".into())));
        assert!(!view.accepts(&TrayPanelAction::ApplyPreset("Empty".into())));
        assert!(!view.accepts(&TrayPanelAction::ChooseMode("".into())));
        assert!(!view.accepts(&TrayPanelAction::Connect));
        assert!(!view.accepts(&TrayPanelAction::Retry));

        // A lost link keeps the last confirmed values visible but closes every write.
        let mut recovering = view.clone();
        recovering.connection = TrayPanelConnection::Recovering;
        assert!(!recovering.is_current());
        assert!(!recovering.accepts(&TrayPanelAction::ChooseMode("Normal".into())));
        assert!(!recovering.accepts(&TrayPanelAction::ApplyPreset("Work".into())));

        let mut disconnected = view.clone();
        disconnected.connection = TrayPanelConnection::Disconnected;
        disconnected.can_connect = true;
        assert!(disconnected.accepts(&TrayPanelAction::Connect));
        assert!(!disconnected.accepts(&TrayPanelAction::Retry));
        assert!(!disconnected.accepts(&TrayPanelAction::ChooseMode("Normal".into())));

        let mut failed = view.clone();
        failed.connection = TrayPanelConnection::Failed;
        failed.can_retry = true;
        assert!(failed.accepts(&TrayPanelAction::Retry));
        assert!(!failed.accepts(&TrayPanelAction::Connect));

        let mut pending = view.clone();
        pending.pending_mode = Some("NoiseCanceling".into());
        assert!(!pending.accepts(&TrayPanelAction::ChooseMode("Normal".into())));
        assert!(!pending.accepts(&TrayPanelAction::ApplyPreset("Work".into())));
        assert!(!pending.accepts(&TrayPanelAction::Connect));
        assert!(!pending.accepts(&TrayPanelAction::Retry));
        assert!(pending.accepts(&TrayPanelAction::Open));
        assert!(pending.accepts(&TrayPanelAction::Quit));
    }

    #[test]
    fn an_admitted_action_carries_the_view_stamp_and_a_changed_view_rejects_it() {
        let view = sample_view();
        let request = view
            .admit(TrayPanelAction::ChooseMode("NoiseCanceling".into()))
            .expect("the ready view admits the mode");
        assert_eq!(view.stamp, request.stamp);
        assert!(view.still_admits(&request));
        let mut pending = view.clone();
        pending.pending_mode = Some("NoiseCanceling".into());
        assert!(!pending.accepts(&TrayPanelAction::ChooseMode("NoiseCanceling".into())));
        assert!(
            pending.still_admits(&request),
            "the pending request itself stays admissible while busy"
        );
        assert!(
            view.admit(TrayPanelAction::ChooseMode("AirplaneMode".into()))
                .is_none()
        );
        assert!(
            view.admit(TrayPanelAction::ApplyPreset("Empty".into()))
                .is_none()
        );

        // A new target or a new connection attempt changes the stamp: the old request is stale even when the new
        // view offers the same mode key again (two devices of one model).
        let mut other_target = sample_view();
        other_target.stamp = TrayPanelStamp::new(8, 1);
        assert!(other_target.accepts(&TrayPanelAction::ChooseMode("NoiseCanceling".into())));
        assert!(!other_target.still_admits(&request));

        let mut reconnected = sample_view();
        reconnected.stamp = TrayPanelStamp::new(7, 4);
        assert!(!reconnected.still_admits(&request));

        let mut lost = sample_view();
        lost.connection = TrayPanelConnection::Recovering;
        assert!(!lost.still_admits(&request));

        // The stamp is opaque: its debug output prints no counters that could be mistaken for device data.
        assert_eq!("TrayPanelStamp(..)", format!("{:?}", view.stamp));
        assert!(!format!("{:?}", request).contains("00:"));
    }

    #[test]
    fn w5_example_keeps_the_confirmed_mode_while_a_mode_change_is_pending() {
        let mut view = sample_view();
        view.pending_mode = Some("Normal".into());
        // The request is not the confirmed selection: the old mode stays marked until a fresh snapshot confirms.
        assert_eq!(Some(0), view.mode_index);
        assert!(view.busy());
        assert!(!view.accepts(&TrayPanelAction::ChooseMode("Normal".into())));
        assert_eq!(
            TrayPanelNotice::None,
            view.notice,
            "waiting is not a failure notice yet"
        );

        view.pending_mode = None;
        view.mode_index = Some(2);
        assert!(!view.busy());
        assert!(view.accepts(&TrayPanelAction::ChooseMode("NoiseCanceling".into())));

        view.notice = TrayPanelNotice::CommandFailed;
        view.can_retry = true;
        assert!(view.accepts(&TrayPanelAction::Retry));
        assert!(view.accepts(&TrayPanelAction::ChooseMode("Normal".into())));
    }

    #[test]
    fn w6_example_distinguishes_matched_and_last_applied_presets() {
        let view = sample_view();
        let states: Vec<_> = view
            .presets
            .iter()
            .map(|preset| (preset.name.as_str(), preset.state, preset.enabled))
            .collect();
        assert_eq!(
            vec![
                ("Work", TrayPresetState::AppliedLast, true),
                ("Commute", TrayPresetState::MatchesCurrent, true),
                ("Empty", TrayPresetState::NotApplied, false),
            ],
            states
        );
        assert!(view.accepts(&TrayPanelAction::ApplyPreset("Work".into())));
        assert!(view.accepts(&TrayPanelAction::ApplyPreset("Commute".into())));

        let mut pending = view.clone();
        pending.pending_preset = Some("Commute".into());
        assert!(pending.busy());
        assert!(!pending.accepts(&TrayPanelAction::ApplyPreset("Work".into())));

        let mut partial = view.clone();
        partial.notice = TrayPanelNotice::PartialPreset;
        partial.can_retry = true;
        // The confirmed state still shows what the device reports; a partial stop is a notice, not an applied mark.
        assert_eq!(Some(0), partial.mode_index);
        assert!(partial.accepts(&TrayPanelAction::Retry));
        assert_eq!(
            TrayPresetState::AppliedLast,
            partial.presets[0].state,
            "a partial notice changes no confirmed preset state by itself"
        );
    }

    #[test]
    fn preset_progress_keeps_pending_until_the_tracked_presets_own_result() {
        let mut progress = TrayPresetProgress::default();
        assert_eq!(None, progress.pending());
        assert_eq!(None, progress.result());

        progress.begin("Work");
        assert_eq!(Some("Work"), progress.pending());
        assert_eq!(None, progress.result());
        // A report of another preset cannot clear or complete this application.
        assert!(!progress.succeed("Commute"));
        assert!(!progress.finish(
            "Commute",
            TrayPanelNotice::CommandFailed,
            Vec::new(),
            None,
            TrayPresetStopReason::Failed,
        ));
        assert_eq!(Some("Work"), progress.pending());
        assert_eq!(None, progress.result());

        // Losing the Ready stage clears the pending mark at once, but the command's own result is still admitted.
        progress.connection_left_ready();
        assert_eq!(None, progress.pending());
        assert!(progress.succeed("Work"));
        assert_eq!(None, progress.result());

        let sound_mode = TrayPresetField::new(SettingId::AmbientSoundMode);
        assert_eq!(
            sound_mode.label(),
            SettingId::AmbientSoundMode.translate(),
            "the field localizes its stable setting id in the current language"
        );
        progress.begin("Work");
        progress.set_skipped(1);
        assert_eq!(1, progress.skipped());
        assert!(progress.finish(
            "Work",
            TrayPanelNotice::PartialPreset,
            vec![sound_mode.clone()],
            Some(sound_mode.clone()),
            TrayPresetStopReason::NotConfirmed,
        ));
        assert_eq!(None, progress.pending());
        let result = progress.result().expect("the partial result is kept");
        assert_eq!("Work", result.preset);
        assert_eq!(TrayPanelNotice::PartialPreset, result.notice);
        assert_eq!(vec![sound_mode.clone()], result.confirmed_fields);
        assert_eq!(Some(sound_mode), result.unconfirmed_field);
        assert_eq!(TrayPresetStopReason::NotConfirmed, result.reason);
        assert_eq!(1, progress.skipped());

        // A new application clears the shown result; its success clears everything.
        progress.begin("Commute");
        assert_eq!(0, progress.skipped());
        assert_eq!(None, progress.result());
        assert!(progress.succeed("Commute"));
        assert_eq!(None, progress.pending());
        assert_eq!(None, progress.result());

        // A new target or attempt rejects the result of the previous one's preset.
        progress.begin("Work");
        progress.reset();
        assert!(!progress.succeed("Work"));
        assert!(!progress.finish(
            "Work",
            TrayPanelNotice::CommandFailed,
            Vec::new(),
            None,
            TrayPresetStopReason::Failed,
        ));
        assert_eq!(None, progress.result());
    }

    #[test]
    fn the_view_renders_preset_detail_only_while_the_preset_owns_the_notice() {
        let sound_mode = TrayPresetField::new(SettingId::AmbientSoundMode);
        let result = TrayPresetResult {
            preset: "Work".into(),
            notice: TrayPanelNotice::PartialPreset,
            confirmed_fields: vec![sound_mode.clone()],
            unconfirmed_field: Some(sound_mode),
            reason: TrayPresetStopReason::Interrupted {
                may_have_written: true,
            },
        };
        let mut view = sample_view();
        view.notice = TrayPanelNotice::PartialPreset;
        view.notice_owner = Some(TrayPanelNoticeOwner::Preset);
        view.notice_sequence = 4;
        view.preset_result = Some(result);
        assert!(view.preset_notice().is_some());

        // A later mode notice owns the view's one notice slot; the stored preset result is no longer current.
        view.notice = TrayPanelNotice::CommandFailed;
        view.notice_owner = Some(TrayPanelNoticeOwner::Mode);
        view.notice_sequence = 5;
        assert!(
            view.preset_notice().is_none(),
            "W7 must not show preset detail for a mode notice"
        );
        assert!(view.preset_result.is_some());
    }

    #[test]
    fn preset_progress_sequences_notice_changes_and_keeps_the_skipped_count_after_success() {
        let mut progress = TrayPresetProgress::default();
        let start = progress.sequence();
        progress.begin("Work");
        progress.set_skipped(2);
        let began = progress.sequence();
        assert!(began > start);
        assert!(progress.succeed("Work"));
        assert!(progress.sequence() > began);
        assert_eq!(
            2,
            progress.skipped(),
            "a successful application still reports the stored fields it left out"
        );
        progress.reset();
        assert_eq!(0, progress.skipped());
        assert!(progress.sequence() > began + 1);
    }

    #[test]
    fn an_a3062_shows_its_single_device_battery() {
        assert_eq!(
            vec![TrayPanelBattery {
                slot: TrayBatterySlot::Device,
                percent: Some(30),
            }],
            batteries_from_state(&a3062_state())
        );
    }

    #[test]
    fn an_a3954_shows_both_earbuds_and_the_case() {
        assert_eq!(
            vec![
                TrayPanelBattery {
                    slot: TrayBatterySlot::Left,
                    percent: Some(96),
                },
                TrayPanelBattery {
                    slot: TrayBatterySlot::Right,
                    percent: Some(98),
                },
                TrayPanelBattery {
                    slot: TrayBatterySlot::Case,
                    percent: Some(100),
                },
            ],
            batteries_from_state(&a3954_state())
        );
    }

    #[test]
    fn an_a3949_with_one_earbud_keeps_the_missing_side_unknown() {
        let mut state = a3949_state();
        state.tws_connected = Some(false);
        state.battery.right = None;
        assert_eq!(
            vec![
                TrayPanelBattery {
                    slot: TrayBatterySlot::Left,
                    percent: Some(100),
                },
                TrayPanelBattery {
                    slot: TrayBatterySlot::Right,
                    percent: None,
                },
            ],
            batteries_from_state(&state),
            "the missing right earbud keeps its slot with an unknown charge"
        );
    }

    #[test]
    fn an_unknown_battery_is_not_zero_and_a_real_zero_is_some_zero() {
        let mut unknown = a3062_state();
        unknown.battery.device = None;
        assert_eq!(
            vec![TrayPanelBattery {
                slot: TrayBatterySlot::Device,
                percent: None,
            }],
            batteries_from_state(&unknown)
        );

        let mut zero = a3062_state();
        zero.battery.device = Some(0);
        assert_eq!(
            vec![TrayPanelBattery {
                slot: TrayBatterySlot::Device,
                percent: Some(0),
            }],
            batteries_from_state(&zero)
        );
    }

    #[test]
    fn the_release_batteries_use_the_shared_overview_rules() {
        let a3062 = snapshot(
            DeviceModel::SoundcoreA3062,
            SettingMap::from([(SettingId::BatteryLevel, information("30/100", "30%"))]),
        );
        assert_eq!(
            vec![TrayPanelBattery {
                slot: TrayBatterySlot::Device,
                percent: Some(30),
            }],
            batteries_from_snapshot(&a3062)
        );

        let a3954 = snapshot(
            DeviceModel::SoundcoreA3954,
            SettingMap::from([
                (SettingId::BatteryLevelLeft, information("99/100", "99%")),
                (SettingId::BatteryLevelRight, information("100/100", "100%")),
                (SettingId::CaseBatteryLevel, information("10/10", "100%")),
            ]),
        );
        assert_eq!(
            vec![
                TrayPanelBattery {
                    slot: TrayBatterySlot::Left,
                    percent: Some(99),
                },
                TrayPanelBattery {
                    slot: TrayBatterySlot::Right,
                    percent: Some(100),
                },
                TrayPanelBattery {
                    slot: TrayBatterySlot::Case,
                    percent: Some(100),
                },
            ],
            batteries_from_snapshot(&a3954)
        );

        let one_earbud = snapshot(
            DeviceModel::SoundcoreA3949,
            SettingMap::from([
                (
                    SettingId::TwsStatus,
                    information("Disconnected", "Disconnected"),
                ),
                (SettingId::BatteryLevelLeft, information("100/100", "100%")),
            ]),
        );
        assert_eq!(
            vec![
                TrayPanelBattery {
                    slot: TrayBatterySlot::Left,
                    percent: Some(100),
                },
                TrayPanelBattery {
                    slot: TrayBatterySlot::Right,
                    percent: None,
                },
            ],
            batteries_from_snapshot(&one_earbud),
            "the shared missing-earbud rule keeps the absent side beside the reported one"
        );

        let unknown = snapshot(
            DeviceModel::SoundcoreA3062,
            SettingMap::from([(SettingId::BatteryLevel, information("unknown", "—"))]),
        );
        assert_eq!(
            vec![TrayPanelBattery {
                slot: TrayBatterySlot::Device,
                percent: None,
            }],
            batteries_from_snapshot(&unknown)
        );

        let zero = snapshot(
            DeviceModel::SoundcoreA3062,
            SettingMap::from([(SettingId::BatteryLevel, information("0/100", "0%"))]),
        );
        assert_eq!(
            vec![TrayPanelBattery {
                slot: TrayBatterySlot::Device,
                percent: Some(0),
            }],
            batteries_from_snapshot(&zero)
        );
    }

    #[test]
    fn the_state_modes_use_the_shared_catalog_and_localized_labels() {
        let state = a3954_state();
        let (modes, index) = modes_from_state(&state, true);
        assert!(modes.len() >= 3, "{modes:?}");
        assert!(modes.iter().all(|mode| mode.enabled));
        let current = state.sound_mode.expect("the fixture reports a mode").code();
        assert_eq!(Some(current), index.map(|index| modes[index].key.as_str()));
        let noise_canceling = modes
            .iter()
            .find(|mode| mode.key == "NoiseCanceling")
            .expect("the Liberty 4 Pro offers noise canceling");
        assert_eq!(
            ambient_mode_label("NoiseCanceling").expect("the shared label exists"),
            noise_canceling.label,
            "the panel carries localized words, not the protocol code"
        );

        let (disabled, _) = modes_from_state(&state, false);
        assert!(disabled.iter().all(|mode| !mode.enabled));

        let a3949 = a3949_state();
        let (modes, index) = modes_from_state(&a3949, true);
        assert!(
            modes.is_empty(),
            "the P20i offers no sound modes: {modes:?}"
        );
        assert_eq!(None, index);
    }

    #[test]
    fn the_release_modes_use_the_shared_mode_view() {
        let a3954 = snapshot(
            DeviceModel::SoundcoreA3954,
            SettingMap::from([(SettingId::AmbientSoundMode, ambient("Normal"))]),
        );
        let (modes, index) = modes_from_snapshot(&a3954, false, true);
        assert_eq!(
            vec!["NoiseCanceling", "Transparency", "Normal"],
            modes
                .iter()
                .map(|mode| mode.key.as_str())
                .collect::<Vec<_>>()
        );
        assert_eq!(Some(2), index);
        assert!(modes.iter().all(|mode| mode.enabled));

        let (disabled, disabled_index) = modes_from_snapshot(&a3954, false, false);
        assert!(disabled.iter().all(|mode| !mode.enabled));
        assert_eq!(
            Some(2),
            disabled_index,
            "the last confirmed selection stays marked, only writes close"
        );

        let without_mode = snapshot(DeviceModel::SoundcoreA3949, SettingMap::new());
        let (modes, index) = modes_from_snapshot(&without_mode, false, true);
        assert!(modes.is_empty());
        assert_eq!(None, index);
    }

    #[test]
    fn a_release_mode_key_resolves_against_the_option_order_of_the_current_snapshot() {
        let mut snapshot = snapshot(
            DeviceModel::SoundcoreA3954,
            SettingMap::from([(SettingId::AmbientSoundMode, ambient("Normal"))]),
        );
        // The same select options in another order (a device or firmware registration can change the list): the
        // panel must resolve its stable key against this current list, not reuse an older position.
        if let Some(Setting::Select { setting, .. }) =
            snapshot.settings.get_mut(&SettingId::AmbientSoundMode)
        {
            setting.options = ["Normal", "Transparency", "NoiseCanceling"]
                .into_iter()
                .map(Cow::Borrowed)
                .collect();
            setting.localized_options = ["Normal", "Transparency", "Noise canceling"]
                .into_iter()
                .map(str::to_owned)
                .collect();
        }
        assert_eq!(
            Some("Normal".to_owned()),
            confirmed_mode_key(&snapshot, true)
        );
        assert_eq!(Some(0), mode_option_index(&snapshot, true, "Normal"));
        assert_eq!(
            Some(2),
            mode_option_index(&snapshot, true, "NoiseCanceling")
        );
        assert_eq!(None, mode_option_index(&snapshot, true, "AirplaneMode"));
        let index =
            mode_option_index(&snapshot, true, "NoiseCanceling").expect("the key is offered");
        assert_eq!(
            vec![(
                SettingId::AmbientSoundMode,
                Value::String("NoiseCanceling".into())
            )],
            crate::rows::values(
                &snapshot,
                "ambientSoundMode",
                crate::rows::Edit::Option(i32::try_from(index).expect("the index fits"))
            )
            .expect("the select edit produces the setting value"),
            "the stable key becomes the value of the shared row edit, not the old index"
        );
    }

    #[test]
    fn release_presets_distinguish_not_applied_matches_current_and_applied_last() {
        let preset = QuickPreset {
            name: "Work".into(),
            fields: vec![QuickPresetField {
                setting_id: SettingId::Ldac,
                value: true.into(),
                is_enabled: true,
            }],
        };
        let mut snapshot = snapshot(DeviceModel::SoundcoreA3954, SettingMap::new());
        snapshot
            .settings
            .insert(SettingId::Ldac, Setting::Toggle { value: true });
        snapshot.presets = vec![preset];

        let not_applied = presets_from_snapshot(&snapshot, true);
        assert_eq!(1, not_applied.len());
        assert_eq!(TrayPresetState::MatchesCurrent, not_applied[0].state);
        assert!(not_applied[0].enabled);
        assert_eq!("Work", not_applied[0].key);

        snapshot.last_applied_preset = Some("Work".into());
        let applied = presets_from_snapshot(&snapshot, true);
        assert_eq!(TrayPresetState::AppliedLast, applied[0].state);

        snapshot.last_applied_preset = None;
        snapshot
            .settings
            .insert(SettingId::Ldac, Setting::Toggle { value: false });
        let mismatch = presets_from_snapshot(&snapshot, true);
        assert_eq!(TrayPresetState::NotApplied, mismatch[0].state);

        snapshot.last_applied_preset = Some("Work".into());
        let stale = presets_from_snapshot(&snapshot, false);
        assert_eq!(TrayPresetState::NotApplied, stale[0].state);
        assert!(!stale[0].enabled);
    }

    #[test]
    fn release_presets_enable_only_when_an_effective_field_remains() {
        let action_only = QuickPreset {
            name: "Action".into(),
            fields: vec![QuickPresetField {
                setting_id: SettingId::ResetButtonsToDefault,
                value: Value::Bool(true),
                is_enabled: true,
            }],
        };
        let duplicate = QuickPreset {
            name: "Duplicate".into(),
            fields: vec![
                QuickPresetField {
                    setting_id: SettingId::AmbientSoundMode,
                    value: Value::String("Normal".into()),
                    is_enabled: true,
                },
                QuickPresetField {
                    setting_id: SettingId::AmbientSoundMode,
                    value: Value::String("NoiseCanceling".into()),
                    is_enabled: true,
                },
            ],
        };
        let mut snapshot = snapshot(
            DeviceModel::SoundcoreA3954,
            SettingMap::from([
                (SettingId::ResetButtonsToDefault, Setting::Action),
                (SettingId::AmbientSoundMode, ambient("Normal")),
            ]),
        );
        snapshot.presets = vec![action_only, duplicate];
        let presets = presets_from_snapshot(&snapshot, true);
        let action_only = presets
            .iter()
            .find(|preset| preset.name == "Action")
            .expect("the action-only preset is listed");
        assert!(
            !action_only.enabled,
            "an action-only preset has no effective field to apply"
        );
        let duplicate = presets
            .iter()
            .find(|preset| preset.name == "Duplicate")
            .expect("the duplicate preset is listed");
        assert!(
            duplicate.enabled,
            "a duplicate enabled field still leaves one effective field"
        );
    }

    fn view_with_airplane_mode(selected: u8, pending: Option<&str>) -> TrayPanelView {
        TrayPanelView {
            connection: TrayPanelConnection::Ready,
            modes: vec![
                TrayPanelMode {
                    key: TRAY_AIRPLANE_MODE_KEY.to_owned(),
                    label: "Airplane Mode".to_owned(),
                    enabled: true,
                },
                TrayPanelMode {
                    key: "Normal".to_owned(),
                    label: "Normal".to_owned(),
                    enabled: true,
                },
                TrayPanelMode {
                    key: "Transparency".to_owned(),
                    label: "Transparency".to_owned(),
                    enabled: true,
                },
            ],
            mode_index: Some(usize::from(selected)),
            pending_mode: pending.map(str::to_owned),
            ..TrayPanelView::default()
        }
    }

    #[test]
    fn hiding_airplane_mode_removes_only_its_tile_and_remaps_by_key() {
        let mut normal_selected = view_with_airplane_mode(1, Some(TRAY_AIRPLANE_MODE_KEY));
        apply_airplane_mode_visibility(&mut normal_selected, false);
        assert_eq!(
            vec!["Normal", "Transparency"],
            normal_selected
                .modes
                .iter()
                .map(|mode| mode.key.as_str())
                .collect::<Vec<_>>()
        );
        assert!(
            normal_selected.modes.iter().all(|mode| mode.enabled),
            "the remaining modes keep their enabled flags"
        );
        assert_eq!(
            Some(0),
            normal_selected.mode_index,
            "the selected Normal shifts into the removed tile's slot"
        );
        assert_eq!(
            Some(TRAY_AIRPLANE_MODE_KEY.to_owned()),
            normal_selected.pending_mode,
            "a pending hidden mode is kept until its accepted command settles"
        );
        assert!(normal_selected.busy());
        assert!(
            !normal_selected.accepts(&TrayPanelAction::ChooseMode(
                TRAY_AIRPLANE_MODE_KEY.to_owned()
            )),
            "a hidden AirplaneMode key is refused before admission"
        );
        assert!(
            !normal_selected.accepts(&TrayPanelAction::ChooseMode("Normal".to_owned())),
            "the visible tiles stay disabled while the hidden pending choice waits"
        );
        let mut settled = normal_selected.clone();
        settled.pending_mode = None;
        assert!(settled.accepts(&TrayPanelAction::ChooseMode("Normal".to_owned())));

        let mut hidden_selected = view_with_airplane_mode(0, Some("Normal"));
        apply_airplane_mode_visibility(&mut hidden_selected, false);
        assert_eq!(None, hidden_selected.mode_index);
        assert_eq!(
            Some("Normal".to_owned()),
            hidden_selected.pending_mode,
            "a visible pending mode is kept"
        );

        let mut transparency_selected = view_with_airplane_mode(2, None);
        apply_airplane_mode_visibility(&mut transparency_selected, false);
        assert_eq!(Some(1), transparency_selected.mode_index);
        assert!(
            transparency_selected.accepts(&TrayPanelAction::ChooseMode("Transparency".to_owned()))
        );

        let mut visible = view_with_airplane_mode(1, None);
        let before = visible.clone();
        apply_airplane_mode_visibility(&mut visible, true);
        assert_eq!(
            before, visible,
            "the default/on choice leaves the view untouched"
        );
        assert!(
            visible.accepts(&TrayPanelAction::ChooseMode(
                TRAY_AIRPLANE_MODE_KEY.to_owned()
            )),
            "AirplaneMode stays selectable while the tray option is on"
        );
    }

    #[test]
    fn admit_mode_retry_queues_behind_a_pending_preset_and_refuses_other_pending_or_unoffered_modes()
     {
        let mut view = sample_view();
        view.pending_preset = Some("Work".to_owned());
        assert!(
            !view.accepts(&TrayPanelAction::ChooseMode("Normal".to_owned())),
            "a normal tray click stays blocked while the preset is pending"
        );
        let request = view
            .admit_mode_retry("Normal")
            .expect("the main window's Retry is admitted behind the pending preset");
        assert_eq!(
            TrayPanelAction::ChooseMode("Normal".to_owned()),
            request.action
        );
        assert_eq!(view.stamp, request.stamp);
        assert_eq!(0, request.preset_revision);
        assert_eq!(
            None,
            view.admit_mode_retry("AirplaneMode"),
            "an unoffered mode is refused before admission"
        );
        let mut mode_pending = view.clone();
        mode_pending.pending_mode = Some("Normal".to_owned());
        assert_eq!(
            None,
            mode_pending.admit_mode_retry("Transparency"),
            "a pending mode selection refuses a duplicate Retry"
        );
        let mut disabled = sample_view();
        disabled.modes[2].enabled = false;
        assert_eq!(None, disabled.admit_mode_retry("Normal"));
        let mut recovering = sample_view();
        recovering.connection = TrayPanelConnection::Recovering;
        assert_eq!(None, recovering.admit_mode_retry("Normal"));
    }
}

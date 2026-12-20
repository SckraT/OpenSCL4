//! The existing Sound modes page of the AppWindow (`components/modes.slint`) on the modular session.
//!
//! The control the page shows is chosen from the confirmed snapshot and the model's capabilities, not from a model
//! table in Slint:
//!
//! - a model with the measured position scale (currently the A3954) keeps the release window's one 1-11 scale. The
//!   scale's position, its words and its `set-scale` action stay exactly as they were; this binding only refuses to
//!   replace the scale with tiles for that model.
//! - every model with the ambient-mode write but no position scale is drawn as tiles of the modes its legacy
//!   registration offers, in the registration's order. A tile sends [`SessionCommand::SetAmbientSoundMode`].
//! - the shared four-byte ambient family also reports its noise-canceling and transparency sub-modes. Each becomes a
//!   row of the page and its select sends [`SessionCommand::SetAmbientNoiseCancelingMode`] or
//!   [`SessionCommand::SetTransparencyMode`].
//! - every other family publishes the confirmed sub-mode rows the shared catalog carries: its setting id, its
//!   confirmed value and its displayed options come from the catalog, and the page's edit callbacks are routed to the
//!   settings binding, which translates the same row into the catalog's typed session command. The page therefore
//!   keeps no per-model command table of its own.
//!
//! A requested mode is never written into the page as a confirmed value: the tiles, the rows and the scale show the
//! session's confirmed snapshot only, and a fresh snapshot that reports the request moves them. A link loss keeps the
//! last confirmed values on the page, as the release window does.
//!
//! Known limits of this page, cross-checked against the 1.2.x parity matrix:
//!
//! - the A3951 reports its noise-canceling and transparency sub-modes, but its session has no selection command for
//!   them (they are echoed and stay read-only in the core), so the page shows no sub-mode row there;
//! - the D1202 family and the packed A3035/A3040/A3062 families publish the rows the catalog carries for their
//!   confirmed sub-modes: the manual levels, the sub-mode selects, the wind-suppression toggle and the D1202
//!   real-time adaptive toggle. The page's edit callbacks are answered by the settings binding, which translates the
//!   same catalog row id into the model's typed `06 81` command;
//! - the extended A3947/A3955 blocks, the dual six-byte blocks and the A3959 sub-mode fields publish the same catalog
//!   rows, so the page offers the sub-mode select and the range the confirmed state reports there too;
//! - the D1301 (Sleep A30) reports a boolean noise-canceling flag, and the core writes it with
//!   `SessionCommand::SetNoiseCanceling`, but the model confirms no sound mode. The page's shapes are the release
//!   1-11 scale, ambient tiles and the current mode's sub-mode rows; a boolean flag fits none of them, so wiring it
//!   would add a new row shape to the release page and a Sound modes page for a model the release window never
//!   lists. The flag is a named limit ([`NOISE_CANCELING_WITHOUT_SOUND_MODE`]) instead of a silently missing
//!   control; the core command and the state field stay covered by the core session tests.

use std::sync::{Arc, Mutex, MutexGuard};

use openscl4_models::{
    AmbientNoiseCancelingMode, DeviceState, ModelDriver, SoundMode, SoundModeSetting,
    TransparencyMode,
};
use openscl4_session::{
    CommandId, CommandOutcome, CommandResult, ConnectionState, SessionCommand, SessionView,
};
use openscq30_i18n::Translate;
use openscq30_lib::{
    client::{
        catalog::{self, Readout, RememberedStrengths, displayed_option},
        groups::SettingGroup,
        sound_mode::{ambient_mode_choices, ambient_mode_label},
    },
    settings::{Setting, SettingId, Value},
};
use slint::{ComponentHandle, Model, ModelRc};

use super::{
    Dispatch, Event,
    app_session::SessionRef,
    banner::{BannerBinding, CommandToken, FailureTone, RetryAction, tone_of_dispatch_error},
};
use crate::{
    AppState, AppWindow, LocalizedText, ModeOption, RowKind, SettingRow,
    app::tray::{TrayNoticeClock, TrayPanelAction, TrayPanelNotice, TrayPanelRequest},
};

/// The catalog's sound-mode settings the page publishes as rows beside the tiles.
///
/// The shared four-byte ambient family keeps its own two mode-gated rows above;
/// every other family that reports its sub-modes in the confirmed state gets the
/// row the catalog publishes for the setting. The settings binding answers the
/// page's edit callbacks by translating the row id through the same catalog, so
/// the page never keeps a per-model command table of its own.
const MODE_ROW_SETTINGS: &[SettingId] = &[
    SettingId::NoiseCancelingMode,
    SettingId::TransparencyMode,
    SettingId::ManualNoiseCanceling,
    SettingId::ManualTransparency,
    SettingId::WindNoiseSuppression,
    SettingId::MultiSceneNoiseCanceling,
    SettingId::TransportationMode,
    SettingId::EnvironmentDetection,
    SettingId::RealTimeAdaptiveNoiseCanceling,
    SettingId::AdaptiveNoiseCancelingSensitivityLevel,
    SettingId::AncPersonalizedToEarCanal,
];

/// A typed sound-mode command the page's controls send.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum ModeRequest {
    /// The ambient mode of a model without a position scale.
    Ambient(SoundMode),
    /// The positioned sound-mode scale step the shared catalog selects for an ambient-mode key of a model with
    /// a position scale (the A3954): `SetSoundMode` with the mode's remembered strength.
    SoundMode(SoundModeSetting),
    /// The shared ambient noise-canceling sub-mode.
    NoiseCanceling(AmbientNoiseCancelingMode),
    /// The shared ambient transparency sub-mode.
    Transparency(TransparencyMode),
}

/// Whether a failed mode command's exact request can be repeated against the current confirmed state.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ModeRequestAvailability {
    Pending,
    Ready,
    AlreadyConfirmed,
    Unavailable,
}

impl ModeRequest {
    /// The typed session command the request sends.
    fn command(self) -> SessionCommand {
        match self {
            Self::Ambient(mode) => SessionCommand::SetAmbientSoundMode(mode),
            Self::SoundMode(setting) => SessionCommand::SetSoundMode(setting),
            Self::NoiseCanceling(mode) => SessionCommand::SetAmbientNoiseCancelingMode(mode),
            Self::Transparency(mode) => SessionCommand::SetTransparencyMode(mode),
        }
    }

    /// The stable tray mode key a top-level mode request names; a sub-mode row has none.
    pub(super) fn tray_key(&self) -> Option<&'static str> {
        match self {
            Self::Ambient(mode) => Some(mode.code()),
            Self::SoundMode(setting) => Some(setting.mode.code()),
            Self::NoiseCanceling(_) | Self::Transparency(_) => None,
        }
    }
}

/// One tray panel mode selection waiting for its own command's typed completion.
#[derive(Clone, Debug, PartialEq, Eq)]
struct TrayPendingMode {
    /// The exact submitted setting, including the strength of a positioned mode.
    selection: ModeRequest,
    /// The stable mode key the panel showed.
    key: String,
    /// The admitted action and the view stamp it carried; a result of another target or generation is stale.
    request: TrayPanelRequest,
    /// The connection generation the click was admitted in.
    generation: u64,
    /// The open attempt epoch the click was admitted in.
    epoch: u64,
    /// The session command this selection dispatched; monotonic within the one session handle.
    command: CommandId,
    /// A local submission sequence, so two identical requests in one generation still have distinct identities.
    operation: u64,
}

/// A main-window mode Retry admitted while only a preset is pending. It shows as the panel's pending
/// mode and keeps both surfaces busy, but is not sent to the session until the preset settles, so an
/// already-confirmed target (or a newer confirmed mode) can still dismiss it without a duplicate write.
#[derive(Clone, Debug, PartialEq, Eq)]
struct DeferredModeRetry {
    request: ModeRequest,
    token: CommandToken,
    request_panel: TrayPanelRequest,
    key: String,
    epoch: u64,
    /// The confirmed mode key when the retry was admitted. A newer preset outcome confirming a
    /// different mode makes this retry stale even before its ViewChanged snapshot arrives.
    baseline_mode: Option<String>,
}

/// What a tray mode command completion changed in the shared mode state.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum TrayCompletion {
    /// The completion belonged to no current pending selection (already settled, another target, another
    /// generation or a superseded request) and changed nothing.
    Ignored,
    /// The current pending selection completed successfully; `state_applied` is true when its confirmed
    /// outcome was newer than the shown snapshot and was applied to the confirmed state.
    Confirmed { state_applied: bool },
    /// The current pending selection completed with a failure tone; its notice and retry key were recorded.
    Failed,
}

/// The panel notice of a sound-mode write's typed tone: a refusal before a frame kept the previous value, while a
/// write that may have been sent is unconfirmed and leaves the current value unknown.
fn tray_notice_for_tone(tone: FailureTone) -> TrayPanelNotice {
    match tone {
        FailureTone::Refused => TrayPanelNotice::ModeRejected,
        FailureTone::Unconfirmed => TrayPanelNotice::ModeUnconfirmed,
    }
}

/// The confirmed state a successful command outcome reports, when it carries one.
fn confirmed_outcome_state(result: &CommandResult) -> Option<&DeviceState> {
    match result {
        Ok(
            CommandOutcome::Applied(state)
            | CommandOutcome::AlreadyInState(state)
            | CommandOutcome::Accepted(state),
        ) => Some(state),
        _ => None,
    }
}

/// One tray-panel mode submission before the session assigns its command identity.
#[derive(Clone)]
struct TrayModeSubmission {
    request: TrayPanelRequest,
    key: String,
    epoch: u64,
}

/// The sound-mode view of the shown session snapshot; no session handle, so the page logic is testable without a
/// window or a transport.
#[derive(Default)]
pub(super) struct ModesState {
    generation: u64,
    /// The revision of the last snapshot whose values are in `confirmed` (or of the newer outcome applied in
    /// its place). A later snapshot replaces it; an older outcome never overwrites it.
    view_revision: u64,
    /// Whether the last applied snapshot's connection was Ready.
    ready: bool,
    confirmed: Option<DeviceState>,
    /// A confirmed outcome applied from a command completion before its snapshot reached this state, for the
    /// rest of the window to publish through the existing confirmed-value path.
    applied_outcome: Option<DeviceState>,
    /// The strengths the positioned scale has confirmed in this connection generation.
    ///
    /// The device reports only the active mode's position, so — exactly like the legacy handler — the memory
    /// keeps the last confirmed strength of every mode: the panel's mode key cannot carry a position, and
    /// choosing NoiseCanceling again after Normal must restore the confirmed strength instead of a default.
    /// Only a confirmed `Ready` snapshot updates it; a new target or connection generation starts empty.
    strengths: RememberedStrengths,
    /// The tray panel's pending mode selection and the result notice of the last one.
    tray_pending: Option<TrayPendingMode>,
    /// A main-window mode Retry waiting for the preset that was pending when it was clicked.
    deferred_retry: Option<DeferredModeRetry>,
    tray_notice: TrayPanelNotice,
    /// The confirmed mode key of the last snapshot, so a mode changed elsewhere clears an older failure notice.
    tray_seen: Option<String>,
    /// The failed selection retains its position even if another surface confirms the same mode.
    tray_retry: Option<ModeRequest>,
    /// The sequence of the last sound-mode notice change from the shared [`TrayNoticeClock`].
    tray_notice_sequence: u64,
    /// The clock shared with the preset progress; the later of the two notice sequences owns the view's notice.
    notice_clock: TrayNoticeClock,
    /// Local tray mode submission sequence; monotonic across resets so an old completion never aliases a new one.
    next_operation: u64,
    /// The token of a main-window mode retry in flight without a tray pending selection, guarded until
    /// its typed completion is handled on the window's event loop.
    retry_in_flight: Option<CommandToken>,
}

impl ModesState {
    /// Records the tray notice and stamps it from the shared [`TrayNoticeClock`], so the later of the mode and
    /// preset notice changes owns the panel's one notice slot.
    fn set_tray_notice(&mut self, notice: TrayPanelNotice) {
        self.tray_notice = notice;
        self.tray_notice_sequence = self.notice_clock.tick();
    }

    /// Whether repeating `request` is still allowed, already satisfied or no longer offered by the confirmed
    /// state. The mode availability rules mirror the controls that admitted the original request.
    fn request_availability(&self, request: ModeRequest) -> ModeRequestAvailability {
        let Some(state) = self.confirmed.as_ref() else {
            return ModeRequestAvailability::Unavailable;
        };
        self.request_availability_in(state, request)
    }

    /// The availability of `request` against a session-confirmed state, whether that is the last shown
    /// snapshot or a newer confirmed outcome reported by the command that just completed.
    fn request_availability_in(
        &self,
        state: &DeviceState,
        request: ModeRequest,
    ) -> ModeRequestAvailability {
        match request {
            ModeRequest::Ambient(mode) => self.sound_mode_availability(state, mode.code()),
            ModeRequest::SoundMode(setting) => {
                match self.sound_mode_availability(state, setting.mode.code()) {
                    ModeRequestAvailability::Unavailable => ModeRequestAvailability::Unavailable,
                    _ if state.sound_mode_setting() == Some(setting) => {
                        ModeRequestAvailability::AlreadyConfirmed
                    }
                    _ => ModeRequestAvailability::Ready,
                }
            }
            ModeRequest::NoiseCanceling(mode) => self.submode_availability(
                state,
                SoundMode::NoiseCanceling,
                SettingId::NoiseCancelingMode,
                mode.code(),
            ),
            ModeRequest::Transparency(mode) => self.submode_availability(
                state,
                SoundMode::Transparency,
                SettingId::TransparencyMode,
                mode.code(),
            ),
        }
    }

    /// The shared ambient selection setting's availability for stable option `key`.
    fn sound_mode_availability(&self, state: &DeviceState, key: &str) -> ModeRequestAvailability {
        self.select_availability(state, SettingId::AmbientSoundMode, key)
    }

    /// Whether `Code` is still one of the shared catalog select's options. A missing setting, missing
    /// capability, missing current sub-mode or removed option makes a repeat unavailable; the catalog
    /// itself owns which values are offered.
    fn select_availability(
        &self,
        state: &DeviceState,
        id: SettingId,
        code: &str,
    ) -> ModeRequestAvailability {
        let Some(Setting::Select { setting, value }) =
            catalog::setting(state, &Readout::default(), id)
        else {
            return ModeRequestAvailability::Unavailable;
        };
        if !setting.options.iter().any(|option| option == code) {
            return ModeRequestAvailability::Unavailable;
        }
        if value.as_ref() == code {
            ModeRequestAvailability::AlreadyConfirmed
        } else {
            ModeRequestAvailability::Ready
        }
    }

    /// A sub-mode row exists only under its confirmed parent mode; an absent parent or current value
    /// also means the shared catalog setting itself is unavailable.
    fn submode_availability(
        &self,
        state: &DeviceState,
        parent: SoundMode,
        id: SettingId,
        code: &str,
    ) -> ModeRequestAvailability {
        if state.sound_mode != Some(parent) {
            return ModeRequestAvailability::Unavailable;
        }
        self.select_availability(state, id, code)
    }

    fn retry_availability(&self, request: ModeRequest, generation: u64) -> ModeRequestAvailability {
        if self.tray_pending.is_some()
            || self.retry_in_flight.is_some()
            || self.deferred_retry.is_some()
        {
            return ModeRequestAvailability::Pending;
        }
        if !self.ready || self.generation != generation {
            return ModeRequestAvailability::Unavailable;
        }
        self.request_availability(request)
    }

    /// Clears the failed tray selection when its tile is no longer offered. A pending selection is left
    /// to its own typed completion.
    fn retire_unoffered_tray_retry(&mut self, offered: impl Fn(&str) -> bool) -> Option<String> {
        if self.tray_pending.is_some() {
            return None;
        }
        let key = self.tray_retry?.tray_key()?;
        if offered(key) {
            return None;
        }
        self.tray_retry = None;
        self.set_tray_notice(TrayPanelNotice::None);
        Some(key.to_owned())
    }

    /// Clears a direct-mode retry guard after the event loop resolved that exact submission's banner.
    fn finish_direct_retry(&mut self, token: &CommandToken) -> bool {
        if self.retry_in_flight.as_ref() == Some(token) {
            self.retry_in_flight = None;
            true
        } else {
            false
        }
    }

    /// Whether `pending` is still the exact pending selection this completion belongs to.
    ///
    /// A connection generation or target that changed after acceptance does not by itself drop the waiting
    /// operation: its own command still produces the terminal result that settles its notice and Retry. The
    /// target/attempt reset clears the state explicitly, and a stale command of another operation is excluded by
    /// the command, operation, epoch, request and key identity.
    fn matches_tray_pending(&self, pending: &TrayPendingMode) -> bool {
        self.tray_pending.as_ref() == Some(pending)
    }

    /// Settles the pending tray selection only when `pending` is its exact command identity.
    ///
    /// The command's own typed result is the confirmation or failure; a snapshot that merely reports the same
    /// target mode may belong to another command and never settles this wait. A successful outcome newer than
    /// the shown snapshot is applied as the confirmed state; an outcome older than or equal to the shown
    /// snapshot never overwrites its values. A completion of a previous target, generation or request leaves
    /// the current pending selection, notice and confirmed state untouched.
    fn finish_tray_command(
        &mut self,
        pending: &TrayPendingMode,
        result: &CommandResult,
        revision: u64,
    ) -> TrayCompletion {
        if !self.matches_tray_pending(pending) {
            return TrayCompletion::Ignored;
        }
        let Some(tone) = super::banner::tone_of_outcome(result) else {
            self.tray_pending = None;
            self.tray_retry = None;
            self.set_tray_notice(TrayPanelNotice::None);
            let mut state_applied = false;
            if revision > self.view_revision
                && let Some(confirmed) = confirmed_outcome_state(result).copied()
            {
                self.view_revision = revision;
                self.confirmed = Some(confirmed);
                if self.ready {
                    self.strengths.remember_state(&confirmed);
                }
                self.tray_seen = self.confirmed_mode_key();
                self.applied_outcome = Some(confirmed);
                state_applied = true;
            }
            return TrayCompletion::Confirmed { state_applied };
        };
        let pending = self.tray_pending.take().expect("matched pending selection");
        self.tray_retry = Some(pending.selection);
        self.set_tray_notice(tray_notice_for_tone(tone));
        TrayCompletion::Failed
    }

    /// Takes the confirmed values of a new session snapshot. A lost link keeps the last confirmed ones on the page.
    fn apply_view(&mut self, view: &SessionView) -> bool {
        if view.revision < self.view_revision {
            // A snapshot older than the confirmed state already shown (for example a snapshot the watcher
            // queued before delivering the newer outcome) never replaces newer values.
            return false;
        }
        let new_generation = view.generation != self.generation;
        self.generation = view.generation;
        self.ready = matches!(view.connection, ConnectionState::Ready(_));
        if new_generation {
            // A new connection generation confirms its own strengths: the previous generation's memory cannot
            // be carried into a different link.
            self.strengths = RememberedStrengths::default();
            // A Retry admitted for the previous link is stale, including one still waiting for a preset.
            self.retry_in_flight = None;
            self.deferred_retry = None;
        }
        self.observe_confirmed(view.revision, view.last_confirmed)
    }

    fn observe_confirmed(&mut self, revision: u64, confirmed: Option<DeviceState>) -> bool {
        self.view_revision = revision;
        self.applied_outcome = None;
        self.confirmed = confirmed;
        if self.ready
            && let Some(state) = self.confirmed.as_ref()
        {
            self.strengths.remember_state(state);
        }
        let current = self.confirmed_mode_key();
        let changed = self.tray_seen != current;
        self.tray_seen = current.clone();
        let invalidate_mode_retry = self.tray_pending.is_none() && changed;
        if invalidate_mode_retry {
            // A newer confirmed mode supersedes the failed mode and any Retry waiting behind the
            // preset that confirmed it.
            self.deferred_retry = None;
        }
        // A snapshot never settles, drops or reports failure for an unfinished request: the link leaving Ready,
        // a changed generation, another command's confirmed mode and a list without the key are all snapshots
        // that may arrive before this request's own typed terminal result. Only that result (or an explicit
        // target/attempt reset that clears both sides) decides its notice and Retry.
        if self.tray_pending.is_none() && self.tray_notice != TrayPanelNotice::None && changed {
            // The confirmed mode changed (for example from the main window); the old failure notice no longer
            // describes the device state.
            self.set_tray_notice(TrayPanelNotice::None);
            self.tray_retry = None;
        }
        invalidate_mode_retry
    }

    /// Drops the tray panel's pending selection, notice, retry, strength memory and shown revision.
    fn clear_tray(&mut self) {
        self.tray_pending = None;
        self.deferred_retry = None;
        self.set_tray_notice(TrayPanelNotice::None);
        self.tray_seen = None;
        self.tray_retry = None;
        self.retry_in_flight = None;
        self.strengths = RememberedStrengths::default();
        self.generation = 0;
        self.view_revision = 0;
        self.ready = false;
        self.applied_outcome = None;
    }

    /// The stable key of the confirmed mode of the confirmed snapshot, through the shared catalog setting.
    fn confirmed_mode_key(&self) -> Option<String> {
        Self::mode_key(self.confirmed.as_ref()?)
    }

    fn mode_key(state: &DeviceState) -> Option<String> {
        match catalog::setting(state, &Readout::default(), SettingId::AmbientSoundMode)? {
            Setting::Select { value, .. } => Some(value.to_string()),
            _ => None,
        }
    }

    /// Whether the confirmed snapshot's shared mode list still offers `key`.
    fn mode_offered(&self, key: &str) -> bool {
        let Some(state) = self.confirmed.as_ref() else {
            return false;
        };
        matches!(
            catalog::setting(state, &Readout::default(), SettingId::AmbientSoundMode),
            Some(Setting::Select { setting, .. })
                if setting.options.iter().any(|option| option == key)
        )
    }

    /// Whether the confirmed model reports a position scale, which the page draws as the release one.
    fn scale(&self) -> bool {
        self.confirmed
            .is_some_and(|state| state.sound_mode_setting().is_some())
    }

    /// The ambient modes the confirmed model offers, in the shared order both the core and the legacy select use.
    ///
    /// Only a model without a position scale uses tiles: one with a scale keeps the release window's scale, which
    /// is why the scale check comes first. The mode set and its order are the shared
    /// [`ambient_mode_choices`] rule, so this page cannot draw a tile for a mode the session would refuse.
    fn ambient_modes(&self) -> Vec<SoundMode> {
        let Some(state) = self.confirmed else {
            return Vec::new();
        };
        if self.scale() {
            return Vec::new();
        }
        ambient_mode_choices(state.model)
    }

    /// The tile options and the confirmed mode's position in them.
    fn tiles(&self) -> (Vec<ModeOption>, i32) {
        let modes = self.ambient_modes();
        let index = self
            .confirmed
            .and_then(|state| state.sound_mode)
            .and_then(|mode| modes.iter().position(|offered| *offered == mode))
            .map_or(-1, |index| i32::try_from(index).unwrap_or(-1));
        let options = modes
            .into_iter()
            .map(|mode| {
                let label = ambient_mode_label(mode.code()).unwrap_or_default();
                ModeOption {
                    value: mode.code().into(),
                    label: label.into(),
                }
            })
            .collect();
        (options, index)
    }

    /// The sub-mode rows of the current confirmed mode.
    ///
    /// A row appears only while the confirmed state reports its value, so the page never draws a control without a
    /// confirmed value to show. The row's select sends the family's typed command and the fresh snapshot confirms it.
    /// Its options are the shared catalog's displayed English values (`catalog::displayed_option`), which the
    /// window's localization catalogue translates; this page keeps no displayed-value table of its own.
    fn rows(&self) -> Vec<SettingRow> {
        let Some(state) = self.confirmed else {
            return Vec::new();
        };
        let mut rows = Vec::new();
        if state
            .model
            .capabilities()
            .ambient_noise_canceling_mode_write
            && state.sound_mode == Some(SoundMode::NoiseCanceling)
            && let Some(current) = state.ambient_noise_canceling_mode()
        {
            let options = state.model.ambient_noise_canceling_modes();
            rows.push(select_row(
                SettingId::NoiseCancelingMode,
                options
                    .iter()
                    .map(|mode| displayed_option(mode.code()).into())
                    .collect(),
                options
                    .iter()
                    .position(|mode| *mode == current)
                    .map_or(-1, |index| i32::try_from(index).unwrap_or(-1)),
            ));
        }
        if state.model.capabilities().ambient_transparency_mode_write
            && state.sound_mode == Some(SoundMode::Transparency)
            && let Some(current) = state.ambient_transparency_mode()
        {
            let options = state.model.ambient_transparency_modes();
            rows.push(select_row(
                SettingId::TransparencyMode,
                options
                    .iter()
                    .map(|mode| displayed_option(mode.code()).into())
                    .collect(),
                options
                    .iter()
                    .position(|mode| *mode == current)
                    .map_or(-1, |index| i32::try_from(index).unwrap_or(-1)),
            ));
        }
        // Every family outside the shared four-byte ambient block publishes the
        // rows the catalog carries for its confirmed sub-modes; the settings
        // binding turns the page's edit callbacks back into the catalog's typed
        // commands. The positioned A3954 keeps its release scale and no rows.
        if !self.scale()
            && !state
                .model
                .capabilities()
                .ambient_noise_canceling_mode_write
            && !state.model.capabilities().ambient_transparency_mode_write
        {
            rows.extend(catalog_mode_rows(&state));
        }
        rows
    }
}

/// The page's rows for the catalog's confirmed sound-mode settings.
///
/// Only the row shapes the page draws are published: a select, a range or a
/// toggle. The catalog lists a setting only while the confirmed state reports
/// its value, so the page never draws a control without one, and the row's
/// label is the shared setting name the window's catalogue translates.
fn catalog_mode_rows(state: &DeviceState) -> Vec<SettingRow> {
    let readout = Readout::default();
    MODE_ROW_SETTINGS
        .iter()
        .filter_map(|setting_id| {
            let setting = catalog::setting(state, &readout, *setting_id)?;
            let id: &'static str = (*setting_id).into();
            let label = setting_id.translate();
            match setting {
                Setting::Select { setting, value } => {
                    // The catalog already carries the displayed English words
                    // beside the stable codes, exactly as the settings pages show
                    // them; the window's catalogue translates those words.
                    let options = setting
                        .localized_options
                        .iter()
                        .map(|label| label.as_str().into())
                        .collect::<Vec<slint::SharedString>>();
                    let index = setting
                        .options
                        .iter()
                        .position(|option| *option == *value)
                        .map_or(-1, |index| i32::try_from(index).unwrap_or(-1));
                    Some(SettingRow {
                        id: id.into(),
                        kind: RowKind::Select,
                        label: label.into(),
                        enabled: true,
                        options: ModelRc::new(slint::VecModel::from(options)),
                        index,
                        ..SettingRow::default()
                    })
                }
                Setting::I32Range { setting, value } => Some(SettingRow {
                    id: id.into(),
                    kind: RowKind::Range,
                    label: label.into(),
                    enabled: true,
                    minimum: *setting.range.start(),
                    maximum: *setting.range.end(),
                    step: setting.step,
                    value,
                    ..SettingRow::default()
                }),
                Setting::Toggle { value } => Some(SettingRow {
                    id: id.into(),
                    kind: RowKind::Toggle,
                    label: label.into(),
                    enabled: true,
                    checked: value,
                    ..SettingRow::default()
                }),
                // An information setting is an About-page row, not a control of
                // this page; the remaining shapes have no sound-mode entry.
                _ => None,
            }
        })
        .collect()
}

/// One sub-mode select: its confirmed value and the displayed English values the model's registration offers.
fn select_row(setting: SettingId, options: Vec<slint::SharedString>, index: i32) -> SettingRow {
    let id: &'static str = setting.into();
    SettingRow {
        id: id.into(),
        kind: RowKind::Select,
        label: setting.translate().into(),
        enabled: true,
        reason: slint::SharedString::default(),
        checked: false,
        options: ModelRc::new(slint::VecModel::from(options)),
        index,
        minimum: 0,
        maximum: 0,
        step: 0,
        value: 0,
        text: slint::SharedString::default(),
    }
}

/// Models whose confirmed state reports the boolean noise-canceling flag but no sound mode, so this page cannot draw
/// its control.
///
/// The D1301 is the only one: its state carries `noise_canceling` and the session writes it with
/// [`SessionCommand::SetNoiseCanceling`], but the page draws a sound mode (the release 1-11 scale, ambient tiles, the
/// current mode's sub-mode rows) and a boolean flag fits none of those shapes. A control would need a new boolean row
/// form on the release page and a Sound modes page for a model the release window never lists, i.e. a new page shape
/// that needs its own evidence; this milestone names the limit instead of drawing a control the page cannot confirm.
/// The test below keeps the constant from going stale and proves the page publishes no fictitious control for these
/// models.
const NOISE_CANCELING_WITHOUT_SOUND_MODE: &[ModelDriver] = &[ModelDriver::D1301];

/// Whether the confirmed state offers the Sound modes page: a reported mode plus the typed command that changes it.
///
/// The D1301's boolean noise-canceling flag alone is not a page: it is the named limit
/// [`NOISE_CANCELING_WITHOUT_SOUND_MODE`].
pub(super) fn page_supported(confirmed: Option<&DeviceState>) -> bool {
    confirmed.is_some_and(|state| {
        // The named limit is applied here, not only documented: a model whose only sound control is the boolean
        // noise-canceling flag gets no page that would have to invent a row shape for it.
        if NOISE_CANCELING_WITHOUT_SOUND_MODE.contains(&state.model) {
            return false;
        }
        state.sound_mode.is_some()
            && (state.sound_mode_setting().is_some()
                || state.model.capabilities().ambient_sound_mode_write)
    })
}

/// The window's Sound pages for the confirmed state and the groups the settings pages fill, in the sidebar's order.
///
/// The Equalizer page is this backend's own surface and stays listed; the Sound modes page joins it only when the
/// confirmed state reports a mode this window can write, so a model without one is not offered an empty page. The
/// Sound and effects page joins them when the settings catalog fills it, and Quick presets closes the section. The
/// section's membership and order are [`crate::view::sound_section`], the rule the release window publishes too
/// (#358), so one device presents one navigation through either entry.
pub(super) fn sound_pages(
    confirmed: Option<&DeviceState>,
    groups: &[SettingGroup],
) -> Vec<crate::Page> {
    let mut present = Vec::new();
    if page_supported(confirmed) {
        present.push(SettingGroup::SoundModes);
    }
    present.push(SettingGroup::Equalizer);
    if groups.contains(&SettingGroup::SoundEffects) {
        present.push(SettingGroup::SoundEffects);
    }
    crate::view::sound_section(&present)
}

/// The Sound modes page's actions and publication, tied to the active session and the window's banner.
#[derive(Clone)]
pub(super) struct ModesBinding {
    session: SessionRef,
    runtime: tokio::runtime::Handle,
    state: Arc<Mutex<ModesState>>,
    banner: BannerBinding,
    /// Tells the UI thread that a tray mode command reached its typed end, so the panel re-reads its view.
    dispatch: Dispatch,
}

impl ModesBinding {
    pub(super) fn new(
        session: SessionRef,
        runtime: tokio::runtime::Handle,
        banner: BannerBinding,
        dispatch: Dispatch,
        notice_clock: TrayNoticeClock,
    ) -> Self {
        Self {
            session,
            runtime,
            state: Arc::new(Mutex::new(ModesState {
                notice_clock,
                ..ModesState::default()
            })),
            banner,
            dispatch,
        }
    }

    fn lock(&self) -> MutexGuard<'_, ModesState> {
        self.state
            .lock()
            .unwrap_or_else(|poison| poison.into_inner())
    }

    /// Publishes the page of the confirmed snapshot; called for every session view.
    pub(super) fn publish(&self, window: &AppWindow, view: &SessionView) {
        let mut state = self.lock();
        let invalidate_mode_retry = state.apply_view(view);
        let generation = state.generation;
        publish_modes(window, &state);
        drop(state);
        if invalidate_mode_retry {
            self.banner.clear_mode(window, generation);
        }
    }

    /// A preset can finish before the corresponding watch update. Invalidate stale
    /// retries synchronously, including clicks arriving between those two events.
    pub(super) fn observe_audio_confirmation(
        &self,
        window: &AppWindow,
        generation: u64,
        revision: u64,
        confirmed: DeviceState,
    ) -> bool {
        let mut state = self.lock();
        if !state.ready || generation != state.generation || revision <= state.view_revision {
            return false;
        }
        let changed = state.observe_confirmed(revision, Some(confirmed));
        publish_modes(window, &state);
        drop(state);
        if changed {
            self.banner.clear_mode(window, generation);
        }
        true
    }

    /// Republishes the page when a tray mode command reached its typed end and returns a confirmed outcome
    /// that is newer than the shown snapshot, so the rest of the window can publish it before the snapshot
    /// arrives. The outcome is taken once; a later snapshot of at least that revision supersedes it.
    pub(super) fn tray_finished(&self, window: &AppWindow, generation: u64) -> Option<DeviceState> {
        let mut state = self.lock();
        if state.generation != generation {
            return None;
        }
        publish_modes(window, &state);
        state.applied_outcome.take()
    }

    /// Refills the page's labels in the window's new language; the confirmed values stay.
    pub(super) fn retranslate(&self, window: &AppWindow) {
        publish_modes(window, &self.lock());
    }

    /// Clears the page when a new session attempt starts; the confirmed snapshot republishes it.
    pub(super) fn reset_for_open(&self, window: &AppWindow) {
        {
            let mut state = self.lock();
            let notice_clock = state.notice_clock.clone();
            let next_operation = state.next_operation;
            *state = ModesState {
                notice_clock,
                next_operation,
                ..ModesState::default()
            };
            // The reset is a notice event: it clears any notice shown before it, including the preset family's.
            state.set_tray_notice(TrayPanelNotice::None);
        }
        publish_modes(window, &self.lock());
    }

    /// The window's `set-option` action for the page's tiles and sub-mode rows.
    ///
    /// Returns whether the id belongs to this page, so the caller can leave the device-setting rows alone.
    pub(super) fn set_option(&self, window: &AppWindow, id: &str, index: i32) -> bool {
        let Ok(index) = usize::try_from(index) else {
            return false;
        };
        let request = {
            let state = self.lock();
            let Some(confirmed) = state.confirmed else {
                return false;
            };
            match id {
                "ambientSoundMode" => state
                    .ambient_modes()
                    .get(index)
                    .map(|mode| ModeRequest::Ambient(*mode)),
                // Only the shared four-byte ambient family's rows belong to the
                // page's own typed requests; the other families' rows are catalog
                // settings the settings binding answers.
                "noiseCancelingMode"
                    if !confirmed.model.ambient_noise_canceling_modes().is_empty() =>
                {
                    confirmed
                        .model
                        .ambient_noise_canceling_modes()
                        .get(index)
                        .map(|mode| ModeRequest::NoiseCanceling(*mode))
                }
                "transparencyMode"
                    if confirmed
                        .model
                        .capabilities()
                        .ambient_transparency_mode_write =>
                {
                    confirmed
                        .model
                        .ambient_transparency_modes()
                        .get(index)
                        .map(|mode| ModeRequest::Transparency(*mode))
                }
                _ => return false,
            }
        };
        let Some(request) = request else {
            return true;
        };
        self.submit(window, request, None);
        true
    }

    /// Repeats the request the main window's shown banner belongs to, keeping its command identity.
    ///
    /// The command is checked against the current confirmed state before dispatch: a mode already confirmed
    /// by a newer command or no longer offered invalidates the stale Retry without sending a frame, and a
    /// retry already in flight ignores a repeated click.
    pub(super) fn retry(
        &self,
        window: &AppWindow,
        request: ModeRequest,
        token: CommandToken,
    ) -> bool {
        let availability = self.lock().retry_availability(request, token.generation());
        match availability {
            ModeRequestAvailability::Pending => false,
            ModeRequestAvailability::Ready => self.submit_for(window, request, Some(token), None),
            ModeRequestAvailability::AlreadyConfirmed | ModeRequestAvailability::Unavailable => {
                self.abandon_retry(window, token, request);
                false
            }
        }
    }

    /// Repeats a failed tray selection from the main window's banner without depending on which notice
    /// currently owns the tray panel's single notice slot.
    pub(super) fn retry_tray_mode(
        &self,
        window: &AppWindow,
        request: ModeRequest,
        token: CommandToken,
        request_panel: TrayPanelRequest,
        key: String,
        epoch: u64,
    ) -> bool {
        let availability = self.lock().retry_availability(request, token.generation());
        match availability {
            ModeRequestAvailability::Pending => false,
            ModeRequestAvailability::Ready => self.submit_for(
                window,
                request,
                Some(token),
                Some(TrayModeSubmission {
                    request: request_panel,
                    key,
                    epoch,
                }),
            ),
            ModeRequestAvailability::AlreadyConfirmed | ModeRequestAvailability::Unavailable => {
                self.abandon_retry(window, token, request);
                false
            }
        }
    }

    /// Records a main-window Retry while only a preset is pending. The retry shows as the tray's
    /// pending mode and keeps both surfaces busy, but its command is not dispatched until that preset
    /// reaches its typed end and the retry is revalidated against the then confirmed state.
    pub(super) fn defer_tray_retry(
        &self,
        window: &AppWindow,
        request: ModeRequest,
        token: CommandToken,
        request_panel: TrayPanelRequest,
        key: String,
        epoch: u64,
    ) -> bool {
        let ready = {
            let mut state = self.lock();
            if state.tray_pending.is_some()
                || state.retry_in_flight.is_some()
                || state.deferred_retry.is_some()
            {
                return false;
            }
            if state.ready
                && state.generation == token.generation()
                && state.request_availability(request) == ModeRequestAvailability::Ready
            {
                let baseline_mode = state.confirmed_mode_key();
                state.deferred_retry = Some(DeferredModeRetry {
                    request,
                    token: token.clone(),
                    request_panel,
                    key,
                    epoch,
                    baseline_mode,
                });
                state.tray_retry = None;
                state.set_tray_notice(TrayPanelNotice::None);
                true
            } else {
                false
            }
        };
        if !ready {
            self.abandon_retry(window, token, request);
        }
        ready
    }

    /// Dispatches a deferred main-window Retry once the preset that preceded it settled and the
    /// request is still ready against the confirmed state. An already-confirmed or unavailable target
    /// is abandoned without a frame; a connection or generation change also abandons it.
    pub(super) fn resume_deferred_retry(&self, window: &AppWindow) -> bool {
        let (deferred, ready) = {
            let mut state = self.lock();
            let Some(deferred) = state.deferred_retry.clone() else {
                return false;
            };
            let confirmed = state.confirmed.as_ref();
            let ready = state.tray_pending.is_none()
                && state.retry_in_flight.is_none()
                && state.ready
                && state.generation == deferred.token.generation()
                && confirmed.is_some_and(|confirmed| {
                    ModesState::mode_key(confirmed) == deferred.baseline_mode
                })
                && confirmed.is_some_and(|confirmed| {
                    state.request_availability_in(confirmed, deferred.request)
                        == ModeRequestAvailability::Ready
                });
            state.deferred_retry = None;
            (deferred, ready)
        };
        if !ready {
            self.abandon_retry(window, deferred.token, deferred.request);
            return false;
        }
        self.submit_for(
            window,
            deferred.request,
            Some(deferred.token),
            Some(TrayModeSubmission {
                request: deferred.request_panel,
                key: deferred.key,
                epoch: deferred.epoch,
            }),
        )
    }

    /// Whether the failed tray mode `key` is still the selection the main window's mode banner describes.
    pub(super) fn owns_tray_retry(&self, key: &str) -> bool {
        let state = self.lock();
        state.tray_retry.as_ref().and_then(ModeRequest::tray_key) == Some(key)
            || state
                .tray_pending
                .as_ref()
                .is_some_and(|pending| pending.key == key)
            || state
                .deferred_retry
                .as_ref()
                .is_some_and(|deferred| deferred.key == key)
    }

    /// Whether a mode command is already pending, including a deferred main-window Retry. A Retry
    /// click on a mode banner while this holds sends nothing and must not spend a fresh submission.
    pub(super) fn retry_waiting(&self) -> bool {
        let state = self.lock();
        state.tray_pending.is_some()
            || state.retry_in_flight.is_some()
            || state.deferred_retry.is_some()
    }

    /// Removes a deferred Retry and returns the token of its shown banner so a newer main-window
    /// mode command can dismiss the old failure instead of letting it resurface.
    pub(super) fn take_deferred_retry_token(&self) -> Option<CommandToken> {
        self.lock()
            .deferred_retry
            .take()
            .map(|deferred| deferred.token)
    }

    /// Clears the failed tray selection when its tile is no longer offered (for example Airplane Mode was
    /// hidden in the tray settings). A pending selection is left to its own typed completion.
    pub(super) fn retire_unoffered_tray_retry(
        &self,
        offered: impl Fn(&str) -> bool,
    ) -> Option<String> {
        self.lock().retire_unoffered_tray_retry(offered)
    }

    /// Invalidates a mode Retry whose command is already confirmed or no longer offered: the main banner is
    /// dismissed and the matching failed tray selection is cleared without sending a frame.
    pub(super) fn abandon_retry(
        &self,
        window: &AppWindow,
        token: CommandToken,
        request: ModeRequest,
    ) {
        {
            let mut state = self.lock();
            if state.tray_retry == Some(request) && state.tray_pending.is_none() {
                state.tray_retry = None;
                state.set_tray_notice(TrayPanelNotice::None);
            }
        }
        self.banner.abandon_token(window, &token);
    }

    /// Clears the direct-mode retry guard when its own typed completion is processed on the UI thread.
    pub(super) fn finish_direct_retry(&self, token: &CommandToken) -> bool {
        self.lock().finish_direct_retry(token)
    }

    /// The tray panel's pending mode key, the notice of its last mode selection and that notice's sequence from
    /// the shared clock; the view adapter compares the sequence with the preset progress's.
    pub(super) fn tray_feedback(&self) -> (Option<String>, TrayPanelNotice, u64) {
        let state = self.lock();
        (
            state
                .tray_pending
                .as_ref()
                .map(|pending| pending.key.clone())
                .or_else(|| {
                    state
                        .deferred_retry
                        .as_ref()
                        .map(|deferred| deferred.key.clone())
                }),
            state.tray_notice,
            state.tray_notice_sequence,
        )
    }

    /// Drops the tray panel's pending mode, notice, retry and strength memory when the target or attempt changes.
    pub(super) fn clear_tray(&self) {
        let mut state = self.lock();
        state.clear_tray();
    }

    /// The stable key of the failed tray mode selection the panel's Retry may repeat, while the confirmed
    /// snapshot still offers that mode.
    pub(super) fn tray_retry_key(&self) -> Option<String> {
        let state = self.lock();
        let key = state.tray_retry?.tray_key()?;
        state.mode_offered(key).then(|| key.to_owned())
    }

    /// Repeat the original selection, even when a different strength of the same mode
    /// was confirmed while this command was pending. A new tile click still uses the catalog.
    pub(super) fn repeat_tray_selection(
        &self,
        window: &AppWindow,
        panel: TrayPanelRequest,
        epoch: u64,
    ) -> bool {
        let TrayPanelAction::ChooseMode(key) = &panel.action else {
            return false;
        };
        let selection = {
            let mut state = self.lock();
            let Some(selection) = state.tray_retry else {
                return false;
            };
            if selection.tray_key() != Some(key.as_str()) {
                return false;
            }
            match state.retry_availability(selection, state.generation) {
                ModeRequestAvailability::Pending => return false,
                ModeRequestAvailability::Unavailable
                | ModeRequestAvailability::AlreadyConfirmed => {
                    state.tray_retry = None;
                    state.set_tray_notice(TrayPanelNotice::None);
                    return false;
                }
                ModeRequestAvailability::Ready => selection,
            }
        };
        self.submit_for(
            window,
            selection,
            None,
            Some(TrayModeSubmission {
                key: key.clone(),
                request: panel,
                epoch,
            }),
        )
    }

    /// Records a refusal of a tray mode selection that never reached the session.
    pub(super) fn tray_refused(&self) {
        let mut state = self.lock();
        state.set_tray_notice(TrayPanelNotice::ModeRejected);
        state.tray_retry = None;
    }

    /// Selects the ambient mode with the stable key the tray panel offered.
    ///
    /// The key is resolved against the confirmed state with the same shared catalog setting that built the
    /// panel's mode list and translated by the catalog into the model's typed command: the ambient families'
    /// `SetAmbientSoundMode`, and the positioned A3954's `SetSoundMode` with the mode's remembered strength. The
    /// command is dispatched through the same [`Self::submit_for`] path in the confirmed generation, so it goes to
    /// the one session. Selecting the already confirmed mode, an unknown key or a missing confirmed state sends no
    /// frame. Returns whether the request was accepted.
    pub(super) fn choose_tray_mode(
        &self,
        window: &AppWindow,
        request: TrayPanelRequest,
        epoch: u64,
    ) -> bool {
        let TrayPanelAction::ChooseMode(key) = &request.action else {
            return false;
        };
        let mode_request = {
            let mut state = self.lock();
            if state.tray_pending.is_some() || state.deferred_retry.is_some() {
                return false;
            }
            // A new selection supersedes the failed one: Retry repeats only the last failed tray selection.
            state.tray_retry = None;
            let Some(confirmed) = state.confirmed else {
                state.set_tray_notice(TrayPanelNotice::ModeRejected);
                return false;
            };
            let Some(Setting::Select { setting, value }) =
                catalog::setting(&confirmed, &Readout::default(), SettingId::AmbientSoundMode)
            else {
                state.set_tray_notice(TrayPanelNotice::ModeRejected);
                return false;
            };
            if !setting.options.iter().any(|option| option == key) {
                state.set_tray_notice(TrayPanelNotice::ModeRejected);
                return false;
            }
            if value.as_ref() == key.as_str() {
                // The confirmed mode is already the requested one: no frame, and the old error is resolved.
                state.set_tray_notice(TrayPanelNotice::None);
                return true;
            }
            // The one strength memory of this connection generation: it was updated by confirmed Ready
            // snapshots only, so returning to a mode restores the strength the device confirmed for it.
            let strengths = state.strengths;
            let command = catalog::command(
                &confirmed,
                &Readout::default(),
                SettingId::AmbientSoundMode,
                &Value::String(key.clone().into()),
                &strengths,
            );
            let Ok(catalog::Command::Session(command)) = command else {
                state.set_tray_notice(TrayPanelNotice::ModeRejected);
                return false;
            };
            let mode_request = match command {
                SessionCommand::SetAmbientSoundMode(mode) => ModeRequest::Ambient(mode),
                SessionCommand::SetSoundMode(setting) => ModeRequest::SoundMode(setting),
                _ => {
                    state.set_tray_notice(TrayPanelNotice::ModeRejected);
                    return false;
                }
            };
            state.set_tray_notice(TrayPanelNotice::None);
            mode_request
        };
        self.submit_for(
            window,
            mode_request,
            None,
            Some(TrayModeSubmission {
                request: request.clone(),
                key: key.clone(),
                epoch,
            }),
        )
    }

    /// Clears a tray pending selection that still matches `request` and shows its failure.
    fn fail_tray(&self, request: &TrayPanelRequest, selection: ModeRequest) {
        let mut state = self.lock();
        if state
            .tray_pending
            .as_ref()
            .is_some_and(|pending| pending.request == *request)
        {
            state.tray_pending = None;
        }
        state.tray_retry = Some(selection);
        state.set_tray_notice(TrayPanelNotice::ModeRejected);
    }

    /// Submits one typed mode change and shows its typed result in the window's existing banner.
    ///
    /// The page keeps showing the confirmed snapshot: only a fresh snapshot that reports the request changes a tile,
    /// a row or the scale. A refusal before any frame is the "kept its previous value" banner; a write the device did
    /// not confirm says the current value is unknown.
    fn submit(&self, window: &AppWindow, request: ModeRequest, retry: Option<CommandToken>) {
        let _ = self.submit_for(window, request, retry, None);
    }

    /// Dispatches one typed mode change in the shown generation and shows its typed result in the existing banner.
    ///
    /// A request made from the tray panel passes its admitted request and stable key: the panel's pending key is
    /// recorded only when the session accepted the command, and a failed command clears it and sets the notice.
    /// Returns whether the session accepted the command (refusals before any frame return `false`).
    fn submit_for(
        &self,
        window: &AppWindow,
        request: ModeRequest,
        retry: Option<CommandToken>,
        tray: Option<TrayModeSubmission>,
    ) -> bool {
        let retrying = retry.is_some();
        let generation = self.lock().generation;
        let Some(handle) = self.session.handle() else {
            if let Some(tray) = &tray {
                self.fail_tray(&tray.request, request);
            }
            return false;
        };
        let new_main_command = retry.is_none() && tray.is_none();
        let token = retry.unwrap_or_else(|| {
            self.banner
                .submit(generation, RetryAction::ModeSelection(request))
        });
        if new_main_command {
            let deferred = self.lock().deferred_retry.take();
            if let Some(deferred) = deferred {
                // The newer main-window selection is the user's latest intent; the deferred Retry
                // must not be sent after it or overwrite its confirmed state.
                self.banner.abandon_token(window, &deferred.token);
            }
        }
        match handle.dispatch_in_generation(request.command(), generation) {
            Ok(pending) => {
                let command = pending.id();
                let tray_submission = tray.map(|tray| {
                    let mut state = self.lock();
                    let operation = state.next_operation;
                    state.next_operation += 1;
                    let pending = TrayPendingMode {
                        selection: request,
                        key: tray.key,
                        request: tray.request,
                        generation,
                        epoch: tray.epoch,
                        command,
                        operation,
                    };
                    state.tray_pending = Some(pending.clone());
                    state.set_tray_notice(TrayPanelNotice::None);
                    state.tray_retry = None;
                    pending
                });
                if retrying && tray_submission.is_none() {
                    let mut state = self.lock();
                    state.retry_in_flight = Some(token.clone());
                }
                let dispatch = Arc::clone(&self.dispatch);
                let tray_state = tray_submission.map(|pending| (Arc::clone(&self.state), pending));
                self.runtime.spawn(async move {
                    let (result, revision) = pending.wait_with_admission_and_revision().await;
                    let tone = super::banner::tone_of_outcome(&result);
                    let epoch = token.epoch();
                    let mut finished = tray_state.is_none();
                    let mut stale_for_newer = false;
                    if let Some((state, tray_pending)) = &tray_state {
                        // The command's own typed completion settles this exact pending selection; this
                        // shared state is the tray view's source, so it is updated even when the write ended
                        // without a new snapshot. A stale result of another request changes nothing.
                        let mut state = state.lock().unwrap_or_else(|poison| poison.into_inner());
                        let completion = state.finish_tray_command(tray_pending, &result, revision);
                        match completion {
                            TrayCompletion::Confirmed { .. } | TrayCompletion::Failed => {
                                finished = true;
                            }
                            TrayCompletion::Ignored => {
                                stale_for_newer = state.tray_pending.is_some();
                            }
                        }
                    }
                    if finished && let Some((_, tray_pending)) = &tray_state {
                        // The tray view changed without a new session snapshot (an unconfirmed write keeps the
                        // connection Ready): the panel must re-read `tray_panel_view` on this event.
                        dispatch(Event::TrayModeFinished {
                            epoch: tray_pending.epoch,
                            generation: tray_pending.generation,
                            key: tray_pending.key.clone(),
                            revision,
                        });
                    }
                    if !stale_for_newer {
                        dispatch(Event::ModeFinished {
                            epoch,
                            token,
                            tone,
                            revision,
                        });
                    }
                });
                true
            }
            Err(error) => {
                self.banner
                    .fail(window, token, tone_of_dispatch_error(&error));
                if let Some(tray) = &tray {
                    self.fail_tray(&tray.request, request);
                }
                tracing::debug!("the pilot refused the sound-mode change: {error:?}");
                false
            }
        }
    }
}

/// Publishes the page's `AppState` values from the confirmed state; nothing here is a requested value.
pub(super) fn publish_modes(window: &AppWindow, state: &ModesState) {
    let app = window.global::<AppState>();
    let localized = window.global::<LocalizedText>();
    if state.confirmed.is_none() {
        app.set_mode_scale(true);
        app.set_modes(ModelRc::default());
        app.set_mode_index(-1);
        app.set_mode_rows(ModelRc::default());
        return;
    }
    app.set_mode_scale(state.scale());
    if state.scale() {
        // The release window's scale uses `AppState.scale-position`, which is published with the confirmed values;
        // the model offers no tile list on that page.
        app.set_modes(ModelRc::default());
        app.set_mode_index(-1);
    } else {
        // A tile's name comes from the window's localization catalogue by the mode's protocol code; the library's
        // own label is the fallback for a code the catalogue does not know.
        let (options, index) = state.tiles();
        let options = options
            .into_iter()
            .map(|option| ModeOption {
                value: option.value.clone(),
                label: localized.invoke_mode_label(
                    option.value.clone(),
                    ambient_mode_label(option.value.as_str())
                        .unwrap_or_default()
                        .into(),
                ),
            })
            .collect();
        // The model is rebuilt only when its shape changes: a confirmed snapshot that leaves the page as it was must
        // not replace the tile the keyboard focus is on.
        if let Some(model) = crate::models::updated(&app.get_modes(), options) {
            app.set_modes(model);
        }
        app.set_mode_index(index);
    }
    // The current mode's settings rows name their setting through the same catalogue, by the shared setting id, and
    // their options are displayed English values translated like every other option.
    let mut rows = state.rows();
    for row in &mut rows {
        row.label = localized.invoke_setting_label(row.id.clone(), row.label.clone());
        let options: Vec<slint::SharedString> = row
            .options
            .iter()
            .map(|option| localized.invoke_option(option.clone()))
            .collect();
        row.options = ModelRc::new(slint::VecModel::from(options));
    }
    if let Some(rows) = crate::models::updated(&app.get_mode_rows(), rows) {
        app.set_mode_rows(rows);
    }
    // The measured A3954 has an airplane control, but the core's only positioned write has no airplane position: the
    // chip stays hidden instead of offering a control that would not reach the device.
    app.set_airplane_index(-1);
}

/// Publishes the sidebar's SOUND pages for the confirmed state and the groups the settings pages fill.
///
/// `app_settings` publishes the device pages; the sound-mode page joins the list only while the confirmed state
/// offers a mode this window can write, so a model without one keeps the list it had instead of gaining an empty
/// page, and the Sound and effects page joins it only while that page's catalog rows exist.
pub(super) fn publish_sound_pages(
    window: &AppWindow,
    confirmed: Option<&DeviceState>,
    groups: &[SettingGroup],
) {
    let pages = sound_pages(confirmed, groups);
    let app = window.global::<AppState>();
    if let Some(model) = crate::models::updated(&app.get_sound_pages(), pages) {
        app.set_sound_pages(model);
    }
}

/// Publishes one snapshot's Sound modes page without a session, for the window wiring tests.
#[cfg(test)]
pub(super) fn publish_snapshot(window: &AppWindow, view: &SessionView) {
    let mut state = ModesState::default();
    state.apply_view(view);
    publish_modes(window, &state);
    let groups = view
        .last_confirmed
        .as_ref()
        .map_or_else(Vec::new, |confirmed| {
            super::app_settings::page_groups(
                confirmed,
                &openscq30_lib::client::catalog::Readout::default(),
            )
        });
    publish_sound_pages(window, view.last_confirmed.as_ref(), &groups);
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use openscl4_models::{DeviceState, ManagedSoundModeField, ModelDriver};
    use openscl4_session::{
        CommandError, ConnectionState, IoStage, ReconnectPolicy, SessionError, SessionHandle,
        SessionRunner,
    };
    use openscl4_transport::{ConnectTarget, RedactedMac, TransportProvider};
    use openscl4_transport_mock::{
        VirtualA3027, VirtualA3028, VirtualA3029, VirtualA3030, VirtualA3031, VirtualA3035,
        VirtualA3062, VirtualA3931, VirtualA3933, VirtualA3935, VirtualA3936, VirtualA3939,
        VirtualA3949, VirtualA3952, VirtualA3968, VirtualD1202, VirtualSoundcoreDevice,
    };
    use openscq30_lib::client::catalog::{self, Readout, RememberedStrengths};
    use openscq30_lib::client::sound_mode::ambient_transparency_mode_label;
    use openscq30_lib::settings::{Setting, Value};

    use super::*;
    use crate::pilot::test_fixtures::{a3949_state, a3954_state, state_from_fixture};

    /// The groups the settings binding passes to the live sound-page publication for a confirmed state, without a
    /// readout: the shared catalog's groups plus the About page the window fills from the confirmed identity.
    fn settings_page_groups(state: &DeviceState) -> Vec<SettingGroup> {
        crate::pilot::app_settings::page_groups(
            state,
            &openscq30_lib::client::catalog::Readout::default(),
        )
    }

    fn d1301_state() -> DeviceState {
        state_from_fixture(
            ModelDriver::D1301,
            include_bytes!(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/../core/data/d1301-post-sleep-pause.bin"
            )),
        )
    }

    fn view(connection: ConnectionState, last_confirmed: Option<DeviceState>) -> SessionView {
        SessionView {
            revision: 1,
            generation: 1,
            connection,
            last_confirmed,
            peers: None,
        }
    }

    fn ready(state: DeviceState) -> SessionView {
        view(ConnectionState::Ready(state), Some(state))
    }

    fn tray_pending(
        mode: SoundMode,
        stamp: (u64, u64),
        generation: u64,
        epoch: u64,
        command: u64,
        operation: u64,
    ) -> TrayPendingMode {
        let key = mode.code();
        TrayPendingMode {
            selection: ModeRequest::Ambient(mode),
            key: key.to_owned(),
            request: TrayPanelRequest {
                action: TrayPanelAction::ChooseMode(key.to_owned()),
                stamp: crate::app::tray::TrayPanelStamp::new(stamp.0, stamp.1),
                preset_revision: 0,
            },
            generation,
            epoch,
            command: CommandId(command),
            operation,
        }
    }

    fn mode_state(mode: SoundMode) -> DeviceState {
        let mut state = a3954_state();
        state.sound_mode = Some(mode);
        state
    }

    fn target() -> ConnectTarget {
        ConnectTarget {
            mac: RedactedMac::from_octets([0; 6]),
            service: None,
        }
    }

    async fn confirmed_view(handle: &SessionHandle) -> Arc<SessionView> {
        tokio::time::timeout(Duration::from_secs(3), handle.confirmed_view())
            .await
            .expect("the session confirms a snapshot in time")
            .expect("the session stays open")
    }

    #[test]
    fn the_positioned_model_keeps_the_release_scale_and_gets_no_tiles_or_rows() {
        let mut modes = ModesState::default();
        modes.apply_view(&ready(a3954_state()));
        assert!(modes.scale());
        assert!(modes.ambient_modes().is_empty());
        let (tiles, index) = modes.tiles();
        assert!(tiles.is_empty());
        assert_eq!(-1, index);
        assert!(modes.rows().is_empty());
        assert!(page_supported(Some(&a3954_state())));
        assert_eq!(
            vec![
                crate::Page::SoundModes,
                crate::Page::Equalizer,
                crate::Page::Effects,
                crate::Page::Presets
            ],
            sound_pages(Some(&a3954_state()), &settings_page_groups(&a3954_state()))
        );
    }

    #[test]
    fn the_ambient_model_gets_tiles_of_its_confirmed_mode() {
        let state = state_from_fixture(
            ModelDriver::A3062,
            include_bytes!(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/../core/data/a3062-pilot-state.bin"
            )),
        );
        assert_eq!(Some(SoundMode::Normal), state.sound_mode);
        let mut modes = ModesState::default();
        modes.apply_view(&ready(state));
        assert!(!modes.scale(), "an ambient model is not drawn as the scale");
        assert_eq!(
            vec![
                "noiseCancelingMode",
                "manualNoiseCanceling",
                "manualTransparency",
                "windNoiseSuppression"
            ],
            modes
                .rows()
                .iter()
                .map(|row| row.id.to_string())
                .collect::<Vec<_>>(),
            "the A3062 publishes the catalog's confirmed sub-mode rows"
        );
        let (tiles, index) = modes.tiles();
        let values: Vec<&str> = tiles.iter().map(|tile| tile.value.as_str()).collect();
        assert_eq!(
            vec!["NoiseCanceling", "Transparency", "Normal"],
            values,
            "the legacy registration's order"
        );
        assert_eq!(2, index, "the confirmed Normal mode is selected");
        assert_eq!(
            vec![
                crate::Page::SoundModes,
                crate::Page::Equalizer,
                crate::Page::Effects,
                crate::Page::Presets
            ],
            sound_pages(Some(&state), &settings_page_groups(&state)),
            "the pages this model fills are listed in the shared SOUND order"
        );
    }

    #[test]
    fn a_model_without_a_sound_mode_offers_no_sound_modes_page() {
        let state = a3949_state();
        assert_eq!(None, state.sound_mode);
        assert!(!page_supported(Some(&state)));
        assert_eq!(
            vec![
                crate::Page::Equalizer,
                crate::Page::Effects,
                crate::Page::Presets
            ],
            sound_pages(Some(&state), &settings_page_groups(&state)),
            "the equalizer and gaming-mode pages stay listed, and Quick presets closes SOUND"
        );
        let mut modes = ModesState::default();
        modes.apply_view(&ready(state));
        let (tiles, index) = modes.tiles();
        assert!(tiles.is_empty());
        assert_eq!(-1, index);
        assert!(
            modes.rows().is_empty(),
            "the A3949 has no confirmed mode, so no sub-mode row is invented for it"
        );
    }

    /// The D1301's boolean noise-canceling flag is a named limit, not a silently missing control: the core writes it,
    /// but the model confirms no sound mode, so the page draws nothing for it instead of a fictitious row.
    #[test]
    fn the_sleep_buds_noise_canceling_flag_is_a_named_limit_not_a_page_control() {
        let state = d1301_state();
        assert_eq!(None, state.sound_mode, "the D1301 confirms no sound mode");
        assert!(
            state.noise_canceling.is_some(),
            "the measured sleep state reports the flag"
        );
        assert!(
            state.model.capabilities().noise_canceling_write,
            "the core writes the flag"
        );
        assert!(
            NOISE_CANCELING_WITHOUT_SOUND_MODE.contains(&state.model),
            "the model is named in the limit"
        );
        assert!(
            !page_supported(Some(&state)),
            "no page without a sound mode to draw"
        );
        assert_eq!(
            vec![crate::Page::Equalizer, crate::Page::Presets],
            sound_pages(Some(&state), &settings_page_groups(&state)),
            "the flagged model fills no Sound and effects page, and Quick presets is in SOUND"
        );
        let mut modes = ModesState::default();
        modes.apply_view(&ready(state));
        assert!(
            modes.rows().is_empty(),
            "the page must not show a fictitious noise-canceling control"
        );
        let (tiles, index) = modes.tiles();
        assert!(tiles.is_empty());
        assert_eq!(-1, index);
    }

    /// The limit names every model the core gives the noise-canceling write without a sound-mode page shape; a new
    /// capability fails this test instead of silently getting no control on the page.
    #[test]
    fn every_model_with_the_flag_and_no_sound_mode_is_named_in_the_limit() {
        for model in openscl4_models::registry::DRIVERS {
            if !model.capabilities().noise_canceling_write {
                continue;
            }
            let capabilities = model.capabilities();
            assert!(
                NOISE_CANCELING_WITHOUT_SOUND_MODE.contains(&model)
                    || capabilities.positioned_sound_mode_write
                    || capabilities.ambient_sound_mode_write,
                "{model:?} writes the noise-canceling flag but has no Sound modes page shape"
            );
        }
        for model in NOISE_CANCELING_WITHOUT_SOUND_MODE {
            let capabilities = model.capabilities();
            assert!(capabilities.noise_canceling_write, "{model:?}");
            assert!(
                !capabilities.positioned_sound_mode_write && !capabilities.ambient_sound_mode_write,
                "{model:?} has a sound-mode page shape"
            );
        }
    }

    #[test]
    fn the_shared_ambient_sub_mode_row_order_is_the_registration_order() {
        // The option order differs between the two model pairs: the A3931/A3935 list Transport, Outdoor, Indoor, while
        // the A3933/A3939 list Transport, Indoor, Outdoor. The page must use each model's own order, so a confirmed
        // value keeps its position the release window would draw it at.
        assert_eq!(
            &[
                AmbientNoiseCancelingMode::Transport,
                AmbientNoiseCancelingMode::Outdoor,
                AmbientNoiseCancelingMode::Indoor,
            ],
            ModelDriver::A3931.ambient_noise_canceling_modes()
        );
        assert_eq!(
            &[
                AmbientNoiseCancelingMode::Transport,
                AmbientNoiseCancelingMode::Indoor,
                AmbientNoiseCancelingMode::Outdoor,
            ],
            ModelDriver::A3933.ambient_noise_canceling_modes()
        );
    }

    #[tokio::test(start_paused = true)]
    async fn the_shared_ambient_family_reports_its_confirmed_sub_modes() {
        let handle =
            SessionRunner::start_with_policy(VirtualA3931, target(), ReconnectPolicy::External);
        let view = confirmed_view(&handle).await;
        let state = view.last_confirmed.expect("the session confirms the state");
        assert_eq!(Some(ModelDriver::A3931), Some(state.model));
        let mut modes = ModesState::default();
        modes.apply_view(&view);
        assert!(!modes.scale());
        assert_eq!(
            ModeRequestAvailability::Ready,
            modes.request_availability(ModeRequest::NoiseCanceling(
                AmbientNoiseCancelingMode::Outdoor
            )),
            "the shared NoiseCancelingMode setting offers a different sub-mode"
        );
        assert_eq!(
            ModeRequestAvailability::AlreadyConfirmed,
            modes.request_availability(ModeRequest::NoiseCanceling(
                AmbientNoiseCancelingMode::Transport
            )),
            "the confirmed Transport sub-mode is already satisfied"
        );
        let rows = modes.rows();
        assert_eq!(1, rows.len(), "the confirmed mode is noise canceling");
        assert_eq!("noiseCancelingMode", rows[0].id.as_str());
        assert_eq!(
            vec!["Transport", "Outdoor", "Indoor"],
            rows[0]
                .options
                .iter()
                .map(|option| option.to_string())
                .collect::<Vec<_>>()
        );
        assert_eq!(0, rows[0].index, "the confirmed Transport sub-mode");
        let mut wrong_parent = state;
        wrong_parent.sound_mode = Some(SoundMode::Normal);
        modes.confirmed = Some(wrong_parent);
        assert_eq!(
            ModeRequestAvailability::Unavailable,
            modes.request_availability(ModeRequest::NoiseCanceling(
                AmbientNoiseCancelingMode::Outdoor
            )),
            "a sub-mode Retry requires its confirmed parent mode"
        );
        handle.close().await.expect("close the virtual link");
    }

    #[tokio::test(start_paused = true)]
    async fn a_tile_sends_the_ambient_mode_command_and_waits_for_the_confirmed_snapshot() {
        let handle =
            SessionRunner::start_with_policy(VirtualA3062, target(), ReconnectPolicy::External);
        let view = confirmed_view(&handle).await;
        let mut modes = ModesState::default();
        modes.apply_view(&view);
        let (_, index) = modes.tiles();
        assert_eq!(2, index);
        let pending = handle
            .dispatch_in_generation(
                ModeRequest::Ambient(SoundMode::NoiseCanceling).command(),
                view.generation,
            )
            .expect("the ambient write is admitted");
        let (result, _revision) = pending.wait_with_admission_and_revision().await;
        assert!(
            matches!(result, Ok(openscl4_session::CommandOutcome::Applied(_))),
            "a fresh snapshot confirms the mode: {result:?}"
        );
        let confirmed = handle
            .confirmed_view()
            .await
            .expect("the session stays open");
        assert_eq!(
            Some(SoundMode::NoiseCanceling),
            confirmed.last_confirmed.and_then(|state| state.sound_mode)
        );
        modes.apply_view(&confirmed);
        let (_, index) = modes.tiles();
        assert_eq!(0, index, "the confirmed tile moved to the reported mode");
        handle.close().await.expect("close the virtual link");
    }

    #[tokio::test(start_paused = true)]
    async fn a_sub_mode_row_sends_its_typed_command() {
        let handle =
            SessionRunner::start_with_policy(VirtualA3931, target(), ReconnectPolicy::External);
        let view = confirmed_view(&handle).await;
        let mut modes = ModesState::default();
        modes.apply_view(&view);
        let row = modes.rows().pop().expect("the noise-canceling row");
        // The row's options are the registration's order; the third one is Indoor.
        let indoor = row
            .options
            .iter()
            .position(|option| option == "Indoor")
            .expect("an option");
        let options = view
            .last_confirmed
            .map(|state| state.model.ambient_noise_canceling_modes().to_vec())
            .expect("the model offers the sub-modes");
        let pending = handle
            .dispatch_in_generation(
                ModeRequest::NoiseCanceling(options[indoor]).command(),
                view.generation,
            )
            .expect("the sub-mode write is admitted");
        let (result, _revision) = pending.wait_with_admission_and_revision().await;
        assert!(
            result.is_ok(),
            "a fresh snapshot confirms the sub-mode: {result:?}"
        );
        let confirmed = handle
            .confirmed_view()
            .await
            .expect("the session stays open");
        assert_eq!(
            Some(AmbientNoiseCancelingMode::Indoor),
            confirmed
                .last_confirmed
                .and_then(DeviceState::ambient_noise_canceling_mode)
        );
        handle.close().await.expect("close the virtual link");
    }

    #[tokio::test(start_paused = true)]
    async fn a_one_earbud_equalizer_is_not_offered_by_the_modes_page() {
        // The A3949 has no sound mode at all; the test guards the page list against inventing one for a model whose
        // only sound setting is the equalizer.
        let handle =
            SessionRunner::start_with_policy(VirtualA3949, target(), ReconnectPolicy::External);
        let view = confirmed_view(&handle).await;
        let confirmed = view.last_confirmed;
        assert_eq!(
            vec![
                crate::Page::Equalizer,
                crate::Page::Effects,
                crate::Page::Presets
            ],
            sound_pages(
                confirmed.as_ref(),
                confirmed
                    .as_ref()
                    .map_or_else(Vec::new, settings_page_groups)
                    .as_slice()
            ),
            "no sound-mode page is invented; the gaming-mode page and Quick presets stay"
        );
        handle.close().await.expect("close the virtual link");
    }

    #[test]
    fn a_lost_link_keeps_the_last_confirmed_mode_on_the_page() {
        let mut modes = ModesState::default();
        let state = state_from_fixture(
            ModelDriver::A3062,
            include_bytes!(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/../core/data/a3062-pilot-state.bin"
            )),
        );
        modes.apply_view(&ready(state));
        let (_, confirmed_index) = modes.tiles();
        modes.apply_view(&view(
            ConnectionState::Reconnecting {
                last_confirmed: state,
                reason: openscl4_session::SessionError::Closed,
            },
            Some(state),
        ));
        let (_, index) = modes.tiles();
        assert_eq!(
            confirmed_index, index,
            "the last confirmed mode stays on the page"
        );
        assert!(page_supported(Some(&state)));
    }

    /// The confirmed view of a virtual model, with its session still open.
    async fn confirmed_session(
        provider: impl TransportProvider,
    ) -> (SessionHandle, Arc<SessionView>) {
        let handle =
            SessionRunner::start_with_policy(provider, target(), ReconnectPolicy::External);
        let view = confirmed_view(&handle).await;
        (handle, view)
    }

    fn tile_values(modes: &ModesState) -> Vec<String> {
        let (tiles, _) = modes.tiles();
        tiles.iter().map(|tile| tile.value.to_string()).collect()
    }

    fn expected_tile_index(state: &DeviceState) -> i32 {
        ambient_mode_choices(state.model)
            .iter()
            .position(|mode| Some(*mode) == state.sound_mode)
            .map_or(-1, |index| i32::try_from(index).unwrap_or(-1))
    }

    /// One fixture of the shared four-byte ambient contract: the tiles are the shared order, the mode tile writes the
    /// typed ambient command, and each confirmed sub-mode publishes its select whose command writes the other value.
    async fn the_shared_ambient_model_writes_both_sub_modes(provider: impl TransportProvider) {
        let (handle, view) = confirmed_session(provider).await;
        let state = view.last_confirmed.expect("the session confirms the state");
        let model = state.model;
        let mut modes = ModesState::default();
        modes.apply_view(&view);
        assert!(!modes.scale(), "{model:?} is not drawn as the scale");
        let choices = ambient_mode_choices(model);
        assert_eq!(3, choices.len(), "{model:?} offers the three ambient modes");
        assert_eq!(
            choices
                .iter()
                .map(|mode| mode.code().to_string())
                .collect::<Vec<_>>(),
            tile_values(&modes),
            "{model:?} keeps the shared tile order"
        );
        assert_eq!(
            expected_tile_index(&state),
            modes.tiles().1,
            "{model:?} selects its confirmed mode"
        );
        // The transparency tile's typed command moves the confirmed mode...
        let pending = handle
            .dispatch_in_generation(
                ModeRequest::Ambient(SoundMode::Transparency).command(),
                view.generation,
            )
            .expect("the ambient write is admitted");
        let (result, _revision) = pending.wait_with_admission_and_revision().await;
        assert!(
            matches!(result, Ok(openscl4_session::CommandOutcome::Applied(_))),
            "{model:?}: {result:?}"
        );
        let confirmed = handle
            .confirmed_view()
            .await
            .expect("the session stays open");
        assert_eq!(
            Some(SoundMode::Transparency),
            confirmed.last_confirmed.and_then(|state| state.sound_mode),
            "{model:?}"
        );
        // ...and the confirmed transparency sub-mode publishes its select with the registration's own options.
        modes.apply_view(&confirmed);
        let rows = modes.rows();
        assert_eq!(1, rows.len(), "{model:?} offers its transparency sub-mode");
        assert_eq!("transparencyMode", rows[0].id.as_str());
        let state = confirmed
            .last_confirmed
            .expect("the session confirms the state");
        let options = state.model.ambient_transparency_modes();
        assert!(
            !options.is_empty(),
            "{model:?} registers its transparency sub-modes"
        );
        assert_eq!(
            options
                .iter()
                .map(|mode| ambient_transparency_mode_label(*mode))
                .collect::<Vec<_>>(),
            rows[0]
                .options
                .iter()
                .map(|option| option.to_string())
                .collect::<Vec<_>>(),
            "{model:?}"
        );
        // The #318 AC for this page: the row carries the displayed English values, not the protocol codes, so the
        // window's localization catalogue can resolve them; a code would reach the page untranslated.
        assert!(
            rows[0]
                .options
                .iter()
                .zip(options.iter())
                .all(|(option, mode)| option.as_str() != mode.code()),
            "{model:?} publishes displayed values instead of the sub-mode codes"
        );
        let current = state
            .ambient_transparency_mode()
            .expect("the confirmed transparency sub-mode");
        let target = options
            .iter()
            .copied()
            .find(|mode| *mode != current)
            .expect("a second transparency sub-mode");
        // The row's select sends `SetTransparencyMode`; the fresh confirmed snapshot reports the write.
        let pending = handle
            .dispatch_in_generation(
                ModeRequest::Transparency(target).command(),
                confirmed.generation,
            )
            .expect("the transparency write is admitted");
        let (result, _revision) = pending.wait_with_admission_and_revision().await;
        assert!(result.is_ok(), "{model:?}: {result:?}");
        let after = handle
            .confirmed_view()
            .await
            .expect("the session stays open");
        assert_eq!(
            Some(target),
            after
                .last_confirmed
                .and_then(DeviceState::ambient_transparency_mode),
            "{model:?}"
        );
        handle.close().await.expect("close the virtual link");
    }

    /// The shared four-byte family's page contract, exercised on the virtual responders that confirm both sub-mode
    /// writes: the A3931/A3933/A3935/A3939 models. The A3027/A3030 and A3028/A3029/A3031 families publish the same rows
    /// from the same confirmed-state rule (`ModesState::rows`), but their virtual responders only reproduce the
    /// legacy ordered workaround, so their write confirmation stays with the core session replays
    /// (`a3027_family_replay`) instead of this page test. The pairs differ only in their registration order
    /// (`lib/src/client/sound_mode.rs` keeps the order shared, the models keep the options).
    #[tokio::test(start_paused = true)]
    async fn the_shared_ambient_models_offer_and_confirm_both_sub_modes() {
        the_shared_ambient_model_writes_both_sub_modes(VirtualA3931).await;
        the_shared_ambient_model_writes_both_sub_modes(VirtualA3933).await;
        the_shared_ambient_model_writes_both_sub_modes(VirtualA3935).await;
        the_shared_ambient_model_writes_both_sub_modes(VirtualA3939).await;
    }

    /// The batch-2 ambient family (A3027/A3028/A3029/A3030) publishes the same page contract as the rest of the
    /// ambient models: the shared tile order with the confirmed mode selected, and the confirmed noise-canceling
    /// sub-mode as a select row. These responders replay the legacy ordered workaround, so the test reads the
    /// confirmed page state in each model's own NoiseCanceling mode instead of driving the multi-frame write.
    #[tokio::test(start_paused = true)]
    async fn the_legacy_ambient_family_page_offers_the_confirmed_modes_and_sub_mode() {
        async fn check(provider: impl TransportProvider) {
            let (handle, view) = confirmed_session(provider).await;
            let state = view.last_confirmed.expect("the session confirms the state");
            let model = state.model;
            let mut modes = ModesState::default();
            modes.apply_view(&view);
            assert!(page_supported(Some(&state)), "{model:?} offers the page");
            assert!(!modes.scale(), "{model:?} is drawn as tiles, not the scale");
            let choices = ambient_mode_choices(model);
            assert_eq!(3, choices.len(), "{model:?} offers the three ambient modes");
            assert_eq!(
                choices
                    .iter()
                    .map(|mode| mode.code().to_string())
                    .collect::<Vec<_>>(),
                tile_values(&modes),
                "{model:?} keeps the shared tile order"
            );
            assert_eq!(
                expected_tile_index(&state),
                modes.tiles().1,
                "{model:?} selects its confirmed mode"
            );
            assert_eq!(
                Some(SoundMode::NoiseCanceling),
                state.sound_mode,
                "{model:?} is in the sub-mode's own mode"
            );
            let rows = modes.rows();
            assert_eq!(1, rows.len(), "{model:?} offers its confirmed sub-mode row");
            assert_eq!("noiseCancelingMode", rows[0].id.as_str(), "{model:?}");
            let options = model.ambient_noise_canceling_modes();
            assert_eq!(
                options.len(),
                rows[0].options.row_count(),
                "{model:?} lists the registration's sub-modes"
            );
            let current = state
                .ambient_noise_canceling_mode()
                .expect("the confirmed sub-mode");
            assert_eq!(
                options.iter().position(|mode| *mode == current),
                usize::try_from(rows[0].index).ok(),
                "{model:?} selects its confirmed sub-mode"
            );
            handle.close().await.expect("close the virtual link");
        }
        check(VirtualA3027::with_ambient_mode(SoundMode::NoiseCanceling)).await;
        check(VirtualA3028::with_ambient_mode(SoundMode::NoiseCanceling)).await;
        check(VirtualA3029::with_ambient_mode(SoundMode::NoiseCanceling)).await;
        check(VirtualA3030::with_ambient_mode(SoundMode::NoiseCanceling)).await;
    }

    /// The dual six-byte family has no shared sub-mode block, so its page keeps the tiles only and the tile's typed
    /// ambient command still reaches the device.
    async fn the_dual_family_model_writes_its_ambient_mode(provider: impl TransportProvider) {
        let (handle, view) = confirmed_session(provider).await;
        let state = view.last_confirmed.expect("the session confirms the state");
        let model = state.model;
        let mut modes = ModesState::default();
        modes.apply_view(&view);
        let choices = ambient_mode_choices(model);
        assert_eq!(3, choices.len(), "{model:?}");
        assert_eq!(
            choices
                .iter()
                .map(|mode| mode.code().to_string())
                .collect::<Vec<_>>(),
            tile_values(&modes),
            "{model:?}"
        );
        assert_eq!(expected_tile_index(&state), modes.tiles().1, "{model:?}");
        assert_eq!(
            vec![
                "noiseCancelingMode",
                "transparencyMode",
                "manualNoiseCanceling",
                "windNoiseSuppression"
            ],
            modes
                .rows()
                .iter()
                .map(|row| row.id.to_string())
                .collect::<Vec<_>>(),
            "{model:?} publishes the catalog's confirmed sub-mode rows"
        );
        let target = choices
            .iter()
            .copied()
            .find(|mode| Some(*mode) != state.sound_mode)
            .expect("another ambient mode");
        let pending = handle
            .dispatch_in_generation(ModeRequest::Ambient(target).command(), view.generation)
            .expect("the ambient write is admitted");
        let (result, _revision) = pending.wait_with_admission_and_revision().await;
        assert!(
            matches!(result, Ok(openscl4_session::CommandOutcome::Applied(_))),
            "{model:?}: {result:?}"
        );
        let confirmed = handle
            .confirmed_view()
            .await
            .expect("the session stays open");
        assert_eq!(
            Some(target),
            confirmed.last_confirmed.and_then(|state| state.sound_mode),
            "{model:?}"
        );
        handle.close().await.expect("close the virtual link");
    }

    #[tokio::test(start_paused = true)]
    async fn the_dual_six_byte_family_gets_tiles_and_its_typed_ambient_write() {
        the_dual_family_model_writes_its_ambient_mode(VirtualA3936).await;
        the_dual_family_model_writes_its_ambient_mode(VirtualA3952).await;
        the_dual_family_model_writes_its_ambient_mode(VirtualA3968).await;
    }

    /// One fixture per ambient contract that has tiles only: the extended A3947/A3955 blocks, the single-command A3959
    /// fields, the private seven-byte D1202 block, the separate-identity A3930/A3951, the packed A3035/A3040 and A3062
    /// layouts, the measured A3004 and the A3953/A3957 captures.
    ///
    /// Every one of them shows the same tiles and no sub-mode row: their sub-modes are written by their own typed
    /// commands (the core session tests cover them), but the confirmed state publishes no value this page could show,
    /// so the page draws no control that would not reach the device. These are the documented core limits, kept as a
    /// fixture test instead of a comment only. The families whose confirmed state does publish a sub-mode row
    /// (A3027/A3030, A3028/A3029, A3031 and A3931/A3933/A3935/A3939) are not here: the A3027/A3030, A3028/A3029 and
    /// A3031 writes are covered by the core session replays, and the virtual A3931 family round-trip is
    /// [`the_shared_ambient_models_offer_and_confirm_both_sub_modes`].
    #[test]
    fn every_remaining_ambient_contract_has_one_fixture_on_the_page() {
        let fixtures: [(ModelDriver, &[u8], &[&str]); 13] = [
            (
                ModelDriver::A3947,
                include_bytes!(concat!(
                    env!("CARGO_MANIFEST_DIR"),
                    "/../core/data/a3947-pilot-state.bin"
                )),
                &[
                    "noiseCancelingMode",
                    "transparencyMode",
                    "manualNoiseCanceling",
                    "windNoiseSuppression",
                    "transportationMode",
                    "environmentDetection",
                ],
            ),
            (
                ModelDriver::A3955,
                include_bytes!(concat!(
                    env!("CARGO_MANIFEST_DIR"),
                    "/../core/data/a3955-pilot-state.bin"
                )),
                &[
                    "noiseCancelingMode",
                    "transparencyMode",
                    "manualNoiseCanceling",
                    "windNoiseSuppression",
                    "multiSceneNoiseCanceling",
                    "ancPersonalizedToEarCanal",
                ],
            ),
            (
                ModelDriver::A3959,
                include_bytes!(concat!(
                    env!("CARGO_MANIFEST_DIR"),
                    "/../core/data/a3959-pilot-state.bin"
                )),
                &[
                    "noiseCancelingMode",
                    "manualNoiseCanceling",
                    "windNoiseSuppression",
                    "multiSceneNoiseCanceling",
                    "adaptiveNoiseCancelingSensitivityLevel",
                ],
            ),
            (
                ModelDriver::A3951,
                include_bytes!(concat!(
                    env!("CARGO_MANIFEST_DIR"),
                    "/../core/data/a3951-state.bin"
                )),
                // The separate-identity family echoes its sub-modes but has no
                // selection command, so the page draws no row for them.
                &[],
            ),
            (
                ModelDriver::D1202,
                include_bytes!(concat!(
                    env!("CARGO_MANIFEST_DIR"),
                    "/../core/data/d1202-pilot-state.bin"
                )),
                &[
                    "noiseCancelingMode",
                    "transparencyMode",
                    "manualNoiseCanceling",
                    "windNoiseSuppression",
                    "multiSceneNoiseCanceling",
                    "realTimeAdaptiveNoiseCanceling",
                ],
            ),
            (
                ModelDriver::D1202C,
                include_bytes!(concat!(
                    env!("CARGO_MANIFEST_DIR"),
                    "/../core/data/d1202c-pilot-state.bin"
                )),
                &[
                    "noiseCancelingMode",
                    "transparencyMode",
                    "manualNoiseCanceling",
                    "windNoiseSuppression",
                    "multiSceneNoiseCanceling",
                    "realTimeAdaptiveNoiseCanceling",
                ],
            ),
            (
                ModelDriver::A3035,
                include_bytes!(concat!(
                    env!("CARGO_MANIFEST_DIR"),
                    "/../core/data/a3035-state-reference.bin"
                )),
                &[
                    "noiseCancelingMode",
                    "manualNoiseCanceling",
                    "manualTransparency",
                    "windNoiseSuppression",
                ],
            ),
            (
                ModelDriver::A3040,
                include_bytes!(concat!(
                    env!("CARGO_MANIFEST_DIR"),
                    "/../core/data/a3040-state-reference.bin"
                )),
                &[
                    "noiseCancelingMode",
                    "transparencyMode",
                    "manualNoiseCanceling",
                    "manualTransparency",
                    "windNoiseSuppression",
                ],
            ),
            (
                ModelDriver::A3062,
                include_bytes!(concat!(
                    env!("CARGO_MANIFEST_DIR"),
                    "/../core/data/a3062-pilot-state.bin"
                )),
                &[
                    "noiseCancelingMode",
                    "manualNoiseCanceling",
                    "manualTransparency",
                    "windNoiseSuppression",
                ],
            ),
            (
                ModelDriver::A3004,
                include_bytes!(concat!(
                    env!("CARGO_MANIFEST_DIR"),
                    "/../core/data/a3004-pilot-state.bin"
                )),
                &[],
            ),
            (
                ModelDriver::A3930,
                include_bytes!(concat!(
                    env!("CARGO_MANIFEST_DIR"),
                    "/../core/data/a3930-state.bin"
                )),
                &[],
            ),
            (
                ModelDriver::A3953,
                include_bytes!(concat!(
                    env!("CARGO_MANIFEST_DIR"),
                    "/../core/data/a3953-pilot-state.bin"
                )),
                // The A3953 registration exposes only the wind-noise toggle of
                // its six-byte block.
                &["windNoiseSuppression"],
            ),
            (
                ModelDriver::A3957,
                include_bytes!(concat!(
                    env!("CARGO_MANIFEST_DIR"),
                    "/../core/data/a3957-pilot-state.bin"
                )),
                &[
                    "noiseCancelingMode",
                    "transparencyMode",
                    "manualNoiseCanceling",
                    "windNoiseSuppression",
                    "transportationMode",
                ],
            ),
        ];
        for (model, bytes, expected_rows) in fixtures {
            let state = state_from_fixture(model, bytes);
            let mut modes = ModesState::default();
            modes.apply_view(&ready(state));
            assert!(page_supported(Some(&state)), "{model:?}");
            assert!(!modes.scale(), "{model:?} is not drawn as the scale");
            let choices = ambient_mode_choices(model);
            assert!(!choices.is_empty(), "{model:?}");
            assert_eq!(
                choices
                    .iter()
                    .map(|mode| mode.code().to_string())
                    .collect::<Vec<_>>(),
                tile_values(&modes),
                "{model:?}"
            );
            assert_eq!(expected_tile_index(&state), modes.tiles().1, "{model:?}");
            let rows = modes.rows();
            assert_eq!(
                expected_rows,
                rows.iter().map(|row| row.id.as_str()).collect::<Vec<_>>(),
                "{model:?} publishes the catalog's confirmed sub-mode rows"
            );
            // Every row's shape is the catalog setting's own shape, so the page
            // does not invent a control the catalog cannot answer.
            for row in &rows {
                let setting_id: SettingId = row.id.parse().expect("a catalog setting id");
                let setting = catalog::setting(&state, &Readout::default(), setting_id)
                    .expect("the row exists only while the catalog publishes it");
                let expected_kind = match setting {
                    Setting::Select { .. } => RowKind::Select,
                    Setting::I32Range { .. } => RowKind::Range,
                    Setting::Toggle { .. } => RowKind::Toggle,
                    _ => panic!("{model:?}: row {} has an unsupported shape", row.id),
                };
                assert_eq!(expected_kind, row.kind, "{model:?}: {}", row.id);
            }
        }
    }

    /// The Vortex shares the legacy four-byte ambient block of the A3027/A3030 family: its page publishes the
    /// shared tile order with its own confirmed mode selected and its own noise-canceling sub-mode as a select row.
    /// Its virtual responder replays the legacy ordered workaround, so the test reads the confirmed page state in
    /// the model's own NoiseCanceling mode instead of driving the multi-frame write.
    #[tokio::test(start_paused = true)]
    async fn the_vortex_page_offers_its_confirmed_modes_and_sub_mode() {
        let (handle, view) =
            confirmed_session(VirtualA3031::with_ambient_mode(SoundMode::NoiseCanceling)).await;
        let state = view.last_confirmed.expect("the session confirms the state");
        let model = state.model;
        assert_eq!(ModelDriver::A3031, model);
        let mut modes = ModesState::default();
        modes.apply_view(&view);
        assert!(page_supported(Some(&state)), "{model:?} offers the page");
        assert!(!modes.scale(), "{model:?} is drawn as tiles, not the scale");
        let choices = ambient_mode_choices(model);
        assert_eq!(3, choices.len(), "{model:?} offers the three ambient modes");
        assert_eq!(
            choices
                .iter()
                .map(|mode| mode.code().to_string())
                .collect::<Vec<_>>(),
            tile_values(&modes),
            "{model:?} keeps the shared tile order"
        );
        assert_eq!(
            expected_tile_index(&state),
            modes.tiles().1,
            "{model:?} selects its confirmed mode"
        );
        assert_eq!(Some(SoundMode::NoiseCanceling), state.sound_mode);
        let rows = modes.rows();
        assert_eq!(1, rows.len(), "{model:?} offers its confirmed sub-mode row");
        assert_eq!("noiseCancelingMode", rows[0].id.as_str(), "{model:?}");
        let options = model.ambient_noise_canceling_modes();
        assert_eq!(
            options.len(),
            rows[0].options.row_count(),
            "{model:?} lists the registration's sub-modes"
        );
        let current = state
            .ambient_noise_canceling_mode()
            .expect("the confirmed sub-mode");
        assert_eq!(
            options.iter().position(|mode| *mode == current),
            usize::try_from(rows[0].index).ok(),
            "{model:?} selects its confirmed sub-mode"
        );
        handle.close().await.expect("close the virtual link");
    }

    /// The catalog translates a page row back into the model's typed command.
    ///
    /// The packed A3035 page draws a range row for the manual noise-canceling
    /// level and a toggle row for wind suppression; both edits must reach the
    /// device through the shared catalog and be confirmed by a fresh state.
    #[tokio::test(start_paused = true)]
    async fn a_managed_row_edit_is_the_catalog_command_and_the_device_confirms_it() {
        let (handle, view) = confirmed_session(VirtualA3035).await;
        let state = view.last_confirmed.expect("the session confirms the state");
        let mut modes = ModesState::default();
        modes.apply_view(&view);
        let rows = modes.rows();
        let range = rows
            .iter()
            .find(|row| row.id == "manualNoiseCanceling")
            .expect("the A3035 manual level row");
        assert_eq!(RowKind::Range, range.kind);
        let strengths = RememberedStrengths::from_state(&state);
        let command = catalog::command(
            &state,
            &Readout::default(),
            SettingId::ManualNoiseCanceling,
            &Value::I32(3),
            &strengths,
        )
        .expect("the catalog translates the row");
        let catalog::Command::Session(command) = command else {
            panic!("a managed row is a session command");
        };
        let pending = handle
            .dispatch_in_generation(command, view.generation)
            .expect("the managed write is admitted");
        let (result, _revision) = pending.wait_with_admission_and_revision().await;
        assert!(
            result.is_ok(),
            "a fresh snapshot confirms the range: {result:?}"
        );
        let confirmed = handle
            .confirmed_view()
            .await
            .expect("the session stays open");
        assert_eq!(
            Some(3),
            confirmed.last_confirmed.and_then(|state| {
                state.managed_sound_mode_value(ManagedSoundModeField::ManualNoiseCanceling)
            }),
            "the confirmed level moved to the requested value"
        );

        let toggle = rows
            .iter()
            .find(|row| row.id == "windNoiseSuppression")
            .expect("the A3035 wind row");
        assert_eq!(RowKind::Toggle, toggle.kind);
        let state = confirmed
            .last_confirmed
            .expect("the session confirms the state");
        let command = catalog::command(
            &state,
            &Readout::default(),
            SettingId::WindNoiseSuppression,
            &Value::Bool(!toggle.checked),
            &RememberedStrengths::from_state(&state),
        )
        .expect("the catalog translates the toggle");
        let catalog::Command::Session(command) = command else {
            panic!("a managed row is a session command");
        };
        let pending = handle
            .dispatch_in_generation(command, confirmed.generation)
            .expect("the managed write is admitted");
        let (result, _revision) = pending.wait_with_admission_and_revision().await;
        assert!(
            result.is_ok(),
            "a fresh snapshot confirms the toggle: {result:?}"
        );
        let after = handle
            .confirmed_view()
            .await
            .expect("the session stays open");
        assert_eq!(
            Some(u8::from(!toggle.checked)),
            after.last_confirmed.and_then(|state| {
                state.managed_sound_mode_value(ManagedSoundModeField::WindNoiseSuppression)
            }),
            "the confirmed wind flag moved to the requested value"
        );
        handle.close().await.expect("close the virtual link");
    }

    /// The D1202 real-time adaptive toggle is the page's only D1202 toggle row.
    #[tokio::test(start_paused = true)]
    async fn the_d1202_real_time_toggle_is_the_catalog_command() {
        // The family shares one state body between its two public codes; the
        // recorded service UUID selects the code.
        let mut target = target();
        target.service = Some(openscl4_models::D1202_SERVICE_ID);
        let handle =
            SessionRunner::start_with_policy(VirtualD1202, target, ReconnectPolicy::External);
        let view = confirmed_view(&handle).await;
        let state = view.last_confirmed.expect("the session confirms the state");
        let mut modes = ModesState::default();
        modes.apply_view(&view);
        let toggle = modes
            .rows()
            .into_iter()
            .find(|row| row.id == "realTimeAdaptiveNoiseCanceling")
            .expect("the D1202 real-time adaptive row");
        assert_eq!(RowKind::Toggle, toggle.kind);
        let command = catalog::command(
            &state,
            &Readout::default(),
            SettingId::RealTimeAdaptiveNoiseCanceling,
            &Value::Bool(!toggle.checked),
            &RememberedStrengths::from_state(&state),
        )
        .expect("the catalog translates the toggle");
        let catalog::Command::Session(command) = command else {
            panic!("the real-time adaptive toggle is a session command");
        };
        let pending = handle
            .dispatch_in_generation(command, view.generation)
            .expect("the managed write is admitted");
        let (result, _revision) = pending.wait_with_admission_and_revision().await;
        assert!(
            result.is_ok(),
            "a fresh snapshot confirms the toggle: {result:?}"
        );
        let after = handle
            .confirmed_view()
            .await
            .expect("the session stays open");
        assert_eq!(
            Some(u8::from(!toggle.checked)),
            after.last_confirmed.and_then(|state| state
                .managed_sound_mode_value(ManagedSoundModeField::RealTimeAdaptiveNoiseCanceling)),
            "the confirmed real-time adaptive flag moved to the requested value"
        );
        handle.close().await.expect("close the virtual link");
    }

    #[test]
    fn a_pending_tray_mode_is_not_confirmed_or_dropped_by_another_generation_reporting_the_same_key()
     {
        let initial = a3954_state();
        let mut modes = ModesState::default();
        modes.apply_view(&ready(initial));
        assert_eq!(
            Some("NoiseCanceling".to_owned()),
            modes.confirmed_mode_key()
        );
        let pending = tray_pending(SoundMode::Normal, (1, 1), 1, 1, 1, 1);
        modes.tray_pending = Some(pending.clone());
        // A later connection generation reports the requested mode. That snapshot is neither this request's
        // confirmation nor its failure; only the request's own typed completion settles it.
        let mut normal = a3954_state();
        normal.sound_mode = Some(SoundMode::Normal);
        let mut next = ready(normal);
        next.generation = 2;
        next.revision = 2;
        modes.apply_view(&next);
        assert_eq!(Some(pending.clone()), modes.tray_pending);
        assert_eq!(TrayPanelNotice::None, modes.tray_notice);
        assert_eq!(None, modes.tray_retry);
        assert_eq!(Some("Normal".to_owned()), modes.confirmed_mode_key());
        // The old generation's command fails after all: now the wait ends with its typed failure notice.
        assert_eq!(
            TrayCompletion::Failed,
            modes.finish_tray_command(
                &pending,
                &Err(CommandError::Unconfirmed(SessionError::Closed)),
                1,
            )
        );
        assert!(modes.tray_pending.is_none());
        assert_eq!(TrayPanelNotice::ModeUnconfirmed, modes.tray_notice);
        assert_eq!(
            Some("Normal"),
            modes.tray_retry.as_ref().and_then(ModeRequest::tray_key)
        );
    }

    #[test]
    fn a_snapshot_without_the_offered_pending_mode_keeps_the_tray_selection_until_its_own_failure()
    {
        let mut modes = ModesState::default();
        modes.apply_view(&ready(a3954_state()));
        assert!(modes.mode_offered("Normal"));
        let pending = tray_pending(SoundMode::Normal, (1, 1), 1, 1, 1, 1);
        modes.tray_pending = Some(pending.clone());

        // The same connection generation now reports a model/state without sound modes (the A3949 offers none).
        // That snapshot alone neither confirms nor fails the waiting command: the controls stay busy until its
        // own typed completion arrives.
        let mut without_modes = ready(a3949_state());
        without_modes.revision = 2;
        modes.apply_view(&without_modes);
        assert_eq!(Some(pending.clone()), modes.tray_pending);
        assert_eq!(TrayPanelNotice::None, modes.tray_notice);
        assert_eq!(None, modes.tray_retry);
        assert_eq!(
            TrayCompletion::Failed,
            modes.finish_tray_command(
                &pending,
                &Err(CommandError::Unconfirmed(SessionError::Closed)),
                2,
            )
        );
        assert!(modes.tray_pending.is_none());
        assert_eq!(TrayPanelNotice::ModeUnconfirmed, modes.tray_notice);
        assert_eq!(
            Some("Normal"),
            modes.tray_retry.as_ref().and_then(ModeRequest::tray_key)
        );
    }

    #[test]
    fn the_strength_memory_is_reset_by_a_new_connection_generation() {
        use openscl4_protocol::FrameDecoder;

        // A valid Normal state at its measured position 6 from the same captured A3954 state.
        let mut decoder = FrameDecoder::default();
        decoder.push(include_bytes!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../core/data/a3954-pilot-state.bin"
        )));
        let mut body = decoder
            .next_frame()
            .expect("the fixture frame decodes")
            .expect("a complete frame")
            .body
            .to_vec();
        a3954_state()
            .sound_mode_write(SoundModeSetting::NORMAL)
            .expect("the measured Normal write")
            .apply_to_state(&mut body)
            .expect("the A3954 state applies the sound mode");
        let normal = ModelDriver::A3954
            .decode_state(&body)
            .expect("the Normal state decodes");
        assert_eq!(Some(SoundModeSetting::NORMAL), normal.sound_mode_setting());

        let mut modes = ModesState::default();
        modes.apply_view(&ready(a3954_state())); // generation 1 confirms NoiseCanceling at 11 (strength 5)
        modes.apply_view(&ready(normal)); // the same generation confirms Normal at 6; the memory keeps 5 for NC
        let noise_canceling_command = |strengths: &RememberedStrengths| {
            let Ok(catalog::Command::Session(SessionCommand::SetSoundMode(setting))) =
                catalog::command(
                    &normal,
                    &Readout::default(),
                    SettingId::AmbientSoundMode,
                    &Value::String("NoiseCanceling".into()),
                    strengths,
                )
            else {
                panic!("the catalog selects the positioned sound mode");
            };
            setting
        };
        assert_eq!(
            SoundModeSetting {
                mode: SoundMode::NoiseCanceling,
                position: 11,
            },
            noise_canceling_command(&modes.strengths),
            "the same generation keeps the confirmed strength 5"
        );

        // A new connection generation resets the memory before it remembers its own confirmed state.
        let mut next = ready(normal);
        next.generation = 2;
        next.revision = 2;
        modes.apply_view(&next);
        assert_eq!(
            SoundModeSetting {
                mode: SoundMode::NoiseCanceling,
                position: 7,
            },
            noise_canceling_command(&modes.strengths),
            "the old generation's strength does not leak into a new connection"
        );
    }

    #[test]
    fn a_foreign_mode_snapshot_keeps_the_trays_pending_selection_until_its_own_snapshot() {
        let mut modes = ModesState::default();
        modes.apply_view(&ready(a3954_state()));
        modes.tray_pending = Some(tray_pending(SoundMode::Transparency, (1, 1), 1, 1, 1, 1));

        // A main-window write confirms Normal while the tray's Transparency selection is still waiting. Its snapshot
        // belongs to the other command and must not settle the tray's pending selection.
        let mut normal = a3954_state();
        normal.sound_mode = Some(SoundMode::Normal);
        let mut normal_view = ready(normal);
        normal_view.revision = 2;
        modes.apply_view(&normal_view);
        assert_eq!(
            Some("Transparency"),
            modes
                .tray_pending
                .as_ref()
                .map(|pending| pending.key.as_str())
        );
        assert_eq!(TrayPanelNotice::None, modes.tray_notice);
        assert_eq!(Some("Normal".to_owned()), modes.confirmed_mode_key());

        // The fresh snapshot that reports the requested Transparency mode is not by itself its confirmation.
        let mut transparency = a3954_state();
        transparency.sound_mode = Some(SoundMode::Transparency);
        let mut transparency_view = ready(transparency);
        transparency_view.revision = 3;
        modes.apply_view(&transparency_view);
        let pending = modes
            .tray_pending
            .clone()
            .expect("the snapshot alone leaves the pending selection waiting");
        assert_eq!(None, modes.tray_retry);
        // Its own typed completion confirms the selection.
        assert_eq!(
            TrayCompletion::Confirmed {
                state_applied: false
            },
            modes.finish_tray_command(
                &pending,
                &Ok(openscl4_session::CommandOutcome::Applied(transparency)),
                3,
            )
        );
        assert!(modes.tray_pending.is_none());
        assert_eq!(TrayPanelNotice::None, modes.tray_notice);
        assert_eq!(Some("Transparency".to_owned()), modes.confirmed_mode_key());
    }

    #[test]
    fn a_failed_tray_completion_settles_only_its_own_request_and_maps_the_tone() {
        use openscl4_session::{CommandError, SessionError};

        let mut modes = ModesState::default();
        let mut base = ready(a3954_state());
        base.generation = 2;
        modes.apply_view(&base);
        let old = tray_pending(SoundMode::Transparency, (1, 1), 2, 2, 1, 1);
        let current = tray_pending(SoundMode::Transparency, (1, 2), 2, 2, 2, 2);
        modes.tray_pending = Some(current.clone());

        // A completion of an older request leaves the newer pending selection and notice untouched.
        assert_eq!(
            TrayCompletion::Ignored,
            modes.finish_tray_command(
                &old,
                &Err(CommandError::Unconfirmed(SessionError::Closed)),
                2,
            )
        );
        assert!(modes.tray_pending.is_some());
        assert_eq!(TrayPanelNotice::None, modes.tray_notice);
        assert_eq!(None, modes.tray_retry);

        // A refusal before a frame and a write that may have been sent give different notices.
        assert_eq!(
            TrayCompletion::Failed,
            modes.finish_tray_command(&current, &Err(CommandError::QueueTimeout), 2)
        );
        assert!(modes.tray_pending.is_none());
        assert_eq!(
            Some("Transparency"),
            modes.tray_retry.as_ref().and_then(ModeRequest::tray_key)
        );
        assert_eq!(TrayPanelNotice::ModeRejected, modes.tray_notice);

        let next = tray_pending(SoundMode::Transparency, (1, 3), 2, 2, 3, 3);
        modes.tray_pending = Some(next.clone());
        assert_eq!(
            TrayCompletion::Failed,
            modes.finish_tray_command(
                &next,
                &Err(CommandError::Unconfirmed(SessionError::Closed)),
                2,
            )
        );
        assert!(modes.tray_pending.is_none());
        assert_eq!(TrayPanelNotice::ModeUnconfirmed, modes.tray_notice);
        assert_eq!(
            TrayPanelNotice::ModeRejected,
            tray_notice_for_tone(FailureTone::Refused)
        );
        assert_eq!(
            TrayPanelNotice::ModeUnconfirmed,
            tray_notice_for_tone(FailureTone::Unconfirmed)
        );
    }

    #[test]
    fn a_foreign_snapshot_reporting_the_tray_target_mode_does_not_settle_the_wait() {
        let mut modes = ModesState::default();
        modes.apply_view(&ready(a3954_state()));
        let pending = tray_pending(SoundMode::Normal, (1, 1), 1, 1, 7, 1);
        modes.tray_pending = Some(pending.clone());
        // The main window's command confirmed Normal first. That snapshot belongs to another command and must not
        // settle the tray's own waiting write.
        let mut normal_view = ready(mode_state(SoundMode::Normal));
        normal_view.revision = 2;
        modes.apply_view(&normal_view);
        assert_eq!(
            Some(pending.clone()),
            modes.tray_pending,
            "a foreign confirmation of the same mode does not settle the tray's pending selection"
        );
        assert_eq!(TrayPanelNotice::None, modes.tray_notice);
        assert_eq!(None, modes.tray_retry);

        // The tray command itself times out: only its own completion shows ModeUnconfirmed and remembers Retry.
        assert_eq!(
            TrayCompletion::Failed,
            modes.finish_tray_command(
                &pending,
                &Err(CommandError::Unconfirmed(SessionError::Timeout(
                    IoStage::Receive
                ))),
                2,
            )
        );
        assert!(modes.tray_pending.is_none());
        assert_eq!(TrayPanelNotice::ModeUnconfirmed, modes.tray_notice);
        assert_eq!(
            Some("Normal"),
            modes.tray_retry.as_ref().and_then(ModeRequest::tray_key)
        );
        assert!(modes.mode_offered("Normal"));
        assert_eq!(Some("Normal".to_owned()), modes.confirmed_mode_key());
        // The notice is not erased by another snapshot that still reports the same confirmed mode.
        let mut later = ready(mode_state(SoundMode::Normal));
        later.revision = 3;
        modes.apply_view(&later);
        assert_eq!(TrayPanelNotice::ModeUnconfirmed, modes.tray_notice);
        assert_eq!(
            Some("Normal"),
            modes.tray_retry.as_ref().and_then(ModeRequest::tray_key)
        );
    }

    #[test]
    fn a_late_completion_of_an_older_identical_request_does_not_clear_a_newer_pending() {
        let mut modes = ModesState::default();
        modes.apply_view(&ready(a3954_state()));
        // Same mode, key, stamp and generation as the later request; only the command/operation identity differs.
        let old = tray_pending(SoundMode::Normal, (1, 1), 1, 1, 1, 1);
        let new = tray_pending(SoundMode::Normal, (1, 1), 1, 1, 2, 2);
        modes.tray_pending = Some(new.clone());
        let old_success = Ok(CommandOutcome::Applied(mode_state(SoundMode::Normal)));
        assert_eq!(
            TrayCompletion::Ignored,
            modes.finish_tray_command(&old, &old_success, 2),
            "an older command's successful result must not settle the newer identical request"
        );
        assert_eq!(
            TrayCompletion::Ignored,
            modes.finish_tray_command(
                &old,
                &Err(CommandError::Unconfirmed(SessionError::Closed)),
                2,
            )
        );
        assert_eq!(Some(new.clone()), modes.tray_pending);
        assert_eq!(TrayPanelNotice::None, modes.tray_notice);
        assert_eq!(None, modes.tray_retry);
        assert_eq!(
            Some("NoiseCanceling".to_owned()),
            modes.confirmed_mode_key(),
            "the older outcome does not change the confirmed state of the newer request"
        );
        assert_eq!(
            TrayCompletion::Confirmed {
                state_applied: true
            },
            modes.finish_tray_command(
                &new,
                &Ok(CommandOutcome::Applied(mode_state(SoundMode::Normal))),
                2,
            )
        );
        assert!(modes.tray_pending.is_none());
        assert_eq!(Some("Normal".to_owned()), modes.confirmed_mode_key());
    }

    #[test]
    fn a_pending_hidden_airplane_mode_stays_busy_until_its_own_completion() {
        let mut modes = ModesState::default();
        modes.apply_view(&ready(a3954_state()));
        let pending = tray_pending(SoundMode::AirplaneMode, (1, 1), 1, 1, 4, 1);
        modes.tray_pending = Some(pending.clone());
        // The shared mode list does not offer AirplaneMode (the tray hides it), but that is not a lost
        // confirmation: the hidden pending selection stays busy until its own command ends.
        let mut normal_view = ready(mode_state(SoundMode::Normal));
        normal_view.revision = 2;
        modes.apply_view(&normal_view);
        assert_eq!(Some(pending.clone()), modes.tray_pending);
        assert_eq!(TrayPanelNotice::None, modes.tray_notice);
        assert_eq!(
            TrayCompletion::Confirmed {
                state_applied: false
            },
            modes.finish_tray_command(
                &pending,
                &Ok(CommandOutcome::Applied(mode_state(SoundMode::AirplaneMode))),
                2,
            )
        );
        assert!(modes.tray_pending.is_none());
        assert_eq!(TrayPanelNotice::None, modes.tray_notice);
    }

    #[test]
    fn a_result_of_another_target_epoch_generation_or_command_never_touches_the_current_pending() {
        let mut modes = ModesState::default();
        modes.apply_view(&ready(a3954_state()));
        let current = tray_pending(SoundMode::Normal, (7, 1), 1, 7, 10, 5);
        modes.tray_pending = Some(current.clone());
        let success = Ok(CommandOutcome::Applied(mode_state(SoundMode::Normal)));
        // Wrong command id, wrong local operation, wrong epoch, wrong request stamp and wrong generation.
        for stale in [
            tray_pending(SoundMode::Normal, (7, 1), 1, 7, 9, 5),
            tray_pending(SoundMode::Normal, (7, 1), 1, 7, 10, 4),
            tray_pending(SoundMode::Normal, (7, 1), 1, 6, 10, 5),
            tray_pending(SoundMode::Normal, (6, 1), 1, 7, 10, 5),
            tray_pending(SoundMode::Normal, (7, 1), 2, 7, 10, 5),
        ] {
            assert_eq!(
                TrayCompletion::Ignored,
                modes.finish_tray_command(&stale, &success, 2),
                "{stale:?}"
            );
            assert_eq!(Some(current.clone()), modes.tray_pending);
            assert_eq!(TrayPanelNotice::None, modes.tray_notice);
            assert_eq!(None, modes.tray_retry);
            assert_eq!(
                Some("NoiseCanceling".to_owned()),
                modes.confirmed_mode_key()
            );
        }

        // A new generation's snapshot neither completes nor drops the waiting selection. The old command's
        // own success settles it afterwards without overwriting the newer generation's confirmed snapshot.
        let mut next_generation = ready(a3954_state());
        next_generation.generation = 2;
        next_generation.revision = 3;
        modes.apply_view(&next_generation);
        assert_eq!(Some(current.clone()), modes.tray_pending);
        assert_eq!(TrayPanelNotice::None, modes.tray_notice);
        assert_eq!(None, modes.tray_retry);
        assert_eq!(
            TrayCompletion::Confirmed {
                state_applied: false
            },
            modes.finish_tray_command(&current, &success, 2)
        );
        assert!(modes.tray_pending.is_none());
        assert_eq!(TrayPanelNotice::None, modes.tray_notice);
        assert_eq!(None, modes.tray_retry);
        assert_eq!(
            Some("NoiseCanceling".to_owned()),
            modes.confirmed_mode_key(),
            "the older outcome never overwrites the newer generation's snapshot"
        );

        // A new target/epoch clears the old view; a result of the previous target's command stays ignored
        // even when the new session's command id restarts from one, and the new pending stays intact.
        modes.clear_tray();
        let mut new_target = ready(a3954_state());
        new_target.generation = 1;
        new_target.revision = 1;
        modes.apply_view(&new_target);
        let new_pending = tray_pending(SoundMode::Transparency, (8, 1), 1, 8, 1, 6);
        modes.tray_pending = Some(new_pending.clone());
        assert_eq!(
            TrayCompletion::Ignored,
            modes.finish_tray_command(&current, &success, 5)
        );
        assert_eq!(Some(new_pending.clone()), modes.tray_pending);
        assert_eq!(TrayPanelNotice::None, modes.tray_notice);
        assert_eq!(None, modes.tray_retry);
        assert_eq!(
            Some("NoiseCanceling".to_owned()),
            modes.confirmed_mode_key()
        );
    }

    /// S1.3 with the real session boundary: two consecutive identical-mode requests of one connection
    /// generation get distinct monotonic command ids. Only the newer request's own completion settles it.
    #[tokio::test(start_paused = true)]
    async fn a_late_result_of_the_previous_real_request_does_not_change_the_new_pending() {
        let handle = SessionRunner::start_with_policy(
            VirtualSoundcoreDevice,
            target(),
            ReconnectPolicy::External,
        );
        let r1 = confirmed_view(&handle).await;
        let initial = r1
            .last_confirmed
            .expect("the session confirms the initial state");
        let mut modes = ModesState::default();
        modes.apply_view(&r1);
        let command = catalog::command(
            &initial,
            &Readout::default(),
            SettingId::AmbientSoundMode,
            &Value::String("Normal".into()),
            &RememberedStrengths::from_state(&initial),
        )
        .expect("the catalog translates Normal");
        let catalog::Command::Session(command) = command else {
            panic!("the ambient mode is a session command");
        };
        let first = handle
            .dispatch_in_generation(command, r1.generation)
            .expect("the first Normal request is admitted");
        let first_id = first.id();
        let (first_result, first_revision) = first.wait_with_admission_and_revision().await;
        assert!(first_result.is_ok(), "{first_result:?}");
        let second = handle
            .dispatch_in_generation(command, r1.generation)
            .expect("the second Normal request is admitted");
        let second_id = second.id();
        assert!(
            second_id.0 > first_id.0,
            "the real session gives the two identical requests distinct command ids: {first_id:?} {second_id:?}"
        );
        let old = tray_pending(
            SoundMode::Normal,
            (1, r1.generation),
            r1.generation,
            1,
            first_id.0,
            1,
        );
        let new = tray_pending(
            SoundMode::Normal,
            (1, r1.generation),
            r1.generation,
            1,
            second_id.0,
            2,
        );
        modes.tray_pending = Some(new.clone());
        assert_eq!(
            TrayCompletion::Ignored,
            modes.finish_tray_command(&old, &first_result, first_revision),
            "the previous request's completed result is stale for the new pending request"
        );
        assert_eq!(Some(new.clone()), modes.tray_pending);
        assert_eq!(TrayPanelNotice::None, modes.tray_notice);
        assert_eq!(None, modes.tray_retry);
        assert_eq!(
            Some("NoiseCanceling".to_owned()),
            modes.confirmed_mode_key()
        );
        let (second_result, second_revision) = second.wait_with_admission_and_revision().await;
        assert!(second_result.is_ok(), "{second_result:?}");
        assert_eq!(
            TrayCompletion::Confirmed {
                state_applied: true
            },
            modes.finish_tray_command(&new, &second_result, second_revision)
        );
        assert!(modes.tray_pending.is_none());
        assert_eq!(TrayPanelNotice::None, modes.tray_notice);
        assert_eq!(Some("Normal".to_owned()), modes.confirmed_mode_key());
        handle.close().await.expect("close the virtual link");
    }

    /// A successful completion arriving before its snapshot applies the outcome's confirmed state and
    /// clears the pending selection; the matching snapshot arriving afterwards does not regress it.
    #[tokio::test(start_paused = true)]
    async fn a_confirmed_outcome_before_its_snapshot_settles_and_applies_the_confirmed_state() {
        let handle = SessionRunner::start_with_policy(
            VirtualSoundcoreDevice,
            target(),
            ReconnectPolicy::External,
        );
        let r1 = confirmed_view(&handle).await;
        let initial = r1
            .last_confirmed
            .expect("the session confirms the initial state");
        let mut modes = ModesState::default();
        modes.apply_view(&r1);
        let command = catalog::command(
            &initial,
            &Readout::default(),
            SettingId::AmbientSoundMode,
            &Value::String("Normal".into()),
            &RememberedStrengths::from_state(&initial),
        )
        .expect("the catalog translates Normal");
        let catalog::Command::Session(command) = command else {
            panic!("the ambient mode is a session command");
        };
        let dispatched = handle
            .dispatch_in_generation(command, r1.generation)
            .expect("the Normal request is admitted");
        let pending = tray_pending(
            SoundMode::Normal,
            (1, r1.generation),
            r1.generation,
            1,
            dispatched.id().0,
            1,
        );
        modes.tray_pending = Some(pending.clone());
        let (result, revision) = dispatched.wait_with_admission_and_revision().await;
        assert!(
            matches!(&result, Ok(CommandOutcome::Applied(state)) if state.sound_mode == Some(SoundMode::Normal))
        );
        assert!(revision > r1.revision);
        // The snapshot has not been delivered yet: the outcome alone settles and updates the shown state.
        assert_eq!(
            TrayCompletion::Confirmed {
                state_applied: true
            },
            modes.finish_tray_command(&pending, &result, revision)
        );
        assert!(modes.tray_pending.is_none());
        assert_eq!(TrayPanelNotice::None, modes.tray_notice);
        assert_eq!(None, modes.tray_retry);
        assert_eq!(Some("Normal".to_owned()), modes.confirmed_mode_key());
        assert_eq!(modes.view_revision, revision);
        assert!(modes.applied_outcome.is_some());
        let snapshot = Arc::clone(&handle.subscribe().borrow());
        assert_eq!(revision, snapshot.revision);
        modes.apply_view(&snapshot);
        assert_eq!(Some("Normal".to_owned()), modes.confirmed_mode_key());
        assert!(modes.tray_pending.is_none());
        assert_eq!(TrayPanelNotice::None, modes.tray_notice);
        assert!(modes.applied_outcome.is_none());
        handle.close().await.expect("close the virtual link");
    }

    /// The newer snapshot keeps display priority when the older successful outcome arrives after it, and
    /// when the snapshot reporting Normal was coalesced away entirely.
    #[tokio::test(start_paused = true)]
    async fn an_older_confirmed_outcome_after_a_newer_snapshot_clears_the_wait_without_overwriting_it()
     {
        let handle = SessionRunner::start_with_policy(
            VirtualSoundcoreDevice,
            target(),
            ReconnectPolicy::External,
        );
        let r1 = confirmed_view(&handle).await;
        let initial = r1
            .last_confirmed
            .expect("the session confirms the initial state");
        let mut modes = ModesState::default();
        modes.apply_view(&r1);
        let command_for = |key: &str| {
            let command = catalog::command(
                &initial,
                &Readout::default(),
                SettingId::AmbientSoundMode,
                &Value::String(key.to_owned().into()),
                &RememberedStrengths::from_state(&initial),
            )
            .unwrap_or_else(|error| panic!("the catalog translates {key}: {error:?}"));
            let catalog::Command::Session(command) = command else {
                panic!("the ambient mode is a session command");
            };
            command
        };
        let normal = handle
            .dispatch_in_generation(command_for("Normal"), r1.generation)
            .expect("the tray Normal request is admitted");
        let pending = tray_pending(
            SoundMode::Normal,
            (1, r1.generation),
            r1.generation,
            1,
            normal.id().0,
            1,
        );
        modes.tray_pending = Some(pending.clone());
        let (normal_result, normal_revision) = normal.wait_with_admission_and_revision().await;
        assert!(normal_result.is_ok(), "{normal_result:?}");

        // The main window changes to Transparency afterwards; the watcher only delivers this newer snapshot.
        let transparency = handle
            .dispatch_in_generation(command_for("Transparency"), r1.generation)
            .expect("the main-window Transparency request is admitted");
        let r3 = {
            let mut subscription = handle.subscribe();
            let snapshot = tokio::time::timeout(
                Duration::from_secs(3),
                subscription.wait_for(|view| {
                    view.last_confirmed.and_then(|state| state.sound_mode)
                        == Some(SoundMode::Transparency)
                }),
            )
            .await
            .expect("the session confirms Transparency in time")
            .expect("the session stays open");
            Arc::clone(&snapshot)
        };
        let (transparency_result, _) = transparency.wait_with_admission_and_revision().await;
        assert!(transparency_result.is_ok(), "{transparency_result:?}");
        assert!(r3.revision > normal_revision);
        modes.apply_view(&r3);
        assert_eq!(
            Some(pending.clone()),
            modes.tray_pending,
            "the newer snapshot alone does not settle the in-flight request"
        );
        assert_eq!(
            TrayCompletion::Confirmed {
                state_applied: false
            },
            modes.finish_tray_command(&pending, &normal_result, normal_revision)
        );
        assert!(modes.tray_pending.is_none());
        assert_eq!(TrayPanelNotice::None, modes.tray_notice);
        assert_eq!(None, modes.tray_retry);
        assert_eq!(Some("Transparency".to_owned()), modes.confirmed_mode_key());
        assert_eq!(modes.view_revision, r3.revision);
        // A snapshot older than the confirmed state never overwrites it.
        let r2 = {
            let mut state = (*r3).clone();
            state.revision = normal_revision;
            state.last_confirmed = Some(mode_state(SoundMode::Normal));
            state
        };
        modes.apply_view(&r2);
        assert_eq!(Some("Transparency".to_owned()), modes.confirmed_mode_key());
        assert_eq!(modes.view_revision, r3.revision);
        handle.close().await.expect("close the virtual link");
    }

    /// S1.1: the watcher coalesces the intermediate confirmation (R2) away and delivers only the newer Transparency
    /// snapshot (R3). The waiting Normal command settles on its own successful result, the newer snapshot retains
    /// display priority and the controls become available again without an error or a repeated write.
    #[tokio::test(start_paused = true)]
    async fn s1_1_a_missed_intermediate_revision_completes_the_waiting_mode_without_hiding_the_newer_snapshot()
     {
        use crate::app::tray::{
            TrayPanelAction, TrayPanelNotice, TrayPanelRequest, TrayPanelStamp,
        };

        let window = crate::pilot::test_fixtures::headless_window();
        let handle = SessionRunner::start_with_policy(
            VirtualSoundcoreDevice,
            target(),
            ReconnectPolicy::External,
        );
        let r1 = confirmed_view(&handle).await;
        let initial = r1
            .last_confirmed
            .expect("the session confirms the initial state");
        assert_eq!(Some(SoundMode::NoiseCanceling), initial.sound_mode);
        let session = SessionRef::new();
        session.set(handle.clone());
        let (sender, mut events) = tokio::sync::mpsc::unbounded_channel();
        let dispatch: Dispatch = Arc::new(move |event| {
            let _ = sender.send(event);
        });
        let modes = ModesBinding::new(
            session,
            tokio::runtime::Handle::current(),
            BannerBinding::new(),
            dispatch,
            TrayNoticeClock::default(),
        );
        modes.publish(&window, &r1);
        let request = TrayPanelRequest {
            action: TrayPanelAction::ChooseMode("Normal".into()),
            stamp: TrayPanelStamp::new(1, r1.generation),
            preset_revision: 0,
        };
        assert!(modes.choose_tray_mode(&window, request, 1));
        assert_eq!(Some("Normal".to_owned()), modes.tray_feedback().0);

        // The main window changes the device to Transparency (R3) while the tray's Normal write is in flight.
        let command = catalog::command(
            &initial,
            &Readout::default(),
            SettingId::AmbientSoundMode,
            &Value::String("Transparency".into()),
            &RememberedStrengths::from_state(&initial),
        )
        .expect("the catalog translates Transparency");
        let catalog::Command::Session(command) = command else {
            panic!("the ambient mode is a session command");
        };
        let main_pending = handle
            .dispatch_in_generation(command, r1.generation)
            .expect("the main-window write is admitted");
        let mut subscription = handle.subscribe();
        let r3 = {
            let snapshot = tokio::time::timeout(
                Duration::from_secs(3),
                subscription.wait_for(|view| {
                    view.last_confirmed.and_then(|state| state.sound_mode)
                        == Some(SoundMode::Transparency)
                }),
            )
            .await
            .expect("the session confirms Transparency in time")
            .expect("the session stays open");
            Arc::clone(&snapshot)
        };
        let (result, _revision) = main_pending.wait_with_admission_and_revision().await;
        assert!(
            result.is_ok(),
            "the main-window Transparency write is confirmed: {result:?}"
        );
        assert!(r3.revision > r1.revision);

        // The watcher only ever delivers R3; R2 (Normal) was coalesced away.
        modes.publish(&window, &r3);
        let event = tokio::time::timeout(Duration::from_secs(3), events.recv())
            .await
            .expect("the tray command reports its completion")
            .expect("the event channel stays open");
        assert!(matches!(event, Event::TrayModeFinished { .. }));
        let (pending, notice, _) = modes.tray_feedback();
        assert_eq!(
            None, pending,
            "the waiting Normal request settles on its own confirmed outcome"
        );
        assert_eq!(TrayPanelNotice::None, notice);
        assert_eq!(
            Some("Transparency".to_owned()),
            modes.lock().confirmed_mode_key(),
            "the newer Transparency snapshot keeps display priority over the older Normal outcome"
        );
        assert_eq!(None, modes.tray_retry_key());
        // Nothing is resent: the session stays Transparency at the same revision.
        for _ in 0..8 {
            tokio::task::yield_now().await;
        }
        let latest = handle.subscribe().borrow().clone();
        assert_eq!(r3.revision, latest.revision);
        assert_eq!(
            Some(SoundMode::Transparency),
            latest.last_confirmed.and_then(|state| state.sound_mode)
        );
        handle.close().await.expect("close the virtual link");
    }

    /// ST-01: the watcher coalesces R2 Ready Normal away and delivers the later Reconnecting R3 of the same
    /// generation before the command's own outcome arrives. The snapshot must not discard the pending wait or
    /// manufacture a ModeUnconfirmed; the later success settles it and keeps the newer confirmed snapshot.
    #[test]
    fn st01_a_reconnecting_snapshot_before_the_outcome_keeps_pending_and_the_success_clears_it() {
        let mut modes = ModesState::default();
        modes.apply_view(&ready(a3954_state()));
        let pending = tray_pending(SoundMode::Normal, (1, 1), 1, 1, 7, 1);
        modes.tray_pending = Some(pending.clone());
        // R2: the session publishes Ready Normal.
        let mut r2 = ready(mode_state(SoundMode::Normal));
        r2.revision = 2;
        modes.apply_view(&r2);
        assert_eq!(Some(pending.clone()), modes.tray_pending);
        // R3: the link leaves Ready in the same generation; the last confirmed state is Normal.
        let mut r3 = view(
            ConnectionState::Reconnecting {
                last_confirmed: mode_state(SoundMode::Normal),
                reason: SessionError::Closed,
            },
            Some(mode_state(SoundMode::Normal)),
        );
        r3.revision = 3;
        modes.apply_view(&r3);
        assert_eq!(
            Some(pending.clone()),
            modes.tray_pending,
            "a Reconnecting snapshot before the command's own outcome must not drop the waiting mode"
        );
        assert_eq!(
            TrayPanelNotice::None,
            modes.tray_notice,
            "no false unconfirmed notice before the command's typed completion"
        );
        assert_eq!(None, modes.tray_retry);
        assert_eq!(Some("Normal".to_owned()), modes.confirmed_mode_key());

        // The command actually confirmed before the snapshot was coalesced: its outcome settles the wait.
        assert_eq!(
            TrayCompletion::Confirmed {
                state_applied: false
            },
            modes.finish_tray_command(
                &pending,
                &Ok(CommandOutcome::Applied(mode_state(SoundMode::Normal))),
                2,
            )
        );
        assert!(modes.tray_pending.is_none());
        assert_eq!(TrayPanelNotice::None, modes.tray_notice);
        assert_eq!(None, modes.tray_retry);
        assert_eq!(Some("Normal".to_owned()), modes.confirmed_mode_key());
        assert_eq!(
            modes.view_revision, 3,
            "the newer R3 snapshot keeps its revision"
        );
    }

    /// ST-01 negative: the same ordering, but the command's own outcome is a failure. Only then is the
    /// unconfirmed notice and the Retry key shown, with the last confirmed state still displayed.
    #[test]
    fn st01_a_failure_after_the_reconnecting_snapshot_shows_unconfirmed_and_keeps_the_last_confirmed_state()
     {
        let mut modes = ModesState::default();
        modes.apply_view(&ready(a3954_state()));
        let pending = tray_pending(SoundMode::Normal, (1, 1), 1, 1, 8, 1);
        modes.tray_pending = Some(pending.clone());
        let mut r2 = ready(mode_state(SoundMode::Normal));
        r2.revision = 2;
        modes.apply_view(&r2);
        let mut r3 = view(
            ConnectionState::Reconnecting {
                last_confirmed: mode_state(SoundMode::Normal),
                reason: SessionError::Closed,
            },
            Some(mode_state(SoundMode::Normal)),
        );
        r3.revision = 3;
        modes.apply_view(&r3);
        assert_eq!(Some(pending.clone()), modes.tray_pending);
        assert_eq!(TrayPanelNotice::None, modes.tray_notice);
        assert_eq!(None, modes.tray_retry);
        assert_eq!(
            TrayCompletion::Failed,
            modes.finish_tray_command(
                &pending,
                &Err(CommandError::Unconfirmed(SessionError::Timeout(
                    IoStage::Receive
                ))),
                2,
            )
        );
        assert!(modes.tray_pending.is_none());
        assert_eq!(TrayPanelNotice::ModeUnconfirmed, modes.tray_notice);
        assert_eq!(
            Some("Normal"),
            modes.tray_retry.as_ref().and_then(ModeRequest::tray_key)
        );
        assert_eq!(Some("Normal".to_owned()), modes.confirmed_mode_key());
        assert_eq!(modes.view_revision, 3);
    }

    /// T7 availability rules: a hidden or unsupported mode cannot be retried; a generation change or an
    /// already confirmed target invalidates the request; retiring an unoffered tray tile clears its failure
    /// notice and retry key while the tray panel can no longer offer Retry.
    #[test]
    fn retry_availability_rejects_unoffered_modes_and_retires_a_hidden_tray_failure() {
        let mut modes = ModesState::default();
        modes.apply_view(&ready(a3954_state()));
        let normal = ModeRequest::SoundMode(SoundModeSetting {
            mode: SoundMode::Normal,
            position: 6,
        });
        assert_eq!(
            ModeRequestAvailability::Ready,
            modes.retry_availability(normal, 1)
        );
        let confirmed = a3954_state()
            .sound_mode_setting()
            .expect("the positioned fixture reports its setting");
        assert_eq!(
            ModeRequestAvailability::AlreadyConfirmed,
            modes.retry_availability(ModeRequest::SoundMode(confirmed), 1)
        );
        assert_eq!(
            ModeRequestAvailability::Unavailable,
            modes.retry_availability(ModeRequest::Ambient(SoundMode::AirplaneMode), 1),
            "the modular catalog does not offer Airplane Mode and Retry must not send it"
        );
        assert_eq!(
            ModeRequestAvailability::Unavailable,
            modes.request_availability(ModeRequest::NoiseCanceling(
                AmbientNoiseCancelingMode::Transport
            )),
            "a mode whose capability the confirmed model lacks is not retryable"
        );
        assert_eq!(
            ModeRequestAvailability::Unavailable,
            modes.retry_availability(normal, 2),
            "a Retry from another connection generation is unavailable"
        );

        modes.set_tray_notice(TrayPanelNotice::ModeUnconfirmed);
        modes.tray_retry = Some(ModeRequest::Ambient(SoundMode::AirplaneMode));
        assert_eq!(
            None,
            modes.retire_unoffered_tray_retry(|key| key == "AirplaneMode"),
            "an offered tile keeps its Retry"
        );
        assert_eq!(
            Some("AirplaneMode"),
            modes.tray_retry.as_ref().and_then(ModeRequest::tray_key)
        );
        assert_eq!(
            Some("AirplaneMode".to_owned()),
            modes.retire_unoffered_tray_retry(|_| false)
        );
        assert_eq!(None, modes.tray_retry);
        assert_eq!(TrayPanelNotice::None, modes.tray_notice);
    }

    /// Sub-mode availability asks the shared catalog settings, so a capability without a confirmed
    /// current sub-mode is unavailable instead of being rewritten into its own protocol table here.
    #[test]
    fn submode_retries_use_the_shared_catalog_and_require_the_confirmed_parent_and_value() {
        let mut modes = ModesState::default();
        let mut crafted = a3954_state();
        crafted.model = ModelDriver::A3931;
        crafted.sound_mode = Some(SoundMode::NoiseCanceling);
        assert!(
            crafted
                .model
                .capabilities()
                .ambient_noise_canceling_mode_write
        );
        assert_eq!(None, crafted.ambient_noise_canceling_mode());
        assert_eq!(None, crafted.ambient_transparency_mode());
        modes.apply_view(&ready(crafted));
        assert_eq!(
            ModeRequestAvailability::Unavailable,
            modes.request_availability(ModeRequest::NoiseCanceling(
                AmbientNoiseCancelingMode::Outdoor
            )),
            "the shared NoiseCancelingMode setting is absent without a confirmed current value"
        );
        assert_eq!(
            ModeRequestAvailability::Unavailable,
            modes.request_availability(ModeRequest::Transparency(
                openscl4_models::TransparencyMode::FullyTransparent
            )),
            "the shared TransparencyMode setting is absent without a confirmed current value"
        );
        let mut wrong_parent = crafted;
        wrong_parent.sound_mode = Some(SoundMode::Normal);
        modes.apply_view(&ready(wrong_parent));
        assert_eq!(
            ModeRequestAvailability::Unavailable,
            modes.request_availability(ModeRequest::NoiseCanceling(
                AmbientNoiseCancelingMode::Outdoor
            ))
        );
        assert_eq!(
            ModeRequestAvailability::Unavailable,
            modes.request_availability(ModeRequest::Transparency(
                openscl4_models::TransparencyMode::FullyTransparent
            ))
        );
    }
}

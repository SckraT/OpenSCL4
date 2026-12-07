//! The pilot's audio binding: the sound mode, the equalizer, equalizer profiles and quick presets.
//!
//! This binding is the only pilot path to the audio settings of the open session. It is deliberately separate
//! from [`super::connection`]: the connection binding publishes what the session confirms, while this one
//! submits the typed actions and publishes their typed results. The session remains the authority for
//! admission and confirmation. This binding never turns a requested value into a confirmed one: the current
//! mode and the confirmed curve come from the session snapshots, and the values a slider or a command asked
//! for are shown as pending until the session confirms them.
//!
//! Admission is bound to the connection generation the card shows. A device switch or a reconnection has its
//! own generation, and a command accepted for the previous generation is refused before a frame; a report of a
//! previous generation is displayed as its own typed result but cannot mark a preset applied on the new
//! connection. A recovering or lost session keeps the last confirmed snapshot on screen but accepts no write
//! until it has freshly synchronized. Once a live equalizer position is confirmed, the pending position is
//! dropped; a lost link drops it as well, because the session discards the deferred value.
//!
//! The device is the source of truth for what can be written: mode and equalizer availability come from
//! [`ModelDriver::capabilities`] and the confirmed [`DeviceState`], and an invalid custom curve is refused by
//! the session before a frame is sent. Equalizer profiles and quick presets live in the caller-owned
//! [`profiles::Library`] over [`ProfileStore`]; the tests pass a temporary directory.
//!
//! [`ModelDriver::capabilities`]: openscl4_session::ModelDriver::capabilities
//! [`ProfileStore`]: openscl4_profiles::ProfileStore

use std::{collections::BTreeMap, time::Duration};

use openscl4_models::{EQUALIZER_BANDS, EQUALIZER_MAX_GAIN, EQUALIZER_MIN_GAIN, EqualizerSetting};
use openscl4_session::{
    CommandError, CommandOutcome, ConnectionState, DeviceState, DispatchError, QuickPresetValues,
    SessionCommand, SessionError, SessionHandle, SessionView, SoundMode, SoundModeSetting,
};
use slint::{ComponentHandle, ModelRc, VecModel};

use crate::equalizer::Numbers;

use super::{
    Dispatch, Event,
    profiles::{self, Current, Library, LibraryError},
    ui::{
        PilotEq, PilotEqBand, PilotLibraryItem, PilotMode, PilotModeKind, PilotOutcome,
        PilotPresets, PilotProfiles, PilotWindow,
    },
};

/// How long after the last live equalizer position the card stops showing it as pending.
///
/// A readable model clears the pending position as soon as the confirmed curve matches. A value the state cannot
/// carry (an acknowledgement-only custom curve) has no completion the pilot can observe: `set_eq_live` returns no
/// handle and a session event is published only when the device state changes. This window covers the session's
/// send timeout (2 s), its equalizer write interval (80 ms), its reply timeout (1.5 s) and read-back interval
/// (100 ms), after which the card reconciles the shown position with the confirmed curve. It is a bounded
/// fallback, not an observation of the acknowledgement; the residual limitation is documented in the PR.
const PENDING_SETTLE: Duration = Duration::from_secs(4);

/// Which part of the card an action or its result belongs to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Area {
    Mode,
    Equalizer,
    Profiles,
    Presets,
}

impl Area {
    /// The position of the area in the per-area result table.
    const fn index(self) -> usize {
        match self {
            Self::Mode => 0,
            Self::Equalizer => 1,
            Self::Profiles => 2,
            Self::Presets => 3,
        }
    }
}

/// The typed end of one submitted action.
pub(super) enum End {
    /// The session accepted the command and returned its eventual outcome.
    // The outcome carries the confirmed snapshot every caller needs; a box keeps the event channel small.
    Outcome(Box<CommandOutcome>),
    /// The accepted command could not be confirmed.
    Command(CommandError),
}

/// One finished action, as the window needs it: the area that shows the result and, for a preset application,
/// the name the applied mark belongs to.
pub(super) struct Report {
    pub(super) area: Area,
    pub(super) name: Option<String>,
    /// The connection generation the action was accepted for.
    pub(super) generation: u64,
    /// The confirmed snapshot revision the session had when the command completed. A view newer than this one
    /// carries a fresher confirmed state than the snapshot the command's outcome carries.
    pub(super) revision: u64,
    pub(super) end: End,
}

/// The live equalizer position the card shows until the session confirms it.
#[derive(Clone, Copy)]
struct Pending {
    generation: u64,
    setting: EqualizerSetting,
}

/// One or more bands moved while a discrete operation was in flight.
///
/// Only the moved bands are kept: the operation in flight confirms its own fields first, and the curve it
/// leaves is the base these bands are applied to. Keeping a whole curve from before the operation would write
/// the pre-operation bands back over it. The set is bound to the generation it was moved on.
struct Deferred {
    generation: u64,
    bands: BTreeMap<usize, i16>,
}

/// The discrete operation the card is waiting for, so a late result of an older connection cannot unblock it.
#[derive(Clone, Copy, PartialEq, Eq)]
struct Operation {
    generation: u64,
    area: Area,
}

/// The last result of one area, as the card shows it.
#[derive(Clone, Default)]
struct Outcome {
    kind: PilotOutcome,
    code: String,
}

/// The failed result of an unavailable library, as both library areas show it.
fn library_failure(code: &str) -> Outcome {
    Outcome {
        kind: PilotOutcome::Failed,
        code: code.to_owned(),
    }
}

/// Publishes one result to both library areas, whose result fields have the same shape.
///
/// The per-view results stay per area ([`AudioBinding::publish_library`]): a save in one area must not replace
/// the other area's result. Only the startup failure is shared by both.
fn publish_library_result(outcome: &Outcome, profiles: &PilotProfiles, presets: &PilotPresets) {
    profiles.set_outcome(outcome.kind);
    profiles.set_outcome_code(outcome.code.clone().into());
    presets.set_outcome(outcome.kind);
    presets.set_outcome_code(outcome.code.clone().into());
}

/// The sound mode, equalizer, equalizer profile and quick preset actions of the open session.
pub(super) struct AudioBinding {
    /// The open session, while the lifecycle worker has one. Writes are disabled without it.
    handle: Option<SessionHandle>,
    /// The attempt the handle belongs to, so a report of a closed session is ignored.
    epoch: u64,
    /// The connection generation of the latest session snapshot shown by the card.
    generation: u64,
    /// Whether the session confirmed the selected profile for this connection.
    profile_ready: bool,
    /// Whether the shown connection is ready to accept writes.
    connection_ready: bool,
    /// The last confirmed device state, kept through a lost link.
    confirmed: Option<DeviceState>,
    /// The mode the session confirmed when it opened; restore returns to it.
    original: Option<SoundModeSetting>,
    /// The live position submitted and not yet confirmed.
    pending: Option<Pending>,
    /// The band moved while a discrete operation was in flight. The session orders slider writes after an
    /// accepted preset, so the band is applied once that operation ends instead of being sent while it runs or
    /// dropped.
    deferred: Option<Deferred>,
    /// The discrete operation in flight and the connection generation it belongs to.
    operation: Option<Operation>,
    /// The task that reconciles a pending position whose answer the state cannot carry.
    settle: Option<tokio::task::JoinHandle<()>>,
    /// The profile and preset library, saved through the caller-owned store.
    library: Library,
    /// Why the library is unavailable, if it is.
    library_code: String,
    /// The name of the preset the session last applied on the current connection.
    last_applied: Option<String>,
    /// The revision of the confirmed snapshot the card shows. A command's outcome is only allowed to replace it
    /// when no newer snapshot has arrived since the command was submitted.
    revision: u64,
    /// How the language writes the band values.
    numbers: Numbers,
    busy: bool,
    waiting: Option<tokio::task::JoinHandle<()>>,
    runtime: tokio::runtime::Handle,
    dispatch: Dispatch,
    outcomes: [Outcome; 4],
}

/// What the window needs before its first session: the profile store and the number format of its language.
pub(super) struct Setup {
    pub(super) library: profiles::Store,
    pub(super) numbers: Numbers,
}

impl AudioBinding {
    pub(super) fn new(runtime: tokio::runtime::Handle, dispatch: Dispatch, setup: Setup) -> Self {
        let Setup { library, numbers } = setup;
        let profiles::Store { library, error } = library;
        let library_code = error.map_or_else(String::new, |error| error.code());
        let mut outcomes: [Outcome; 4] = std::array::from_fn(|_| Outcome::default());
        if !library_code.is_empty() {
            // The library itself is unavailable (an unreadable store or a failed first-start import of the
            // 1.x data): its reason is the first result of both library areas, so the card names the cause
            // before the user can act on it.
            let failure = library_failure(&library_code);
            outcomes[Area::Profiles.index()] = failure.clone();
            outcomes[Area::Presets.index()] = failure;
        }
        Self {
            handle: None,
            epoch: 0,
            generation: 0,
            profile_ready: false,
            connection_ready: false,
            confirmed: None,
            original: None,
            pending: None,
            deferred: None,
            operation: None,
            settle: None,
            library,
            library_code,
            last_applied: None,
            revision: 0,
            numbers,
            busy: false,
            waiting: None,
            runtime,
            dispatch,
            outcomes,
        }
    }

    /// Publishes a library that is unavailable before the first session exists and whenever the card is
    /// cleared for a different one, so its cause is visible straight away. A healthy library publishes
    /// nothing here; the first confirmed view publishes it.
    pub(super) fn publish_library_startup(&self, window: &PilotWindow) {
        if self.library_code.is_empty() {
            return;
        }
        let failure = library_failure(&self.library_code);
        let profiles = window.global::<PilotProfiles>();
        profiles.set_available(false);
        let presets = window.global::<PilotPresets>();
        presets.set_available(false);
        publish_library_result(&failure, &profiles, &presets);
    }

    /// Takes the handle of the session the lifecycle worker just opened. The view that follows contains the
    /// confirmed state; attaching does not publish anything.
    pub(super) fn attach(&mut self, epoch: u64, handle: SessionHandle) {
        self.forget_session();
        self.handle = Some(handle);
        self.epoch = epoch;
    }

    /// Forgets the session before the worker closes it or a new one is opened. The next snapshot of a new
    /// session is the only thing that can make writes available again.
    pub(super) fn detach(&mut self, window: &PilotWindow) {
        self.forget_session();
        self.clear_published(window);
    }

    /// Drops the handle and the pending wait before the runtime stops. The session itself belongs to the
    /// lifecycle worker, which closes it first.
    pub(super) fn stop(&mut self) {
        self.forget_session();
    }

    /// Drops everything that belongs to one session: its handle, the state the card showed, and the tasks that
    /// watch it. The next session's first snapshot is the only thing that can make writes available again.
    fn forget_session(&mut self) {
        self.handle = None;
        self.generation = 0;
        self.profile_ready = false;
        self.connection_ready = false;
        self.confirmed = None;
        self.original = None;
        self.pending = None;
        self.deferred = None;
        self.operation = None;
        self.last_applied = None;
        self.revision = 0;
        self.busy = false;
        for task in [self.waiting.take(), self.settle.take()]
            .into_iter()
            .flatten()
        {
            task.abort();
        }
    }

    /// Clears the Slint globals of the previous session before the card shows a new one.
    fn clear_published(&self, window: &PilotWindow) {
        let mode = window.global::<PilotMode>();
        mode.set_available(false);
        mode.set_busy(false);
        mode.set_current(PilotModeKind::None);
        mode.set_original(PilotModeKind::None);
        mode.set_outcome(PilotOutcome::None);
        mode.set_outcome_code(String::new().into());
        let eq = window.global::<PilotEq>();
        eq.set_available(false);
        eq.set_bands_enabled(false);
        eq.set_busy(false);
        eq.set_pending(false);
        eq.set_bands(ModelRc::new(VecModel::from(Vec::new())));
        eq.set_confirmed(ModelRc::new(VecModel::from(Vec::new())));
        eq.set_outcome(PilotOutcome::None);
        eq.set_outcome_code(String::new().into());
        let profiles = window.global::<PilotProfiles>();
        profiles.set_items(ModelRc::new(VecModel::from(Vec::new())));
        profiles.set_available(false);
        profiles.set_busy(false);
        profiles.set_outcome(PilotOutcome::None);
        profiles.set_outcome_code(String::new().into());
        let presets = window.global::<PilotPresets>();
        presets.set_items(ModelRc::new(VecModel::from(Vec::new())));
        presets.set_available(false);
        presets.set_busy(false);
        presets.set_outcome(PilotOutcome::None);
        presets.set_outcome_code(String::new().into());
        presets.set_last_applied(String::new().into());
        // The library failure is not session state: a failed first-start import or an unreadable store stays
        // visible while a device is opened, so the reason is on the card before the first confirmed view.
        self.publish_library_startup(window);
    }

    /// Publishes the confirmed snapshot, the availability from the core and the saved library entries.
    pub(super) fn apply_view(
        &mut self,
        window: &PilotWindow,
        view: &SessionView,
        profile_ready: bool,
    ) {
        let generation_changed = self.generation != view.generation;
        self.generation = view.generation;
        self.revision = view.revision;
        self.profile_ready = profile_ready;
        self.connection_ready = matches!(view.connection, ConnectionState::Ready(_));
        self.confirmed = view.last_confirmed;
        if generation_changed || !self.connection_ready {
            self.last_applied = None;
        }
        if !self.connection_ready {
            // A lost or recovering link keeps the last confirmed snapshot and discards a deferred live position.
            self.pending = None;
            self.deferred = None;
        } else if let Some(pending) = self.pending
            && (pending.generation != self.generation || self.curve() == Some(pending.setting))
        {
            self.pending = None;
        }
        if self
            .deferred
            .as_ref()
            .is_some_and(|deferred| deferred.generation != self.generation)
        {
            // Waiting bands belong to the connection they were moved on; a new generation cannot inherit them.
            self.deferred = None;
        }
        if self.profile_ready
            && self.original.is_none()
            && let Some(mode) = self.confirmed.and_then(DeviceState::sound_mode_setting)
        {
            self.original = Some(mode);
        }
        self.publish_mode(window);
        self.publish_eq(window);
        self.publish_library(window);
    }

    /// Submits a measured mode position. Only the two positions the card offers are accepted.
    pub(super) fn choose(&mut self, window: &PilotWindow, choice: PilotModeKind) {
        let setting = match choice {
            PilotModeKind::Normal => SoundModeSetting::NORMAL,
            PilotModeKind::NoiseCanceling => SoundModeSetting::NOISE_CANCELING,
            _ => return,
        };
        self.submit(
            window,
            Area::Mode,
            None,
            SessionCommand::SetSoundMode(setting),
        );
    }

    /// Submits the confirmed mode the session opened with.
    pub(super) fn restore(&mut self, window: &PilotWindow) {
        let Some(original) = self.original else {
            return;
        };
        self.submit(
            window,
            Area::Mode,
            None,
            SessionCommand::SetSoundMode(original),
        );
    }

    /// Publishes one band position as the next live equalizer value. The session coalesces rapid positions and
    /// writes the newest one after its interval and after any accepted preset.
    ///
    /// A band moved while a preset or another discrete write is in flight waits for it: the session orders
    /// slider writes after an accepted preset, so only the moved bands are remembered and they are applied to
    /// the curve that operation confirms when it ends. Keeping a whole curve from before the operation would
    /// write the earlier bands back over the preset's own. Several bands moved during one operation are kept
    /// together, so the last position of each touched band wins.
    ///
    /// The value is submitted even when the card has disabled the sliders: admission belongs to the session and
    /// a model without a custom curve answer is refused by it before a frame, which the card shows as its
    /// typed result. A lost or recovering link is the one case this binding refuses on its own, because the
    /// session would not accept a value for the new generation anyway.
    pub(super) fn set_band(&mut self, window: &PilotWindow, index: i32, gain: i32) {
        let Ok(band) = usize::try_from(index) else {
            return;
        };
        let gain = i16::try_from(gain).unwrap_or_default();
        if self.busy {
            if let Some(operation) = self.operation {
                let deferred = self.deferred.get_or_insert_with(|| Deferred {
                    generation: operation.generation,
                    bands: BTreeMap::new(),
                });
                deferred.bands.insert(band, gain);
                // show the moved band while the operation runs, on top of the curve the card confirms
                self.publish_eq(window);
            }
            return;
        }
        if !self.write_ready() {
            return;
        }
        let Some(setting) = self.curve_with(&[(band, gain)]) else {
            return;
        };
        self.submit_live(window, setting);
    }

    /// Applies the moved bands to the curve the card shows: the pending position, the confirmed curve while a
    /// discrete operation runs, or the confirmed curve.
    fn curve_with(&self, bands: &[(usize, i16)]) -> Option<EqualizerSetting> {
        let mut setting = self.shown_curve()?;
        for (band, gain) in bands {
            let value = setting.volume_adjustments.get_mut(*band)?;
            *value = *gain;
        }
        setting.preset_id = profiles::CUSTOM_PRESET_ID;
        Some(setting)
    }

    /// Applies the bands that waited for the operation which just ended, on top of its confirmed curve.
    ///
    /// The bands are one live value, so untouched bands keep the operation's confirmed value and only the
    /// bands the user moved differ from it.
    fn submit_deferred(&mut self, window: &PilotWindow) {
        let Some(deferred) = self.deferred.take() else {
            return;
        };
        if deferred.generation != self.generation || !self.write_ready() {
            // Waiting bands belong to the connection they were moved on; a new generation starts from its own
            // freshly synchronized curve and never receives the old one.
            return;
        }
        let bands = deferred.bands.into_iter().collect::<Vec<_>>();
        let Some(setting) = self.curve_with(&bands) else {
            return;
        };
        self.submit_live(window, setting);
    }

    /// Submits one live position and remembers it as pending until the session confirms or settles it.
    ///
    /// The session checks the expected generation and publishes the value under its own submission order
    /// (`set_eq_live_in_generation`, the live counterpart of `dispatch_in_generation`), so the pilot never holds
    /// a watch borrow while the session might be writing the same channel. A value moved on a generation the
    /// card no longer shows is refused with the session's typed `NotReady` before any frame.
    fn submit_live(&mut self, window: &PilotWindow, setting: EqualizerSetting) {
        let Some(handle) = self.handle.as_ref() else {
            return;
        };
        match handle.set_eq_live_in_generation(setting, self.generation) {
            Ok(()) => {
                self.pending = Some(Pending {
                    generation: self.generation,
                    setting,
                });
                self.set_outcome(Area::Equalizer, Outcome::default());
                self.schedule_settle(setting);
            }
            Err(error) => self.set_outcome(
                Area::Equalizer,
                Outcome {
                    kind: PilotOutcome::Rejected,
                    // A refused expected generation is the stale card case; every other refusal keeps its
                    // dispatch variant.
                    code: match error {
                        DispatchError::NotReady => "DispatchError::StaleGeneration".to_string(),
                        error => format!("DispatchError::{error:?}"),
                    },
                },
            ),
        }
        self.publish_eq(window);
    }

    /// Schedules the reconciliation of a live position whose answer the confirmed state cannot carry.
    fn schedule_settle(&mut self, setting: EqualizerSetting) {
        if let Some(settle) = self.settle.take() {
            settle.abort();
        }
        let dispatch = self.dispatch.clone();
        let epoch = self.epoch;
        let generation = self.generation;
        self.settle = Some(self.runtime.spawn(async move {
            tokio::time::sleep(PENDING_SETTLE).await;
            dispatch(Event::EqSettled {
                epoch,
                generation,
                setting,
            });
        }));
    }

    /// Reconciles the shown curve with the confirmed one after the last live attempt finished.
    ///
    /// A readable value was already replaced by the matching confirmed curve when it arrived. A value the state
    /// cannot carry (an acknowledgement-only custom curve) never matches, so the card returns to what the device
    /// reports instead of showing a position forever.
    pub(super) fn apply_settled(
        &mut self,
        window: &PilotWindow,
        generation: u64,
        setting: EqualizerSetting,
    ) {
        if generation != self.generation
            || self.pending.map(|pending| pending.setting) != Some(setting)
        {
            return;
        }
        self.pending = None;
        self.publish_eq(window);
    }

    /// Writes the shown curve once as a discrete command, with its typed result.
    ///
    /// The shown curve becomes a user-defined curve: the card edits the bands, so the discrete write carries the
    /// custom preset marker even when the confirmed curve was a factory preset. A model whose registration has
    /// no custom preset answers with its typed refusal before a frame, which is what the A3949 scenario checks.
    pub(super) fn apply_curve(&mut self, window: &PilotWindow) {
        let Some(shown) = self.shown_curve() else {
            return;
        };
        let setting = EqualizerSetting {
            preset_id: profiles::CUSTOM_PRESET_ID,
            volume_adjustments: shown.volume_adjustments,
        };
        self.pending = None;
        self.deferred = None;
        self.submit(
            window,
            Area::Equalizer,
            None,
            SessionCommand::ApplyQuickPreset(QuickPresetValues {
                equalizer: Some(setting),
                ..QuickPresetValues::default()
            }),
        );
        self.publish_eq(window);
    }

    /// Saves the confirmed curve as an equalizer profile under the window's name.
    pub(super) fn save_profile(&mut self, window: &PilotWindow, name: &str) {
        let Some(state) = self.confirmed.as_ref() else {
            return;
        };
        let Some(curve) = self.curve() else {
            return;
        };
        match self
            .library
            .save_profile(state.model, name, &curve.volume_adjustments)
        {
            Ok(()) => self.set_outcome(
                Area::Profiles,
                Outcome {
                    kind: PilotOutcome::Saved,
                    code: String::new(),
                },
            ),
            Err(error) => self.fail_library(Area::Profiles, error),
        }
        self.publish_library(window);
    }

    /// Applies the saved equalizer profile with the window's name through the session.
    pub(super) fn apply_profile(&mut self, window: &PilotWindow, name: &str) {
        let Some(model) = self.confirmed.as_ref().map(|state| state.model) else {
            return;
        };
        let Some(values) = self.library.profile_values(model, name) else {
            return;
        };
        self.pending = None;
        self.deferred = None;
        self.submit(
            window,
            Area::Profiles,
            None,
            SessionCommand::ApplyQuickPreset(values),
        );
        self.publish_library(window);
    }

    /// Saves the confirmed sound mode and curve as a quick preset under the window's name.
    pub(super) fn save_preset(&mut self, window: &PilotWindow, name: &str) {
        let Some(model) = self.confirmed.as_ref().map(|state| state.model) else {
            return;
        };
        match self.library.save_preset(model, name, self.current()) {
            Ok(()) => self.set_outcome(
                Area::Presets,
                Outcome {
                    kind: PilotOutcome::Saved,
                    code: String::new(),
                },
            ),
            Err(error) => self.fail_library(Area::Presets, error),
        }
        self.publish_library(window);
    }

    /// Applies the saved quick preset with the window's name through the session.
    pub(super) fn apply_preset(&mut self, window: &PilotWindow, name: &str) {
        let Some(model) = self.confirmed.as_ref().map(|state| state.model) else {
            return;
        };
        let Some(values) = self.library.preset_values(model, name) else {
            return;
        };
        // A preset that writes the curve replaces the earlier unsent live position; one that does not keeps
        // it, as the session keeps the deferred curve.
        if values.equalizer.is_some() {
            self.pending = None;
        }
        self.submit(
            window,
            Area::Presets,
            Some(name.to_owned()),
            SessionCommand::ApplyQuickPreset(values),
        );
        self.publish_library(window);
    }

    /// Publishes the last operation result without changing the session's confirmed state.
    ///
    /// A result is only applied to the card when it belongs to the one operation the card is waiting for. A
    /// late result of another connection is shown as its own typed outcome, but it cannot unblock the operation
    /// of the current connection, change its confirmed snapshot or write its deferred band.
    pub(super) fn apply_report(&mut self, window: &PilotWindow, report: Report) {
        let (kind, code, confirmed) = describe(&report.end);
        let matches_operation = self.operation
            == Some(Operation {
                generation: report.generation,
                area: report.area,
            });
        if !matches_operation {
            // A result of another operation is not shown while the current connection waits for its own; it
            // would replace the pending result of the operation the card is actually waiting for.
            if self.operation.is_none() {
                self.set_outcome(report.area, Outcome { kind, code });
                self.publish(window);
            }
            return;
        }
        self.operation = None;
        self.busy = false;
        self.waiting = None;
        let current = report.generation == self.generation;
        if current {
            // The outcome carries the session's confirmed snapshot, which includes the fields the operation
            // just confirmed. A view newer than the snapshot the command completed on is fresher than that
            // outcome, so the outcome is not allowed to replace it; the waiting bands use the fresh view.
            if let Some(state) = confirmed
                && report.revision >= self.revision
            {
                self.confirmed = Some(state);
            }
            if self.connection_ready
                && report.area == Area::Presets
                && matches!(kind, PilotOutcome::Applied | PilotOutcome::Accepted)
            {
                self.last_applied = report.name;
            }
        } else {
            // A result of the connection the card no longer shows cannot carry a waiting band into the new one.
            self.deferred = None;
        }
        self.set_outcome(report.area, Outcome { kind, code });
        self.publish(window);
        if current {
            // The session orders slider writes after an accepted preset, including confirmation of its fields:
            // the band moved while it ran is applied now, on top of the fresh confirmed curve.
            self.submit_deferred(window);
        }
    }

    /// Submits one discrete command and watches it on the runtime.
    fn submit(
        &mut self,
        window: &PilotWindow,
        area: Area,
        name: Option<String>,
        command: SessionCommand,
    ) {
        if self.busy || !self.write_ready() {
            return;
        }
        let Some(handle) = self.handle.as_ref() else {
            return;
        };
        // The command completion publishes its confirmed view before the result is sent, so the session's
        // latest revision right after the wait is the revision the outcome's snapshot belongs to.
        let generation = self.generation;
        let pending = match handle.dispatch_in_generation(command, generation) {
            Ok(pending) => pending,
            Err(error) => {
                self.set_outcome(
                    area,
                    Outcome {
                        kind: PilotOutcome::Rejected,
                        code: format!("DispatchError::{error:?}"),
                    },
                );
                self.publish(window);
                // The refused operation never ran; a band that waited for it has nothing left to wait for.
                self.submit_deferred(window);
                return;
            }
        };
        self.busy = true;
        self.operation = Some(Operation { generation, area });
        self.set_outcome(
            area,
            Outcome {
                kind: PilotOutcome::Pending,
                code: String::new(),
            },
        );
        self.publish(window);
        let dispatch = self.dispatch.clone();
        let epoch = self.epoch;
        self.waiting = Some(self.runtime.spawn(async move {
            let (end, revision) = match pending.wait_with_revision().await {
                (Ok(outcome), revision) => (End::Outcome(Box::new(outcome)), revision),
                (Err(error), revision) => (End::Command(error), revision),
            };
            dispatch(Event::AudioFinished {
                epoch,
                report: Report {
                    area,
                    name,
                    generation,
                    revision,
                    end,
                },
            });
        }));
    }

    /// Publishes every audio global: after a busy transition all the controls of the card share the same
    /// state, so a slider cannot be dragged while a preset or a profile apply is in flight.
    fn publish(&self, window: &PilotWindow) {
        self.publish_mode(window);
        self.publish_eq(window);
        self.publish_library(window);
    }

    /// The last result of one area.
    fn outcome(&self, area: Area) -> &Outcome {
        &self.outcomes[area.index()]
    }

    /// Replaces the last result of one area.
    fn set_outcome(&mut self, area: Area, outcome: Outcome) {
        self.outcomes[area.index()] = outcome;
    }

    /// Publishes a library failure without changing the library.
    fn fail_library(&mut self, area: Area, error: LibraryError) {
        self.set_outcome(
            area,
            Outcome {
                kind: PilotOutcome::Failed,
                code: error.code(),
            },
        );
    }

    /// Publishes the confirmed mode and availability, and remembers the mode to restore.
    fn publish_mode(&self, window: &PilotWindow) {
        let global = window.global::<PilotMode>();
        let mode = self.confirmed.and_then(DeviceState::sound_mode_setting);
        global.set_current(mode.map_or(PilotModeKind::None, |mode| kind(mode.mode)));
        global.set_original(
            self.original
                .map_or(PilotModeKind::None, |mode| kind(mode.mode)),
        );
        global.set_available(self.mode_available());
        global.set_busy(self.busy);
        global.set_outcome(self.outcome(Area::Mode).kind);
        global.set_outcome_code(self.outcome(Area::Mode).code.clone().into());
    }

    /// Publishes the confirmed curve, the shown (possibly pending) curve and availability.
    fn publish_eq(&self, window: &PilotWindow) {
        let global = window.global::<PilotEq>();
        let confirmed = self.curve();
        let shown = self.shown_curve();
        let bands = shown.map_or_else(Vec::new, |curve| {
            curve
                .volume_adjustments
                .iter()
                .enumerate()
                .map(|(index, gain)| band(index, *gain, self.numbers))
                .collect::<Vec<_>>()
        });
        let confirmed = confirmed.map_or_else(Vec::new, |curve| {
            curve
                .volume_adjustments
                .iter()
                .map(|gain| i32::from(*gain))
                .collect::<Vec<_>>()
        });
        global.set_bands(ModelRc::new(VecModel::from(bands)));
        global.set_confirmed(ModelRc::new(VecModel::from(confirmed)));
        global.set_pending(self.pending.is_some());
        global.set_available(self.eq_available());
        // The band controls stay usable while a preset or a profile apply runs: their moves wait for it
        // instead of being refused, so the card only disables them when the equalizer itself is unavailable.
        global.set_bands_enabled(self.eq_available());
        global.set_busy(self.busy);
        global.set_minimum(i32::from(EQUALIZER_MIN_GAIN));
        global.set_maximum(i32::from(EQUALIZER_MAX_GAIN));
        global.set_outcome(self.outcome(Area::Equalizer).kind);
        global.set_outcome_code(self.outcome(Area::Equalizer).code.clone().into());
    }

    /// Publishes the saved profiles and presets of the confirmed model, with the applied and matching marks.
    fn publish_library(&self, window: &PilotWindow) {
        let Some(state) = self.confirmed.as_ref() else {
            return;
        };
        let current = self.current();
        let profiles = window.global::<PilotProfiles>();
        profiles.set_items(ModelRc::new(VecModel::from(
            self.library
                .profiles(state.model)
                .into_iter()
                .map(|profile| PilotLibraryItem {
                    name: profile.key.name.clone().into(),
                    applied: false,
                    matches: false,
                })
                .collect::<Vec<_>>(),
        )));
        let presets = window.global::<PilotPresets>();
        presets.set_items(ModelRc::new(VecModel::from(
            self.library
                .presets(state.model)
                .into_iter()
                .map(|preset| PilotLibraryItem {
                    name: preset.key.name.clone().into(),
                    applied: self.last_applied.as_deref() == Some(preset.key.name.as_str()),
                    matches: self
                        .library
                        .preset_matches(state.model, &preset.key.name, current),
                })
                .collect::<Vec<_>>(),
        )));
        presets.set_last_applied(self.last_applied.clone().unwrap_or_default().into());
        let library_ready = self.handle.is_some() && self.library_code.is_empty();
        let writable = self.write_ready();
        let profiles_outcome = self.outcome(Area::Profiles);
        profiles.set_available(library_ready && writable);
        profiles.set_busy(self.busy);
        profiles.set_outcome(profiles_outcome.kind);
        profiles.set_outcome_code(profiles_outcome.code.clone().into());
        let presets_outcome = self.outcome(Area::Presets);
        presets.set_available(library_ready && writable && self.mode_or_eq_available());
        presets.set_busy(self.busy);
        presets.set_outcome(presets_outcome.kind);
        presets.set_outcome_code(presets_outcome.code.clone().into());
    }

    /// The confirmed curve the card shows: the first channel the session reports.
    fn curve(&self) -> Option<EqualizerSetting> {
        let state = self.confirmed.as_ref()?;
        state.equalizer.or(state.equalizer_left)
    }

    /// The curve the sliders show: the pending position, the confirmed curve with the bands moved while a
    /// discrete operation runs, otherwise the confirmed curve.
    fn shown_curve(&self) -> Option<EqualizerSetting> {
        if let Some(pending) = self.pending {
            return Some(pending.setting);
        }
        if self.busy
            && let Some(deferred) = self.deferred.as_ref()
        {
            let mut setting = self.curve().unwrap_or(EqualizerSetting {
                preset_id: profiles::CUSTOM_PRESET_ID,
                volume_adjustments: [0; EQUALIZER_BANDS],
            });
            for (band, gain) in &deferred.bands {
                if let Some(value) = setting.volume_adjustments.get_mut(*band) {
                    *value = *gain;
                }
            }
            setting.preset_id = profiles::CUSTOM_PRESET_ID;
            return Some(setting);
        }
        self.curve().or_else(|| {
            self.confirmed.as_ref().map(|_| EqualizerSetting {
                preset_id: profiles::CUSTOM_PRESET_ID,
                volume_adjustments: [0; EQUALIZER_BANDS],
            })
        })
    }

    /// The confirmed mode and curve, as a new profile or preset saves them.
    fn current(&self) -> Current {
        Current {
            sound_mode: self.confirmed.and_then(DeviceState::sound_mode_setting),
            equalizer: self.curve(),
        }
    }

    /// Whether the shown connection has freshly synchronized and accepts writes at all.
    ///
    /// The per-setting admission is the session's: a model without a positioned mode or a custom curve
    /// answer gets its typed refusal from the session before a frame, and the card shows that refusal. Only a
    /// connection that is not ready, a session that is not there or a profile that has not been confirmed yet
    /// is refused here.
    fn write_ready(&self) -> bool {
        self.profile_ready && self.connection_ready && self.handle.is_some()
    }

    /// Whether the confirmed model admits a positioned sound-mode write.
    fn mode_available(&self) -> bool {
        self.profile_ready
            && self.connection_ready
            && self.handle.is_some()
            && self
                .confirmed
                .as_ref()
                .is_some_and(|state| state.model.capabilities().positioned_sound_mode_write)
    }

    /// Whether the confirmed model admits an equalizer write.
    ///
    /// Both the model capability and the state admission come from the core. Whether a custom curve is
    /// admitted for the model is the session's own validation: the pilot does not gate the card on its own
    /// hard-coded custom marker, so a model the core refuses shows the session's typed refusal instead of a
    /// control disabled by a rule the pilot invented.
    fn eq_available(&self) -> bool {
        self.profile_ready
            && self.connection_ready
            && self.handle.is_some()
            && self.confirmed.as_ref().is_some_and(|state| {
                state.model.capabilities().equalizer_write && state.equalizer_write_available()
            })
    }

    /// Whether the confirmed model has any audio setting the card can write.
    fn mode_or_eq_available(&self) -> bool {
        self.mode_available() || self.eq_available()
    }
}

/// The typed outcome the card shows, its stable variant and, when the session confirmed a command, the fresh
/// confirmed snapshot that command returned.
fn describe(end: &End) -> (PilotOutcome, String, Option<DeviceState>) {
    match end {
        End::Outcome(outcome) => match outcome.as_ref() {
            CommandOutcome::Applied(state) => {
                (PilotOutcome::Applied, "Applied".to_string(), Some(*state))
            }
            CommandOutcome::AlreadyInState(state) => (
                PilotOutcome::AlreadyInState,
                "AlreadyInState".to_string(),
                Some(*state),
            ),
            CommandOutcome::Accepted(state) => {
                (PilotOutcome::Accepted, "Accepted".to_string(), Some(*state))
            }
            other => (PilotOutcome::Failed, format!("Outcome({other:?})"), None),
        },
        End::Command(CommandError::Disconnected) => (
            PilotOutcome::Disconnected,
            "CommandError::Disconnected".to_string(),
            None,
        ),
        End::Command(CommandError::Unconfirmed(SessionError::Timeout(stage))) => (
            PilotOutcome::TimedOut,
            format!("CommandError::Unconfirmed(Timeout({stage:?}))"),
            None,
        ),
        End::Command(CommandError::Unconfirmed(error)) => (
            PilotOutcome::Unconfirmed,
            format!("CommandError::Unconfirmed({error:?})"),
            None,
        ),
        End::Command(CommandError::ReadTimeout(error)) => (
            PilotOutcome::TimedOut,
            format!("CommandError::ReadTimeout({error:?})"),
            None,
        ),
        End::Command(error) => (
            PilotOutcome::Failed,
            format!("CommandError::{error:?}"),
            None,
        ),
    }
}

/// The card's name for a confirmed sound mode. The airplane position is not a selectable mode here.
fn kind(mode: SoundMode) -> PilotModeKind {
    match mode {
        SoundMode::Normal => PilotModeKind::Normal,
        SoundMode::Transparency => PilotModeKind::Transparency,
        SoundMode::NoiseCanceling => PilotModeKind::NoiseCanceling,
        SoundMode::AirplaneMode => PilotModeKind::None,
    }
}

/// One band as the sliders show it: its position, its value in tenths of a decibel, and the number as the
/// window's language writes it. The unit is translated by the window.
fn band(index: usize, gain: i16, numbers: Numbers) -> PilotEqBand {
    let index = i32::try_from(index).unwrap_or_default();
    PilotEqBand {
        index,
        gain: i32::from(gain),
        text: numbers.signed(gain, 1).into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_band_text_follows_the_window_language() {
        let english = Numbers::default();
        let russian = Numbers { comma: true };
        assert_eq!(band(0, 60, english).text, "+6.0");
        assert_eq!(band(0, 60, russian).text, "+6,0");
        assert_eq!(band(1, -120, english).text, "\u{2212}12.0");
        assert_eq!(band(1, -5, russian).text, "\u{2212}0,5");
        assert_eq!(band(2, 0, russian).text, "0,0");
    }

    #[test]
    fn a_band_keeps_its_position_and_value() {
        let band = band(7, 134, Numbers::default());
        assert_eq!(band.index, 7);
        assert_eq!(band.gain, 134);
    }
}

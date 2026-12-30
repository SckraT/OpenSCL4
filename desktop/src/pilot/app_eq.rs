//! The existing Equalizer page (`desktop/ui/pages/equalizer.slint`) on the modular session.
//!
//! The page is published only from the session's confirmed `DeviceState`: the curve, the visible band frequencies,
//! the chart, the range and the availability come from the confirmed snapshot together with the core's own model
//! rule and gain constants. A requested gain is never written into the page as a confirmed value. The band write is
//! the session's live equalizer value ([`SessionHandle::set_eq_live_in_generation`]): the shown curve keeps the
//! accepted position as pending until a fresh confirmed snapshot reports it. A typed admission refusal before any
//! frame is shown by the page's localized result: the model does not support equalizer writes, the confirmed state
//! does not admit one, the shown connection is not ready, or the core refuses the requested curve (the A3949's
//! custom-curve refusal is the measured case).
//!
//! A value the session accepted is **not** a confirmed write: it is only queued. When the session's state cannot
//! report the requested curve (an acknowledgement-only model), no confirmed snapshot ever matches it, and the bounded
//! settle window does not turn the request into a confirmation either. The page then reports the write as
//! unconfirmed and keeps the last confirmed snapshot in the bands, the chart and the curve, instead of implying that
//! the device kept its previous value.
//!
//! The typed refusal also uses the window's existing error banner, whose Retry re-submits the refused equalizer
//! value. The banner belongs to one command identity ([`BannerBinding`]): a sound-mode failure keeps its own request,
//! the equalizer's result cannot replace it and the other way round, and a result of a connection the window no
//! longer shows is ignored. A successful submission of a newer equalizer value resolves only an equalizer banner of
//! the same area; it confirms nothing.
//!
//! The saved equalizer profiles and the saved preset library are owned by [`super::app_library::LibraryBinding`]: it
//! publishes `AppState.eq-profiles`, `AppState.eq-name` and `AppState.has-saved-profiles` from the store, and this
//! module's publication only owns the confirmed curve, the pending position, the factory preset chips and the
//! equalizer command result.
//!
//! The device's own factory presets are the modular core's tables (`A3949_PRESETS` and the legacy tables the CLI
//! contract exposes). A chip sends [`SessionCommand::ApplyQuickPreset`] with the preset's own curve, the same typed
//! command the saved-preset library uses, so the session's ordering with a pending live equalizer value and its
//! read-back confirmation stay the ones the core contract defines; the chip never writes a custom curve with the
//! preset's name. The page shows the chip of the confirmed preset id only, and a lost link keeps the last confirmed
//! selection on screen. A model whose legacy registration has no custom preset (the A3949) shows its curve read-only
//! with the page's own words: the core refuses a custom curve of that model before any frame, and the page must not
//! offer an editor that cannot reach the device.

use std::{
    collections::BTreeMap,
    sync::{
        Arc, Mutex, MutexGuard,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

use openscl4_models::{DeviceState, EqualizerSetting, ModelDriver};
use openscl4_session::{
    ConnectionState, DispatchError, QuickPresetValues, SessionCommand, SessionView,
};
use openscq30_lib::client::equalizer::{
    FactoryPreset, equalizer_page_read_only, factory_preset_label, factory_presets,
};
use slint::{ComponentHandle, ModelRc, VecModel};

use super::{
    app_session::SessionRef,
    banner::{BannerBinding, CommandToken, RetryAction, tone_of_dispatch_error},
};
use crate::{
    Actions, AppState, AppWindow, EqOutcome, ModeOption,
    equalizer::{self, Numbers},
};

/// How long after the last accepted live value the page stops showing it as pending.
///
/// A readable model clears the pending position as soon as a fresh confirmed snapshot reports the written curve. A
/// model whose state cannot carry the curve (an acknowledgement-only custom curve) has no completion the pilot can
/// observe, so this window covers the session's send timeout (2 s), its equalizer write interval (80 ms), its reply
/// timeout (1.5 s) and read-back interval (100 ms) before the page reports the write as unconfirmed. It is a bounded
/// fallback, not an observation of the acknowledgement: when it expires the page keeps the last confirmed curve and
/// says that the request was not confirmed.
const PENDING_SETTLE: Duration = Duration::from_secs(4);

/// Submits one factory preset through the session's typed preset command.
///
/// This is the same `ApplyQuickPreset` command the saved-preset library and the CLI's
/// `presetEqualizerProfile` setting use, so the session's ordering with a pending live equalizer value and its
/// read-back confirmation are the core contract's, not a second write path of this page.
fn dispatch_factory_preset(
    handle: &openscl4_session::SessionHandle,
    generation: u64,
    setting: EqualizerSetting,
) -> Result<openscl4_session::PendingCommand, DispatchError> {
    handle.dispatch_in_generation(
        SessionCommand::ApplyQuickPreset(QuickPresetValues {
            equalizer: Some(setting),
            ..QuickPresetValues::default()
        }),
        generation,
    )
}

/// A live equalizer position shown until the session confirms it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Pending {
    generation: u64,
    setting: EqualizerSetting,
}

/// The equalizer state of the shown session snapshot; no session handle, so the page logic is testable without a
/// window or a transport.
pub(super) struct EqState {
    generation: u64,
    connected: bool,
    confirmed: Option<DeviceState>,
    pending: Option<Pending>,
    /// A library write with an equalizer is already admitted; retain only positions changed after it.
    library_generation: Option<u64>,
    deferred_bands: BTreeMap<usize, i16>,
    outcome: EqOutcome,
    settle: Option<tokio::task::JoinHandle<()>>,
    /// Whether the page lists every factory preset instead of the first few.
    presets_expanded: bool,
}

impl EqState {
    fn new() -> Self {
        Self {
            generation: 0,
            connected: false,
            confirmed: None,
            pending: None,
            library_generation: None,
            deferred_bands: BTreeMap::new(),
            outcome: EqOutcome::None,
            settle: None,
            presets_expanded: false,
        }
    }

    /// Takes the confirmed values of a new session snapshot.
    ///
    /// A lost or recovering link drops the pending position but keeps the last confirmed curve; a fresh confirmed
    /// curve that reports the pending position clears it, so the page returns to the device's own snapshot. An
    /// unconfirmed notice belongs to the connection whose write it describes, so a new generation clears it.
    fn apply_view(&mut self, view: &SessionView) {
        let new_generation = view.generation != self.generation;
        self.generation = view.generation;
        self.connected = matches!(view.connection, ConnectionState::Ready(_));
        self.confirmed = view.last_confirmed;
        if new_generation || !self.connected {
            self.library_generation = None;
            self.deferred_bands.clear();
        }
        if new_generation {
            self.outcome = EqOutcome::None;
        }
        if !self.connected {
            self.pending = None;
            self.abort_settle();
        } else if let Some(pending) = self.pending
            && (pending.generation != self.generation
                || self.confirmed_curve().is_some_and(|curve| {
                    curve.volume_adjustments == pending.setting.volume_adjustments
                }))
        {
            // A fresh confirmed snapshot that reports the accepted curve is the confirmation; it clears both the
            // pending position and any earlier refusal notice of the same page.
            if pending.generation == self.generation {
                self.outcome = EqOutcome::None;
            }
            self.pending = None;
            self.abort_settle();
        }
    }

    fn abort_settle(&mut self) {
        if let Some(settle) = self.settle.take() {
            settle.abort();
        }
    }

    /// The confirmed curve the session reports: the first channel of the measured state.
    fn confirmed_curve(&self) -> Option<EqualizerSetting> {
        let state = self.confirmed.as_ref()?;
        state.equalizer.or(state.equalizer_left)
    }

    /// The confirmed curve as the page shows it: the confirmed curve, marked as the user's own edit.
    ///
    /// A pending live value never enters this curve: the page's bands, chart and curve are the confirmed state only.
    fn shown_curve(&self) -> Option<EqualizerSetting> {
        let mut curve = self.confirmed_curve()?;
        curve.preset_id = equalizer::CUSTOM_PRESET_ID;
        Some(curve)
    }

    /// The accepted live position the confirmed state has not reported yet, shown separately from the confirmed
    /// curve until a fresh snapshot reports it or the settle deadline drops it.
    fn pending_curve(&self) -> Option<EqualizerSetting> {
        if !self.deferred_bands.is_empty() {
            let mut curve = self.shown_curve()?;
            for (&band, &gain) in &self.deferred_bands {
                *curve.volume_adjustments.get_mut(band)? = gain;
            }
            return Some(curve);
        }
        self.pending.map(|pending| pending.setting)
    }

    /// The next live curve with one band moved.
    ///
    /// While an accepted position awaits confirmation, a further step starts from that position, so rapid keyboard
    /// steps accumulate instead of each one replacing the last with the same target. The result is still only a
    /// request: it is published as pending and never as the confirmed curve.
    fn curve_with(&self, band: usize, gain: i16) -> Option<EqualizerSetting> {
        let mut curve = self.pending_curve().or_else(|| self.shown_curve())?;
        *curve.volume_adjustments.get_mut(band)? = gain;
        curve.preset_id = equalizer::CUSTOM_PRESET_ID;
        Some(curve)
    }

    fn model(&self) -> Option<ModelDriver> {
        self.confirmed.as_ref().map(|state| state.model)
    }

    fn one_earbud(&self) -> bool {
        self.confirmed
            .as_ref()
            .and_then(|state| state.tws_connected)
            == Some(false)
    }

    /// Whether the confirmed curve can be shown: the device reports one, the model has a measured visible band
    /// layout and both earbuds are connected.
    ///
    /// This is the modular form of the shared one-earbud equalizer rule (`lib/src/client/availability.rs`); the
    /// library helper reads the legacy settings snapshot, which the modular session does not carry, so the same rule
    /// is applied to the state's own `tws_connected` flag instead of a client-side list.
    fn available(&self) -> bool {
        self.confirmed_curve().is_some()
            && self.model().and_then(equalizer::core_equalizer).is_some()
            && !self.one_earbud()
    }

    /// Whether the page shows the curve read-only: the confirmed state does not admit an equalizer write, or the model
    /// registers no custom preset (the A3949), where only the factory table can reach the device. The rule is the
    /// shared [`equalizer_page_read_only`], so the page and the CLI contract cannot drift from the core's write rule.
    fn read_only(&self) -> bool {
        self.confirmed
            .is_some_and(|state| equalizer_page_read_only(&state))
    }

    /// The factory preset the confirmed curve reports, when the model has a factory table and the curve names one.
    fn confirmed_preset(&self) -> Option<FactoryPreset> {
        let state = self.confirmed.as_ref()?;
        let preset_id = state.equalizer.or(state.equalizer_left)?.preset_id;
        factory_presets(state.model)
            .into_iter()
            .find(|preset| preset.setting.preset_id == preset_id)
    }

    /// The preset chips the page shows: the first few, the confirmed one, and every one when the page is expanded.
    ///
    /// The values are the table's stable names, so a click maps back to the preset the confirmed snapshot reports
    /// instead of a label the language could change. The count is the whole table, which the page uses for its
    /// "All profiles" link. The collapsed cut is the release page's own [`equalizer::preset_shown`] rule, so both
    /// pages list the same chips in the same state.
    fn preset_chips(&self) -> (Vec<ModeOption>, String, usize) {
        let Some(state) = self.confirmed else {
            return (Vec::new(), String::new(), 0);
        };
        let table = factory_presets(state.model);
        let count = table.len();
        let current = self
            .confirmed_preset()
            .map_or_else(String::new, |preset| preset.name.to_owned());
        let chips = table
            .into_iter()
            .enumerate()
            .filter(|(index, preset)| {
                equalizer::preset_shown(
                    *index,
                    self.presets_expanded,
                    preset.name == current.as_str(),
                )
            })
            .map(|(_, preset)| ModeOption {
                value: preset.name.into(),
                label: factory_preset_label(preset.name)
                    .unwrap_or_else(|| preset.name.to_owned())
                    .into(),
            })
            .collect();
        (chips, current, count)
    }
}

/// The typed localized result of an admission refusal, or `None` for a failure the window's existing error banner
/// already reports (a closed session or a full queue, for example).
fn refusal_outcome(error: &DispatchError) -> Option<EqOutcome> {
    match error {
        DispatchError::UnsupportedEqualizer => Some(EqOutcome::Unsupported),
        DispatchError::EqualizerUnavailable => Some(EqOutcome::Unavailable),
        DispatchError::NotReady => Some(EqOutcome::NotReady),
        DispatchError::InvalidEqualizer => Some(EqOutcome::Invalid),
        _ => None,
    }
}

/// Whether the settle deadline still shows the position it was scheduled for.
///
/// A newer live value replaced it, or a confirmed snapshot / lost link already cleared it; in both cases the deadline
/// must not touch the page.
fn settle_is_current(pending: Option<Pending>, generation: u64, setting: EqualizerSetting) -> bool {
    pending
        == Some(Pending {
            generation,
            setting,
        })
}

/// Clears the pending position a settle deadline was scheduled for, returning whether it did.
///
/// This is the acknowledgement-only case: no confirmed snapshot ever reports the curve, so the deadline stops
/// showing the request as awaiting an answer. It does **not** confirm the write and does not pretend the device kept
/// its previous value: the page reports the write as unconfirmed and keeps the last confirmed snapshot in the bands,
/// chart and curve.
fn settle_expiry(state: &mut EqState, generation: u64, setting: EqualizerSetting) -> bool {
    if !settle_is_current(state.pending, generation, setting) {
        return false;
    }
    state.pending = None;
    state.outcome = EqOutcome::Unconfirmed;
    true
}

/// The Equalizer page's actions and publication, tied to the active session and the window's banner.
#[derive(Clone)]
pub(super) struct EqBinding {
    session: SessionRef,
    runtime: tokio::runtime::Handle,
    state: Arc<Mutex<EqState>>,
    /// Whether the window's language writes decimals with a comma. Shared, so a language change while the page is
    /// open reaches the publish a later settlement performs, not only the next confirmation.
    comma: Arc<AtomicBool>,
    /// The window's one banner; a refused equalizer value stores its own command identity in it.
    banner: BannerBinding,
}

impl EqBinding {
    pub(super) fn new(
        session: SessionRef,
        runtime: tokio::runtime::Handle,
        numbers: Numbers,
        banner: BannerBinding,
    ) -> Self {
        Self {
            session,
            runtime,
            state: Arc::new(Mutex::new(EqState::new())),
            comma: Arc::new(AtomicBool::new(numbers.comma)),
            banner,
        }
    }

    /// The numbers as the window's current language writes them.
    fn numbers(&self) -> Numbers {
        Numbers {
            comma: self.comma.load(Ordering::Relaxed),
        }
    }

    /// Refills the page in the window's new language: the decimal separator and everything published from the
    /// equalizer state.
    pub(super) fn retranslate(&self, window: &AppWindow, numbers: Numbers) {
        self.comma.store(numbers.comma, Ordering::Relaxed);
        self.republish(window);
    }

    fn lock(&self) -> MutexGuard<'_, EqState> {
        self.state
            .lock()
            .unwrap_or_else(|poison| poison.into_inner())
    }

    /// Installs the page's existing actions: the dragged band, its committed value, a typed value and Reset.
    pub(super) fn install(&self, window: &AppWindow) {
        let actions = window.global::<Actions>();

        {
            let weak = window.as_weak();
            let binding = self.clone();
            actions.on_eq_preview(move |index, gain| {
                if let Some(window) = weak.upgrade() {
                    binding.move_band(&window, index, gain);
                }
            });
        }
        {
            let weak = window.as_weak();
            let binding = self.clone();
            actions.on_eq_commit(move |index, gain| {
                if let Some(window) = weak.upgrade() {
                    binding.move_band(&window, index, gain);
                }
            });
        }
        {
            let weak = window.as_weak();
            let binding = self.clone();
            actions.on_eq_type(move |index, text| {
                if let Some(window) = weak.upgrade() {
                    binding.type_value(&window, index, text.as_str());
                }
            });
        }
        {
            let weak = window.as_weak();
            let binding = self.clone();
            actions.on_eq_reset(move || {
                if let Some(window) = weak.upgrade() {
                    binding.reset(&window);
                }
            });
        }
        {
            let weak = window.as_weak();
            let binding = self.clone();
            actions.on_eq_preset(move |name| {
                if let Some(window) = weak.upgrade() {
                    binding.apply_factory_preset(&window, name.as_str());
                }
            });
        }
        {
            let weak = window.as_weak();
            let binding = self.clone();
            actions.on_eq_expand(move |expanded| {
                if let Some(window) = weak.upgrade() {
                    let mut state = binding.lock();
                    state.presets_expanded = expanded;
                    drop(state);
                    binding.republish(&window);
                }
            });
        }
    }

    /// Publishes the page of the confirmed snapshot; called for every session view.
    pub(super) fn publish(&self, window: &AppWindow, view: &SessionView) {
        let mut state = self.lock();
        state.apply_view(view);
        publish_eq(window, &state, self.numbers());
    }

    fn republish(&self, window: &AppWindow) {
        publish_eq(window, &self.lock(), self.numbers());
    }

    /// Submits one band position as the session's next live equalizer value.
    fn move_band(&self, window: &AppWindow, index: i32, gain: i32) {
        let Ok(band) = usize::try_from(index) else {
            return;
        };
        let Ok(gain) = i16::try_from(gain) else {
            return;
        };
        if self.defer_positions(window, &[(band, gain)]) {
            return;
        }
        let Some(setting) = self.lock().curve_with(band, gain) else {
            return;
        };
        self.submit(window, setting, None);
    }

    /// Keeps only the moved positions while a library curve is in flight. A whole curve constructed before the
    /// preset completed would overwrite its other bands even though the session correctly orders the writes.
    fn defer_positions(&self, window: &AppWindow, positions: &[(usize, i16)]) -> bool {
        let mut state = self.lock();
        if !state.connected
            || state.library_generation != Some(state.generation)
            || state.read_only()
        {
            return false;
        }
        let Some(mut curve) = state.pending_curve().or_else(|| state.shown_curve()) else {
            return false;
        };
        for &(band, gain) in positions {
            let Some(value) = curve.volume_adjustments.get_mut(band) else {
                return false;
            };
            *value = gain;
        }
        curve.preset_id = equalizer::CUSTOM_PRESET_ID;
        if !state
            .model()
            .is_some_and(|model| model.equalizer_is_writable(curve))
        {
            return false;
        }
        state.deferred_bands.extend(positions.iter().copied());
        state.outcome = EqOutcome::None;
        publish_eq(window, &state, self.numbers());
        true
    }

    /// Starts an admitted saved-curve application. The session supersedes any older unsent live value; its
    /// pending UI position must also be retired. New slider moves wait for this operation's confirmed curve.
    pub(super) fn begin_library_curve(&self, window: &AppWindow, generation: u64) {
        let mut state = self.lock();
        state.pending = None;
        state.abort_settle();
        state.deferred_bands.clear();
        state.library_generation = Some(generation);
        state.outcome = EqOutcome::None;
        publish_eq(window, &state, self.numbers());
    }

    /// Rebase only the positions changed during a library command on its latest confirmed snapshot. An old
    /// completion or a lost/replaced generation cannot send them into the next connection.
    pub(super) fn finish_library_curve(&self, window: &AppWindow, generation: u64) {
        let curve = {
            let mut state = self.lock();
            if state.library_generation != Some(generation) || state.generation != generation {
                return;
            }
            let curve = if state.connected && !state.deferred_bands.is_empty() {
                state.pending_curve()
            } else {
                None
            };
            state.library_generation = None;
            state.deferred_bands.clear();
            curve
        };
        if let Some(curve) = curve {
            self.submit(window, curve, None);
        } else {
            self.republish(window);
        }
    }

    /// Reads a typed value as the shared client rule parses it, then submits it.
    fn type_value(&self, window: &AppWindow, index: i32, text: &str) {
        if index < 0 {
            return;
        }
        let Some(equalizer) = self.lock().model().and_then(equalizer::core_equalizer) else {
            return;
        };
        let Some(gain) = crate::model::equalizer::parse_equalizer_value(text, &equalizer) else {
            // A value the shared rule does not accept never reaches the device; the page keeps its shown value and
            // says why instead of silently replacing the typed one.
            self.set_outcome(window, EqOutcome::Invalid);
            return;
        };
        self.move_band(window, index, i32::from(gain));
    }

    /// Writes a flat user-defined curve through the same live equalizer value.
    fn reset(&self, window: &AppWindow) {
        let Some(equalizer) = self.lock().model().and_then(equalizer::core_equalizer) else {
            return;
        };
        let flat = vec![0; equalizer.band_hz.len()];
        let positions = flat.iter().copied().enumerate().collect::<Vec<_>>();
        if self.defer_positions(window, &positions) {
            return;
        }
        self.submit(window, equalizer::custom_curve(&flat), None);
    }

    /// Submits the equalizer value the shown banner's Retry belongs to, keeping its command identity.
    pub(super) fn retry(&self, window: &AppWindow, setting: EqualizerSetting, token: CommandToken) {
        self.submit(window, setting, Some(token));
    }

    /// Repeats the factory preset the shown banner's Retry belongs to, through the same typed preset command.
    pub(super) fn retry_factory(
        &self,
        window: &AppWindow,
        setting: EqualizerSetting,
        token: CommandToken,
    ) {
        self.submit_factory(window, setting, Some(token));
    }

    /// Applies one of the model's own factory presets through the typed preset command.
    ///
    /// The chip is user input, not a confirmed value: the page's selection, the curve and the chips move only when a
    /// fresh confirmed snapshot reports the preset id. A refusal before any frame keeps the confirmed selection and
    /// says why in the window's banner; a write the device did not confirm says its current value is unknown.
    fn apply_factory_preset(&self, window: &AppWindow, name: &str) {
        let Some(state) = self.lock().confirmed else {
            return;
        };
        let Some(preset) = factory_presets(state.model)
            .into_iter()
            .find(|preset| preset.name == name)
        else {
            return;
        };
        self.submit_factory(window, preset.setting, None);
    }

    fn submit_factory(
        &self,
        window: &AppWindow,
        setting: EqualizerSetting,
        retry: Option<CommandToken>,
    ) {
        let generation = self.lock().generation;
        let Some(handle) = self.session.handle() else {
            return;
        };
        let token = retry.unwrap_or_else(|| {
            self.banner
                .submit(generation, RetryAction::FactoryPreset(setting))
        });
        match dispatch_factory_preset(&handle, generation, setting) {
            Ok(pending) => {
                {
                    let mut state = self.lock();
                    state.pending = None;
                    state.outcome = EqOutcome::None;
                }
                // A newer preset request supersedes the page's older refusal banner; it confirms nothing.
                self.banner
                    .clear_area(window, generation, RetryAction::FactoryPreset(setting));
                let banner = self.banner.clone();
                let weak = window.as_weak();
                self.runtime.spawn(async move {
                    let (result, _revision) = pending.wait_with_admission_and_revision().await;
                    let _ = slint::invoke_from_event_loop(move || {
                        if let Some(window) = weak.upgrade() {
                            match super::banner::tone_of_outcome(&result) {
                                None => banner.succeed(&window, token),
                                Some(tone) => banner.fail(&window, token, tone),
                            }
                        }
                    });
                });
            }
            Err(error) => {
                let outcome = refusal_outcome(&error);
                self.set_outcome(window, outcome.unwrap_or(EqOutcome::None));
                self.banner
                    .fail(window, token, tone_of_dispatch_error(&error));
                tracing::debug!("the pilot refused the factory preset: {error:?}");
            }
        }
        self.republish(window);
    }

    /// Clears the page when a new session attempt starts; the confirmed snapshot republishes it.
    pub(super) fn reset_for_open(&self, window: &AppWindow) {
        {
            let mut state = self.lock();
            state.abort_settle();
            *state = EqState::new();
        }
        self.republish(window);
    }

    /// Drops the settle timer and the pending position when the window leaves.
    pub(super) fn stop(&self) {
        let mut state = self.lock();
        state.abort_settle();
        state.pending = None;
        state.library_generation = None;
        state.deferred_bands.clear();
    }

    fn set_outcome(&self, window: &AppWindow, outcome: EqOutcome) {
        self.lock().outcome = outcome;
        window.global::<AppState>().set_eq_outcome(outcome);
    }

    /// Submits one live value and shows it as pending until a confirmed snapshot reports it.
    ///
    /// `Ok(())` from the session only means the value was queued, not that the device confirmed it. The generation
    /// check and the publication happen under the session's submission order, so a value moved on a connection the
    /// page no longer shows is refused with a typed `NotReady` before any frame. A retry keeps the identity of the
    /// banner it repeats, so its success can resolve exactly that banner.
    fn submit(&self, window: &AppWindow, setting: EqualizerSetting, retry: Option<CommandToken>) {
        let generation = self.lock().generation;
        let Some(handle) = self.session.handle() else {
            return;
        };
        let token = retry.unwrap_or_else(|| {
            self.banner
                .submit(generation, RetryAction::Equalizer(setting))
        });
        match handle.set_eq_live_in_generation(setting, generation) {
            Ok(()) => {
                {
                    let mut state = self.lock();
                    state.pending = Some(Pending {
                        generation,
                        setting,
                    });
                    state.outcome = EqOutcome::None;
                }
                // A value this page just queued supersedes the page's older refusal banner; it confirms nothing,
                // and a sound-mode banner is left alone. The pending position says the write is still awaited.
                self.banner
                    .clear_area(window, generation, RetryAction::Equalizer(setting));
                self.schedule_settle(window, generation, setting);
            }
            Err(error) => {
                let outcome = refusal_outcome(&error);
                {
                    let mut state = self.lock();
                    state.pending = None;
                    state.outcome = outcome.unwrap_or(EqOutcome::None);
                }
                // The window's existing banner carries the retry for the refused value, exactly as a refused
                // sound-mode change does; a typed cause the page has its own words for is shown by the page.
                self.banner
                    .fail(window, token, tone_of_dispatch_error(&error));
                tracing::debug!("the pilot refused the equalizer value: {error:?}");
            }
        }
        self.republish(window);
    }

    /// Reconciles a pending position whose answer the confirmed state may never carry.
    ///
    /// This is the acknowledgement-only case: the session accepted the custom curve, but the state reports only the
    /// preset id, so no confirmed snapshot ever matches the shown bands. After the settle window the page reports the
    /// write as unconfirmed and keeps the last confirmed curve; it does not imply the device kept the old value.
    fn schedule_settle(&self, window: &AppWindow, generation: u64, setting: EqualizerSetting) {
        if let Some(settle) = self.lock().settle.take() {
            settle.abort();
        }
        let state = Arc::clone(&self.state);
        let weak = window.as_weak();
        let comma = Arc::clone(&self.comma);
        let task = self.runtime.spawn(async move {
            tokio::time::sleep(PENDING_SETTLE).await;
            let expired = {
                let mut state = state.lock().unwrap_or_else(|poison| poison.into_inner());
                settle_expiry(&mut state, generation, setting)
            };
            if !expired {
                return;
            }
            let _ = slint::invoke_from_event_loop(move || {
                if let Some(window) = weak.upgrade() {
                    let state = state.lock().unwrap_or_else(|poison| poison.into_inner());
                    publish_eq(
                        &window,
                        &state,
                        Numbers {
                            comma: comma.load(Ordering::Relaxed),
                        },
                    );
                }
            });
        });
        self.lock().settle = Some(task);
    }
}

/// Publishes the page's `AppState.eq-*` values from the confirmed state; nothing here is a requested value.
///
/// A live value the session accepted but the device has not confirmed is published separately, as
/// `eq-pending-bands`/`eq-pending`: the bands, the chart and the curve above are the confirmed state only.
fn publish_eq(window: &AppWindow, state: &EqState, numbers: Numbers) {
    let app = window.global::<AppState>();
    let equalizer = state.model().and_then(equalizer::core_equalizer);
    let curve = if state.available() {
        state.shown_curve()
    } else {
        None
    };
    match (equalizer.as_ref(), curve) {
        (Some(equalizer), Some(curve)) => {
            let values = equalizer::visible_values(&curve, equalizer);
            let bands = equalizer::bands(equalizer, &values, numbers);
            let lines = equalizer::lines(equalizer, numbers);
            let (line, area) = equalizer::chart(&values, equalizer.min, equalizer.max);
            let mini = equalizer::mini_curve(&values, equalizer);
            // The band and guide rows change in place where the model has as many, so a focused band slider keeps
            // its focus and its element while the shown curve moves.
            if let Some(model) = crate::models::updated(&app.get_eq_bands(), bands) {
                app.set_eq_bands(model);
            }
            if let Some(model) = crate::models::updated(&app.get_eq_lines(), lines) {
                app.set_eq_lines(model);
            }
            app.set_eq_chart_line(line.into());
            app.set_eq_chart_area(area.into());
            app.set_eq_chart_inset(equalizer::chart_inset(values.len()));
            app.set_eq_curve(mini.into());
            app.set_eq_band_count(i32::try_from(values.len()).unwrap_or_default());
            app.set_eq_min(i32::from(equalizer.min));
            app.set_eq_max(i32::from(equalizer.max));
            app.set_eq_min_text(
                numbers
                    .signed(equalizer.min, equalizer.fraction_digits)
                    .into(),
            );
            app.set_eq_max_text(
                numbers
                    .signed(equalizer.max, equalizer.fraction_digits)
                    .into(),
            );
        }
        _ => {
            if let Some(model) = crate::models::updated(&app.get_eq_bands(), Vec::new()) {
                app.set_eq_bands(model);
            }
            if let Some(model) = crate::models::updated(&app.get_eq_lines(), Vec::new()) {
                app.set_eq_lines(model);
            }
            app.set_eq_chart_line("".into());
            app.set_eq_chart_area("".into());
            app.set_eq_chart_inset(0.0);
            app.set_eq_curve("".into());
            app.set_eq_band_count(0);
            app.set_eq_min(i32::from(openscl4_models::EQUALIZER_MIN_GAIN));
            app.set_eq_max(i32::from(openscl4_models::EQUALIZER_MAX_GAIN));
            app.set_eq_min_text(
                numbers
                    .signed(openscl4_models::EQUALIZER_MIN_GAIN, DEFAULT_FRACTION_DIGITS)
                    .into(),
            );
            app.set_eq_max_text(
                numbers
                    .signed(openscl4_models::EQUALIZER_MAX_GAIN, DEFAULT_FRACTION_DIGITS)
                    .into(),
            );
        }
    }
    // The accepted live position is a separate field: the page can show it as the position being confirmed, and it
    // never enters the confirmed bands, chart or curve above.
    let pending = state.pending_curve().filter(|_| state.available());
    let pending_bands = match (equalizer.as_ref(), pending.as_ref()) {
        (Some(equalizer), Some(curve)) => {
            let values = equalizer::visible_values(curve, equalizer);
            equalizer::bands(equalizer, &values, numbers)
        }
        _ => Vec::new(),
    };
    if let Some(model) = crate::models::updated(&app.get_eq_pending_bands(), pending_bands) {
        app.set_eq_pending_bands(model);
    }
    app.set_eq_pending(pending.is_some());
    app.set_eq_available(state.available());
    app.set_eq_read_only(state.read_only());
    app.set_eq_outcome(state.outcome);
    // The device's own factory presets, when the confirmed model has a table this page can draw. The confirmed
    // preset id is the selected chip; a requested one never is. The current profile's name is the factory preset
    // while one is confirmed, so the page and the overview name what the device reports instead of "your own
    // settings".
    let (chips, current, count) = state.preset_chips();
    app.set_eq_presets(ModelRc::new(VecModel::from(chips)));
    app.set_eq_preset(current.clone().into());
    app.set_eq_preset_count(i32::try_from(count).unwrap_or(i32::MAX));
    app.set_eq_expanded(state.presets_expanded);
    if !current.is_empty()
        && let Some(label) = factory_preset_label(&current)
    {
        app.set_eq_name(label.into());
    }
    // `eq-name`, `has-saved-profiles`, `eq-profiles`, `eq-export-count` and `eq-legacy` belong to LibraryBinding; this
    // publication runs after live equalizer values and a settle as well as on every confirmed snapshot, and must not
    // clear the saved library or the user's export selection.
}

/// The fraction digits of the confirmed curve, for the empty-state range text.
const DEFAULT_FRACTION_DIGITS: i16 = 1;

/// The window's words for a factory preset name, for the window wiring tests.
#[cfg(test)]
pub(super) fn factory_preset_label_for_test(name: &str) -> String {
    factory_preset_label(name).unwrap_or_else(|| name.to_owned())
}

/// Publishes one snapshot's equalizer page without a session, for the window wiring test.
#[cfg(test)]
pub(super) fn publish_snapshot(window: &AppWindow, view: &SessionView, numbers: Numbers) {
    let mut state = EqState::new();
    state.apply_view(view);
    publish_eq(window, &state, numbers);
}

/// Publishes the page after a write the device never confirmed, for the window wiring test: the pending position is
/// gone, the last confirmed curve is still shown and the page reports the unconfirmed write.
#[cfg(test)]
pub(super) fn publish_unconfirmed_snapshot(
    window: &AppWindow,
    view: &SessionView,
    numbers: Numbers,
) {
    let mut state = EqState::new();
    state.apply_view(view);
    state.outcome = EqOutcome::Unconfirmed;
    publish_eq(window, &state, numbers);
}

#[cfg(test)]
mod tests {
    use openscl4_models::{
        A3116_CUSTOM_PRESET_ID, D1202_SERVICE_ID, D1202C_SERVICE_ID, EQUALIZER_BANDS, ModelDriver,
    };
    use openscl4_session::{ReconnectPolicy, SessionHandle, SessionRunner};
    use openscl4_transport::{ConnectTarget, RedactedMac, TransportProvider};
    use openscl4_transport_mock::{
        VirtualA3004, VirtualA3005, VirtualA3027, VirtualA3028, VirtualA3029, VirtualA3030,
        VirtualA3031, VirtualA3033, VirtualA3035, VirtualA3040, VirtualA3062, VirtualA3116,
        VirtualA3330, VirtualA3388, VirtualA3876, VirtualA3909, VirtualA3926, VirtualA3930,
        VirtualA3931, VirtualA3933, VirtualA3935, VirtualA3936, VirtualA3939, VirtualA3944,
        VirtualA3945, VirtualA3947, VirtualA3948, VirtualA3949, VirtualA3951, VirtualA3952,
        VirtualA3953, VirtualA3955, VirtualA3957, VirtualA3959, VirtualA3968, VirtualD1101,
        VirtualD1202, VirtualD1202C, VirtualSoundcoreDevice,
    };
    use openscq30_lib::client::equalizer::custom_equalizer_curve_writable;

    use super::*;
    use crate::pilot::test_fixtures::{a3949_state, a3954_state};

    fn view(connection: ConnectionState, last_confirmed: Option<DeviceState>) -> SessionView {
        SessionView {
            revision: 1,
            generation: 1,
            connection,
            last_confirmed,
            peers: None,
            peer_read_requires_reconnect: false,
        }
    }

    fn ready(state: DeviceState) -> SessionView {
        view(ConnectionState::Ready(state), Some(state))
    }

    /// The virtual device's target address: the mock transports identify the model from the state response.
    fn target() -> ConnectTarget {
        ConnectTarget {
            mac: RedactedMac::from_octets([0; 6]),
            service: None,
        }
    }

    /// Waits for the session's first confirmed snapshot.
    async fn confirmed_view(handle: &SessionHandle) -> Arc<SessionView> {
        tokio::time::timeout(Duration::from_secs(3), handle.confirmed_view())
            .await
            .expect("the session confirms a snapshot in time")
            .expect("the session stays open")
    }

    /// The session's current snapshot, without waiting for a new one.
    fn snapshot(handle: &SessionHandle) -> Arc<SessionView> {
        let view = handle.subscribe();
        Arc::clone(&view.borrow())
    }

    /// The confirmed state of a virtual model's session, with the link closed after the snapshot.
    async fn confirmed_state(provider: impl TransportProvider) -> DeviceState {
        let handle =
            SessionRunner::start_with_policy(provider, target(), ReconnectPolicy::External);
        let view = confirmed_view(&handle).await;
        let state = view.last_confirmed.expect("the session confirms the state");
        handle.close().await.expect("close the virtual link");
        state
    }

    #[test]
    fn the_visible_curve_is_the_confirmed_one_and_starts_as_a_custom_edit() {
        let state = a3954_state();
        let mut eq = EqState::new();
        eq.apply_view(&view(ConnectionState::Connecting, None));
        assert!(!eq.available());
        assert_eq!(None, eq.shown_curve());

        eq.apply_view(&ready(state));
        let shown = eq.shown_curve().expect("the confirmed curve is shown");
        assert_eq!(EQUALIZER_BANDS, shown.volume_adjustments.len());
        assert_eq!(equalizer::CUSTOM_PRESET_ID, shown.preset_id);
        assert!(eq.available());
        assert!(!eq.one_earbud());
        assert!(!eq.read_only(), "the A3954 state admits an equalizer write");
    }

    /// The wave-2 preset tables fill the Equalizer page of every family the legacy driver registers them for:
    /// the page shows the confirmed preset and the table's chips in the window's own words, from the same core
    /// table the CLI contract lists. The Liberty 2 Pro (A3909) is absent from the page loop: its captured pair
    /// reports the earbuds as disconnected to each other, so the page keeps the one-earbud rule (the names are
    /// covered by the core and CLI tests, and its chips carry the shared names through the same factory table).
    #[tokio::test(start_paused = true)]
    async fn the_wave_two_factory_tables_fill_the_equalizer_page_of_every_family() {
        async fn check(code: &str, provider: impl TransportProvider, service: Option<[u8; 16]>) {
            let state = confirmed_state_with_service(provider, service).await;
            let model = state.model;
            let table = factory_presets(model);
            let core = openscl4_models::factory_presets(model).expect("a legacy factory table");
            assert_eq!(core.len(), table.len(), "{code} table size");
            let mut eq = EqState::new();
            eq.apply_view(&ready(state));
            assert!(eq.available(), "{code} shows the Equalizer page");
            assert!(!eq.one_earbud(), "{code} is a connected pair");
            let confirmed_id = state.equalizer.map(|curve| curve.preset_id);
            let expected = table
                .iter()
                .find(|preset| Some(preset.setting.preset_id) == confirmed_id);
            assert_eq!(
                expected.map(|preset| preset.name),
                eq.confirmed_preset().map(|preset| preset.name),
                "{code} names the confirmed preset"
            );
            let current = expected.map_or_else(String::new, |preset| preset.name.to_owned());
            let (chips, shown, count) = eq.preset_chips();
            assert_eq!(table.len(), count, "{code} counts the whole table");
            assert_eq!(current, shown, "{code} selects the confirmed preset");
            let collapsed = table
                .iter()
                .enumerate()
                .filter(|(index, preset)| {
                    *index < equalizer::SHOWN_PRESETS || preset.name == current
                })
                .count();
            assert_eq!(collapsed, chips.len(), "{code} collapsed chips");
            eq.presets_expanded = true;
            let (chips, _, _) = eq.preset_chips();
            assert_eq!(
                table.iter().map(|preset| preset.name).collect::<Vec<_>>(),
                chips
                    .iter()
                    .map(|chip| chip.value.as_str())
                    .collect::<Vec<_>>(),
                "{code} expanded chips are the table in its own order"
            );
            for (chip, preset) in chips.iter().zip(table.iter()) {
                assert_eq!(
                    factory_preset_label(preset.name).as_deref(),
                    Some(chip.label.as_str()),
                    "{code} {} keeps the window's words",
                    preset.name
                );
            }
        }
        check("A3004", VirtualA3004, None).await;
        check("A3005", VirtualA3005, None).await;
        check("A3027", VirtualA3027, None).await;
        check("A3028", VirtualA3028, None).await;
        check("A3029", VirtualA3029, None).await;
        check("A3030", VirtualA3030, None).await;
        check("A3031", VirtualA3031, None).await;
        check("A3033", VirtualA3033, None).await;
        check("A3035", VirtualA3035, None).await;
        check("A3040", VirtualA3040, None).await;
        check("A3062", VirtualA3062, None).await;
        check("A3330", VirtualA3330, None).await;
        check("A3388", VirtualA3388, None).await;
        check("A3876", VirtualA3876, None).await;
        check("A3926", VirtualA3926, None).await;
        check("A3930", VirtualA3930, None).await;
        check("A3931", VirtualA3931, None).await;
        check("A3933", VirtualA3933, None).await;
        check("A3935", VirtualA3935, None).await;
        check("A3936", VirtualA3936, None).await;
        check("A3939", VirtualA3939, None).await;
        check("A3944", VirtualA3944, None).await;
        check("A3945", VirtualA3945, None).await;
        check("A3947", VirtualA3947, None).await;
        check("A3948", VirtualA3948, None).await;
        check("A3951", VirtualA3951, None).await;
        check("A3952", VirtualA3952, None).await;
        check("A3953", VirtualA3953, None).await;
        check("A3954", VirtualSoundcoreDevice, None).await;
        check("A3955", VirtualA3955, None).await;
        check("A3957", VirtualA3957, None).await;
        check("A3959", VirtualA3959, None).await;
        check("A3968", VirtualA3968, None).await;
        check("D1101", VirtualD1101, None).await;
        check("D1202", VirtualD1202, Some(D1202_SERVICE_ID)).await;
        check("D1202C", VirtualD1202C, Some(D1202C_SERVICE_ID)).await;
    }

    /// The batch-2 single-battery families keep the Equalizer page of the release window: every one of them reports
    /// its confirmed curve on the modular session, the model registers the user's own curve, and the page shows the
    /// confirmed band values as a custom edit. This is the capability behind both `volumeAdjustments` (the bands)
    /// and `customEqualizerProfile` (the user's own curve); the Motion+ is absent because its whole-decibel scale has
    /// no visible band layout in this client, so its page shows no curve.
    #[tokio::test(start_paused = true)]
    async fn the_single_state_families_show_and_can_edit_their_confirmed_curve() {
        async fn check(provider: impl TransportProvider) {
            let state = confirmed_state(provider).await;
            let model = state.model;
            let confirmed = state.equalizer.expect("the state reports a curve");
            let mut eq = EqState::new();
            eq.apply_view(&ready(state));
            assert!(eq.available(), "{model:?} shows its confirmed curve");
            assert!(!eq.one_earbud(), "{model:?} is a pair of earbuds");
            assert!(
                !eq.read_only(),
                "{model:?} admits the user's own equalizer curve"
            );
            assert!(
                custom_equalizer_curve_writable(model),
                "{model:?} registers the custom preset"
            );
            let shown = eq.shown_curve().expect("the confirmed curve is shown");
            assert_eq!(
                equalizer::CUSTOM_PRESET_ID,
                shown.preset_id,
                "{model:?} shows the confirmed curve as the user's own edit"
            );
            assert_eq!(
                confirmed.volume_adjustments, shown.volume_adjustments,
                "{model:?} shows the confirmed band values"
            );
            assert!(
                eq.curve_with(0, 0).is_some(),
                "{model:?} has a first editable band"
            );
        }
        check(VirtualA3004).await;
        check(VirtualA3005).await;
        check(VirtualA3033).await;
        check(VirtualA3027).await;
        check(VirtualA3028).await;
        check(VirtualA3029).await;
        check(VirtualA3030).await;
    }

    #[test]
    fn a_pending_value_is_separate_from_the_confirmed_curve() {
        let state = a3954_state();
        let mut eq = EqState::new();
        eq.apply_view(&ready(state));
        let reported = eq.shown_curve().expect("the confirmed curve is shown");

        let setting = eq.curve_with(0, 60).expect("the first band exists");
        assert_ne!(reported.volume_adjustments, setting.volume_adjustments);
        eq.pending = Some(Pending {
            generation: 1,
            setting,
        });
        assert_eq!(
            Some(reported),
            eq.shown_curve(),
            "the confirmed curve does not take the requested value"
        );
        assert_eq!(Some(setting), eq.pending_curve());

        // A further step starts from the accepted position, so rapid steps accumulate.
        let next = eq.curve_with(0, 55).expect("the band exists");
        assert_eq!(55, next.volume_adjustments[0]);

        // A snapshot without the value keeps the pending position; it becomes confirmed only when the snapshot
        // reports it.
        eq.apply_view(&ready(state));
        assert_eq!(
            Some(setting),
            eq.pending_curve(),
            "a stale snapshot does not confirm the request"
        );
        let mut confirmed = state;
        confirmed.equalizer = Some(setting);
        confirmed.equalizer_left = Some(setting);
        eq.apply_view(&ready(confirmed));
        assert_eq!(None, eq.pending);
        assert_eq!(None, eq.pending_curve());
        assert_eq!(
            Some(setting.volume_adjustments),
            eq.shown_curve().map(|curve| curve.volume_adjustments)
        );

        // A new connection generation cannot inherit the old pending value.
        eq.pending = Some(Pending {
            generation: 1,
            setting,
        });
        let mut newer = ready(confirmed);
        newer.generation = 2;
        eq.apply_view(&newer);
        assert_eq!(None, eq.pending);
    }

    #[test]
    fn a_lost_link_drops_the_pending_value_and_keeps_the_confirmed_curve() {
        let state = a3954_state();
        let mut eq = EqState::new();
        eq.apply_view(&ready(state));
        let setting = eq.curve_with(1, -30).expect("the band exists");
        eq.pending = Some(Pending {
            generation: 1,
            setting,
        });
        eq.apply_view(&view(
            ConnectionState::Reconnecting {
                last_confirmed: state,
                reason: openscl4_session::SessionError::Closed,
            },
            Some(state),
        ));
        assert_eq!(None, eq.pending);
        assert!(
            eq.shown_curve().is_some(),
            "the last confirmed curve stays on screen"
        );
        assert!(!eq.connected);
    }

    #[test]
    fn a_typed_refusal_names_its_own_cause() {
        assert_eq!(
            Some(EqOutcome::Unsupported),
            refusal_outcome(&DispatchError::UnsupportedEqualizer)
        );
        assert_eq!(
            Some(EqOutcome::Unavailable),
            refusal_outcome(&DispatchError::EqualizerUnavailable)
        );
        assert_eq!(
            Some(EqOutcome::NotReady),
            refusal_outcome(&DispatchError::NotReady)
        );
        assert_eq!(
            Some(EqOutcome::Invalid),
            refusal_outcome(&DispatchError::InvalidEqualizer)
        );
        // A closed session or a full queue is the window's existing banner, not a page-specific cause.
        assert_eq!(None, refusal_outcome(&DispatchError::Closed));
        assert_eq!(None, refusal_outcome(&DispatchError::QueueFull));
    }

    /// The A3949 registers no custom preset, so the core refuses a custom curve before a frame. The page's typed path
    /// is exercised against a real session: the submission's typed `InvalidEqualizer` becomes the page's `Invalid`
    /// outcome, and the confirmed curve keeps the device's own values.
    #[tokio::test(start_paused = true)]
    async fn the_a3949_custom_curve_is_refused_by_the_real_session_before_a_frame() {
        let handle =
            SessionRunner::start_with_policy(VirtualA3949, target(), ReconnectPolicy::External);
        let view = confirmed_view(&handle).await;
        let mut eq = EqState::new();
        eq.apply_view(&view);
        assert!(eq.available(), "the measured A3949 state reports a curve");
        assert_eq!(Some(ModelDriver::A3949), eq.model());
        let requested = eq.curve_with(0, 60).expect("the first band exists");
        assert!(
            !ModelDriver::A3949.equalizer_is_writable(requested),
            "the core's own rule refuses the custom curve"
        );
        let error = handle
            .set_eq_live_in_generation(requested, view.generation)
            .expect_err("the session refuses the custom curve before a frame");
        assert_eq!(DispatchError::InvalidEqualizer, error);
        assert_eq!(Some(EqOutcome::Invalid), refusal_outcome(&error));
        // The refused request never becomes the confirmed curve.
        assert_eq!(view.last_confirmed, snapshot(&handle).last_confirmed);
        handle.close().await.expect("close the virtual link");
    }

    /// The A3909 state carries only the preset id, so a live custom curve can be acknowledged but never confirmed.
    /// The page's typed path is exercised against a real session: the request is accepted, no fresh snapshot carries
    /// it, and the bounded settle reports the write as unconfirmed while keeping the confirmed curve.
    #[tokio::test(start_paused = true)]
    async fn the_a3909_live_curve_waits_for_a_confirmation_the_state_cannot_carry() {
        let handle =
            SessionRunner::start_with_policy(VirtualA3909, target(), ReconnectPolicy::External);
        let view = confirmed_view(&handle).await;
        let reported = view
            .last_confirmed
            .and_then(|state| state.equalizer)
            .expect("the A3909 state reports a curve");
        let mut eq = EqState::new();
        eq.apply_view(&view);
        assert_eq!(Some(ModelDriver::A3909), eq.model());
        assert_eq!(Some(reported), eq.confirmed_curve());
        let requested = eq.curve_with(0, 60).expect("the first band exists");
        assert_ne!(reported.volume_adjustments, requested.volume_adjustments);
        handle
            .set_eq_live_in_generation(requested, view.generation)
            .expect("the session accepts an acknowledged custom curve");
        eq.pending = Some(Pending {
            generation: view.generation,
            setting: requested,
        });

        // A fresh confirmed snapshot of the acknowledgement-only device still reports its own curve.
        for _ in 0..3 {
            tokio::task::yield_now().await;
            eq.apply_view(&snapshot(&handle));
            assert_eq!(
                Some(requested),
                eq.pending_curve(),
                "no confirmed snapshot reports the requested curve"
            );
            assert_eq!(
                Some(reported.volume_adjustments),
                eq.confirmed_curve().map(|curve| curve.volume_adjustments)
            );
        }

        // The bounded settle is the acknowledgement-only fallback: the page stops awaiting the answer, reports the
        // write as unconfirmed and keeps the curve the device reports. It never claims the device kept the old value.
        assert!(settle_expiry(&mut eq, view.generation, requested));
        assert_eq!(None, eq.pending_curve());
        assert_eq!(EqOutcome::Unconfirmed, eq.outcome);
        assert_eq!(
            Some(reported.volume_adjustments),
            eq.shown_curve().map(|curve| curve.volume_adjustments),
            "the last confirmed curve stays on the page"
        );
        handle.close().await.expect("close the virtual link");
    }

    #[test]
    fn a_confirmed_snapshot_clears_the_unconfirmed_notice() {
        let state = a3954_state();
        let mut eq = EqState::new();
        eq.apply_view(&ready(state));
        let setting = eq.curve_with(0, 45).expect("the band exists");
        eq.pending = Some(Pending {
            generation: 1,
            setting,
        });
        assert!(settle_expiry(&mut eq, 1, setting));
        assert_eq!(EqOutcome::Unconfirmed, eq.outcome);

        // A fresh confirmed snapshot that reports the requested curve is the confirmation the settle could not see.
        let mut confirmed = state;
        confirmed.equalizer = Some(setting);
        confirmed.equalizer_left = Some(setting);
        eq.pending = Some(Pending {
            generation: 1,
            setting,
        });
        eq.apply_view(&ready(confirmed));
        assert_eq!(None, eq.pending);
        assert_eq!(
            EqOutcome::None,
            eq.outcome,
            "a confirmed write clears the unconfirmed notice"
        );

        // Another generation's snapshot starts a new page state: the old notice cannot outlive its connection.
        eq.outcome = EqOutcome::Unconfirmed;
        let mut newer = ready(confirmed);
        newer.generation = 2;
        eq.apply_view(&newer);
        assert_eq!(EqOutcome::None, eq.outcome);
    }

    #[test]
    fn the_settle_drops_only_the_position_it_was_scheduled_for() {
        let state = a3954_state();
        let mut eq = EqState::new();
        eq.apply_view(&ready(state));
        let setting = eq.curve_with(0, 45).expect("the band exists");
        eq.pending = Some(Pending {
            generation: 1,
            setting,
        });
        let mut newer = setting;
        newer.volume_adjustments[0] = 44;
        // A value from another connection and a newer value are not this deadline's position.
        assert!(!settle_expiry(&mut eq, 2, setting));
        assert_eq!(Some(setting), eq.pending_curve());
        assert_eq!(EqOutcome::None, eq.outcome);
        assert!(!settle_expiry(&mut eq, 1, newer));
        assert_eq!(Some(setting), eq.pending_curve());
        assert_eq!(EqOutcome::None, eq.outcome);
        // The matching deadline drops the pending position, reports the write as unconfirmed and keeps the confirmed
        // curve, without claiming the device kept it.
        assert!(settle_expiry(&mut eq, 1, setting));
        assert_eq!(None, eq.pending_curve());
        assert_eq!(EqOutcome::Unconfirmed, eq.outcome);
        assert_eq!(
            eq.confirmed_curve().map(|curve| curve.volume_adjustments),
            eq.shown_curve().map(|curve| curve.volume_adjustments),
            "the acknowledgement-only case keeps the last confirmed curve"
        );
    }

    /// The settle deadline is a real timer: the pending position survives its whole window and only then returns the
    /// page to the confirmed curve. This replaces the old constant comparison, which restated the constant itself.
    #[tokio::test(start_paused = true)]
    async fn the_settle_deadline_clears_the_awaited_position_after_its_window() {
        let state = a3954_state();
        let shared = Arc::new(Mutex::new(EqState::new()));
        let setting = {
            let mut eq = shared.lock().expect("the state is not poisoned");
            eq.apply_view(&ready(state));
            let setting = eq.curve_with(0, 45).expect("the band exists");
            eq.pending = Some(Pending {
                generation: 1,
                setting,
            });
            setting
        };
        let task = {
            let shared = Arc::clone(&shared);
            tokio::spawn(async move {
                tokio::time::sleep(PENDING_SETTLE).await;
                let mut eq = shared.lock().expect("the state is not poisoned");
                settle_expiry(&mut eq, 1, setting)
            })
        };
        tokio::time::advance(PENDING_SETTLE - Duration::from_millis(1)).await;
        tokio::task::yield_now().await;
        assert!(
            shared
                .lock()
                .expect("the state is not poisoned")
                .pending_curve()
                .is_some(),
            "the position is not dropped before the window ends"
        );
        tokio::time::advance(Duration::from_millis(2)).await;
        assert!(
            task.await.expect("the settle task completes"),
            "the deadline drops the position it was scheduled for"
        );
        let state = shared.lock().expect("the state is not poisoned");
        assert_eq!(None, state.pending_curve());
        assert_eq!(
            EqOutcome::Unconfirmed,
            state.outcome,
            "a settle deadline reports the write as unconfirmed, not as applied"
        );
    }

    fn factory_preset(model: ModelDriver, name: &str) -> FactoryPreset {
        factory_presets(model)
            .into_iter()
            .find(|preset| preset.name == name)
            .expect("the table names the preset")
    }

    #[test]
    fn the_factory_preset_tables_are_the_core_tables_and_every_preset_is_writable() {
        let a3949 = factory_presets(ModelDriver::A3949);
        assert_eq!(22, a3949.len(), "the legacy table's 22 presets");
        assert_eq!("SoundcoreSignature", a3949[0].name);
        assert_eq!(0, a3949[0].setting.preset_id);
        assert_eq!("TrebleReducer", a3949[21].name);
        let a3116 = factory_presets(ModelDriver::A3116);
        let names: Vec<&str> = a3116.iter().map(|preset| preset.name).collect();
        assert_eq!(
            vec!["BassUp", "BassOff", "Voice", "Heavy", "Classic", "Original"],
            names
        );
        // Every model whose legacy registration names a table shows it, and every preset of the page is a
        // curve the core itself accepts for that model. The A3909's identifiers now carry the shared legacy
        // names, so its page has chips too.
        let mut models_with_table = 0;
        for model in openscl4_models::registry::DRIVERS {
            let presets = factory_presets(model);
            if openscl4_models::factory_presets(model).is_none() {
                assert!(presets.is_empty(), "{model:?} invents presets");
                continue;
            }
            models_with_table += 1;
            assert!(!presets.is_empty(), "{model:?} has no chips");
            for preset in &presets {
                assert!(
                    model.equalizer_is_writable(preset.setting),
                    "{model:?} {} is the table's own curve",
                    preset.name
                );
            }
        }
        assert_eq!(
            39, models_with_table,
            "the 39 models whose legacy registration has a factory table"
        );
        assert!(
            factory_presets(ModelDriver::D1301).is_empty(),
            "the Sleep A30 has no table"
        );
        let a3909: Vec<&str> = factory_presets(ModelDriver::A3909)
            .iter()
            .map(|preset| preset.name)
            .collect();
        assert_eq!(22, a3909.len());
        assert_eq!("SoundcoreSignature", a3909[0]);
        assert_eq!("TrebleReducer", a3909[21]);
    }

    #[test]
    fn the_a3949_shows_the_confirmed_preset_and_keeps_its_curve_read_only() {
        let state = a3949_state();
        let mut eq = EqState::new();
        eq.apply_view(&ready(state));
        assert!(eq.available(), "the measured state reports the curve");
        assert!(
            eq.read_only(),
            "the A3949 registers no custom preset, so the core refuses a user curve"
        );
        assert!(!custom_equalizer_curve_writable(ModelDriver::A3949));
        assert!(custom_equalizer_curve_writable(ModelDriver::A3954));
        assert_eq!(
            Some("SoundcoreSignature"),
            eq.confirmed_preset().map(|preset| preset.name)
        );
        let (chips, current, count) = eq.preset_chips();
        assert_eq!(22, count, "the page counts the whole table");
        assert_eq!("SoundcoreSignature", current);
        assert_eq!(equalizer::SHOWN_PRESETS, chips.len());
        assert_eq!("SoundcoreSignature", chips[0].value.as_str());
        assert_eq!(
            factory_preset_label("SoundcoreSignature").as_deref(),
            Some(chips[0].label.as_str())
        );
        // The page's "All profiles" link expands the table.
        eq.presets_expanded = true;
        let (chips, _, _) = eq.preset_chips();
        assert_eq!(22, chips.len());
        assert_eq!("TrebleReducer", chips[21].value.as_str());
    }

    #[test]
    fn the_confirmed_preset_stays_selected_in_the_collapsed_list_and_after_a_lost_link() {
        let mut state = a3949_state();
        let piano = factory_preset(ModelDriver::A3949, "Piano");
        state.equalizer = Some(piano.setting);
        let mut eq = EqState::new();
        eq.apply_view(&ready(state));
        let (chips, current, _) = eq.preset_chips();
        assert_eq!("Piano", current);
        assert!(
            chips.iter().any(|chip| chip.value == "Piano"),
            "the confirmed preset is shown even below the collapsed cut"
        );
        assert_eq!(equalizer::SHOWN_PRESETS + 1, chips.len());

        // A lost link keeps the last confirmed preset and curve on the page.
        eq.apply_view(&view(
            ConnectionState::Reconnecting {
                last_confirmed: state,
                reason: openscl4_session::SessionError::Closed,
            },
            Some(state),
        ));
        assert!(!eq.connected);
        assert_eq!(
            Some("Piano"),
            eq.confirmed_preset().map(|preset| preset.name)
        );
        let (_, current, _) = eq.preset_chips();
        assert_eq!("Piano", current);
    }

    #[test]
    fn a_one_earbud_a3949_keeps_the_confirmed_preset_but_closes_the_equalizer() {
        let mut state = a3949_state();
        state.tws_connected = Some(false);
        let mut eq = EqState::new();
        eq.apply_view(&ready(state));
        assert!(
            !eq.available(),
            "the shared one-earbud rule removes the equalizer page's curve"
        );
        assert_eq!(
            Some("SoundcoreSignature"),
            eq.confirmed_preset().map(|preset| preset.name),
            "the confirmed value stays visible"
        );
        // The request this page sends is refused by the session before a frame, with the typed TWS cause.
        assert_eq!(
            Some(EqOutcome::Unavailable),
            refusal_outcome(&DispatchError::EqualizerUnavailable)
        );
    }

    #[tokio::test(start_paused = true)]
    async fn applying_a_factory_preset_uses_the_typed_command_and_moves_the_confirmed_chip() {
        let handle =
            SessionRunner::start_with_policy(VirtualA3949, target(), ReconnectPolicy::External);
        let view = confirmed_view(&handle).await;
        let mut eq = EqState::new();
        eq.apply_view(&view);
        assert_eq!(
            Some("SoundcoreSignature"),
            eq.confirmed_preset().map(|preset| preset.name)
        );
        let piano = factory_preset(ModelDriver::A3949, "Piano");
        let pending = dispatch_factory_preset(&handle, view.generation, piano.setting)
            .expect("the session admits the model's own preset");
        let (result, _revision) = pending.wait_with_admission_and_revision().await;
        assert!(
            matches!(result, Ok(openscl4_session::CommandOutcome::Applied(_))),
            "a fresh read-back confirms the preset: {result:?}"
        );
        let confirmed = confirmed_view(&handle).await;
        eq.apply_view(&confirmed);
        assert_eq!(
            Some(piano.setting),
            confirmed.last_confirmed.and_then(|state| state.equalizer),
            "the confirmed curve is the preset the table names"
        );
        let (_, current, _) = eq.preset_chips();
        assert_eq!("Piano", current, "the confirmed chip moved to the preset");
        handle.close().await.expect("close the virtual link");
    }

    /// The two writes the page can submit keep the session's order: a preset with an equalizer supersedes an earlier
    /// unsent live value, and a live value accepted after a preset is written after it. The Motion+'s table gives the
    /// page both a factory preset and a custom curve to order.
    #[tokio::test(start_paused = true)]
    async fn a_live_curve_and_a_factory_preset_keep_the_session_order() {
        fn custom(gain: i16) -> EqualizerSetting {
            let mut volume_adjustments = [0; openscl4_models::EQUALIZER_BANDS];
            volume_adjustments[0] = gain;
            EqualizerSetting {
                preset_id: A3116_CUSTOM_PRESET_ID,
                volume_adjustments,
            }
        }
        let handle =
            SessionRunner::start_with_policy(VirtualA3116, target(), ReconnectPolicy::External);
        // The Motion+ answers its first state read without the checksummed framing, so the session's retries need
        // their reply deadlines before the confirmed snapshot arrives.
        let view = tokio::time::timeout(Duration::from_secs(10), handle.confirmed_view())
            .await
            .expect("the session confirms a snapshot in time")
            .expect("the session stays open");
        let generation = view.generation;
        let bass_up = factory_preset(ModelDriver::A3116, "BassUp");
        assert_eq!(
            None,
            {
                let mut eq = EqState::new();
                eq.apply_view(&view);
                eq.confirmed_preset().map(|preset| preset.name)
            },
            "the measured Motion+ state reports a curve outside its factory table"
        );

        // A live value first, then a preset: the preset replaces the value that was never sent.
        handle
            .set_eq_live_in_generation(custom(60), generation)
            .expect("queue the live curve");
        tokio::time::sleep(Duration::from_millis(10)).await;
        let pending = dispatch_factory_preset(&handle, generation, bass_up.setting)
            .expect("queue the factory preset");
        let (result, _revision) = pending.wait_with_admission_and_revision().await;
        assert!(
            matches!(result, Ok(openscl4_session::CommandOutcome::Applied(_))),
            "the preset applies: {result:?}"
        );
        tokio::time::sleep(Duration::from_millis(300)).await;
        let confirmed = snapshot(&handle).last_confirmed.expect("a confirmed state");
        assert_eq!(
            Some(bass_up.setting.preset_id),
            confirmed.equalizer.map(|curve| curve.preset_id),
            "the superseded live value never reached the state"
        );

        // A live value accepted after the preset is written after it and is the confirmed curve.
        handle
            .set_eq_live_in_generation(custom(30), generation)
            .expect("queue the live curve after the preset");
        tokio::time::sleep(Duration::from_millis(300)).await;
        let confirmed = snapshot(&handle).last_confirmed.expect("a confirmed state");
        let curve = confirmed.equalizer.expect("the state reports a curve");
        assert_eq!(A3116_CUSTOM_PRESET_ID, curve.preset_id);
        assert_eq!(30, curve.volume_adjustments[0]);
        handle.close().await.expect("close the virtual link");
    }

    /// The batch-3 families keep the Equalizer page: the Vortex, the Life Dot 2S, the Liberty 2 Pro+ and the Life
    /// P2 Mini report a confirmed curve on the modular session, register the user's own curve, and the page shows
    /// the confirmed band values as a custom edit. This is the capability behind `volumeAdjustments` (the bands)
    /// and the custom profile those models register. The Liberty 2 Pro is absent: its captured pair reports the
    /// earbuds as disconnected to each other, so the page keeps the one-earbud rule and shows no curve.
    #[tokio::test(start_paused = true)]
    async fn the_remaining_families_show_and_can_edit_their_confirmed_curve() {
        async fn check(provider: impl TransportProvider) {
            let state = confirmed_state(provider).await;
            let model = state.model;
            let confirmed = state.equalizer.expect("the state reports a curve");
            let mut eq = EqState::new();
            eq.apply_view(&ready(state));
            assert!(eq.available(), "{model:?} shows its confirmed curve");
            assert!(!eq.one_earbud(), "{model:?} is a pair of earbuds");
            assert!(
                !eq.read_only(),
                "{model:?} admits the user's own equalizer curve"
            );
            assert!(
                custom_equalizer_curve_writable(model),
                "{model:?} registers the custom preset"
            );
            let shown = eq.shown_curve().expect("the confirmed curve is shown");
            assert_eq!(
                equalizer::CUSTOM_PRESET_ID,
                shown.preset_id,
                "{model:?} shows the confirmed curve as the user's own edit"
            );
            assert_eq!(
                confirmed.volume_adjustments, shown.volume_adjustments,
                "{model:?} shows the confirmed band values"
            );
            assert!(
                eq.curve_with(0, 0).is_some(),
                "{model:?} has a first editable band"
            );
        }
        check(VirtualA3031).await;
        check(VirtualA3926).await;
        check(VirtualA3930).await;
        check(VirtualA3944).await;
    }

    /// The batch-4 families keep the Equalizer page: the AeroClip, the two DRC separate-identity families, the two
    /// dual-state families and the Space Q45 report a confirmed curve on the modular session, register the user's own
    /// curve, and the page shows the confirmed band values as a custom edit. This is the capability behind
    /// `volumeAdjustments` (the bands) and the custom profile those models register.
    #[tokio::test(start_paused = true)]
    async fn the_batch_four_families_show_and_can_edit_their_confirmed_curve() {
        async fn check(provider: impl TransportProvider) {
            let state = confirmed_state(provider).await;
            let model = state.model;
            let confirmed = state.equalizer.expect("the state reports a curve");
            let mut eq = EqState::new();
            eq.apply_view(&ready(state));
            assert!(eq.available(), "{model:?} shows its confirmed curve");
            assert!(!eq.one_earbud(), "{model:?} is a pair of earbuds");
            assert!(
                !eq.read_only(),
                "{model:?} admits the user's own equalizer curve"
            );
            assert!(
                custom_equalizer_curve_writable(model),
                "{model:?} registers the custom preset"
            );
            let shown = eq.shown_curve().expect("the confirmed curve is shown");
            assert_eq!(
                equalizer::CUSTOM_PRESET_ID,
                shown.preset_id,
                "{model:?} shows the confirmed curve as the user's own edit"
            );
            assert_eq!(
                confirmed.volume_adjustments, shown.volume_adjustments,
                "{model:?} shows the confirmed band values"
            );
            assert!(
                eq.curve_with(0, 0).is_some(),
                "{model:?} has a first editable band"
            );
        }
        check(VirtualA3388).await;
        check(VirtualA3948).await;
        check(VirtualA3040).await;
        check(VirtualA3931).await;
        check(VirtualA3935).await;
        check(VirtualA3945).await;
    }

    /// The batch-5 families keep the Equalizer page: the C30i, the V20i, the C50i, the A3951 and the two
    /// single-with-peers models report a confirmed curve on the modular session, register the user's own curve, and
    /// the page shows the confirmed band values as a custom edit. This is the capability behind `volumeAdjustments`
    /// (the bands) and the custom profile those models register.
    #[tokio::test(start_paused = true)]
    async fn the_batch_five_families_show_and_can_edit_their_confirmed_curve() {
        async fn check(provider: impl TransportProvider) {
            let state = confirmed_state(provider).await;
            let model = state.model;
            let confirmed = state.equalizer.expect("the state reports a curve");
            let mut eq = EqState::new();
            eq.apply_view(&ready(state));
            assert!(eq.available(), "{model:?} shows its confirmed curve");
            assert!(!eq.one_earbud(), "{model:?} is a pair of earbuds");
            assert!(
                !eq.read_only(),
                "{model:?} admits the user's own equalizer curve"
            );
            assert!(
                custom_equalizer_curve_writable(model),
                "{model:?} registers the custom preset"
            );
            let shown = eq.shown_curve().expect("the confirmed curve is shown");
            assert_eq!(
                equalizer::CUSTOM_PRESET_ID,
                shown.preset_id,
                "{model:?} shows the confirmed curve as the user's own edit"
            );
            assert_eq!(
                confirmed.volume_adjustments, shown.volume_adjustments,
                "{model:?} shows the confirmed band values"
            );
            assert!(
                eq.curve_with(0, 0).is_some(),
                "{model:?} has a first editable band"
            );
        }
        check(VirtualA3330).await;
        check(VirtualA3876).await;
        check(VirtualD1101).await;
        check(VirtualA3951).await;
        check(VirtualA3035).await;
        check(VirtualA3062).await;
    }

    /// The batch-6 families keep the Equalizer page: the Life Note 3/Life P3 DRC dual-state pair, the Liberty 4,
    /// the Space A40/Sport X20 six-byte dual pairs and the P30i report a confirmed curve on the modular session,
    /// register the user's own curve, and the page shows the confirmed band values as a custom edit. This is the
    /// capability behind `volumeAdjustments` (the bands) and the custom profile those models register.
    #[tokio::test(start_paused = true)]
    async fn the_batch_six_families_show_and_can_edit_their_confirmed_curve() {
        async fn check(provider: impl TransportProvider) {
            let state = confirmed_state(provider).await;
            let model = state.model;
            let confirmed = state.equalizer.expect("the state reports a curve");
            let mut eq = EqState::new();
            eq.apply_view(&ready(state));
            assert!(eq.available(), "{model:?} shows its confirmed curve");
            assert!(!eq.one_earbud(), "{model:?} is a pair of earbuds");
            assert!(
                !eq.read_only(),
                "{model:?} admits the user's own equalizer curve"
            );
            assert!(
                custom_equalizer_curve_writable(model),
                "{model:?} registers the custom preset"
            );
            let shown = eq.shown_curve().expect("the confirmed curve is shown");
            assert_eq!(
                equalizer::CUSTOM_PRESET_ID,
                shown.preset_id,
                "{model:?} shows the confirmed curve as the user's own edit"
            );
            assert_eq!(
                confirmed.volume_adjustments, shown.volume_adjustments,
                "{model:?} shows the confirmed band values"
            );
            assert!(
                eq.curve_with(0, 0).is_some(),
                "{model:?} has a first editable band"
            );
        }
        check(VirtualA3933).await;
        check(VirtualA3939).await;
        check(VirtualA3953).await;
        check(VirtualA3968).await;
        check(VirtualA3959).await;
        check(VirtualA3936).await;
    }

    /// The confirmed state of a virtual model's session with the connection metadata its family needs, with the link
    /// closed after the snapshot. The two D1202 family codes report one serial, so their public code comes from the
    /// metadata alone.
    async fn confirmed_state_with_service(
        provider: impl TransportProvider,
        service: Option<[u8; 16]>,
    ) -> DeviceState {
        let handle = SessionRunner::start_with_policy(
            provider,
            ConnectTarget {
                mac: RedactedMac::from_octets([0; 6]),
                service,
            },
            ReconnectPolicy::External,
        );
        let view = confirmed_view(&handle).await;
        let state = view.last_confirmed.expect("the session confirms the state");
        handle.close().await.expect("close the virtual link");
        state
    }

    /// The batch-seven families keep the Equalizer page: the Liberty 3 Pro, the Liberty 4 NC, the P40i, the Liberty 5
    /// and the two D1202 family codes report a confirmed curve on the modular session, register the user's own curve,
    /// and the page shows the confirmed band values as a custom edit. This is the capability behind `volumeAdjustments`
    /// (the bands) and the custom profile those models register.
    #[tokio::test(start_paused = true)]
    async fn the_batch_seven_families_show_and_can_edit_their_confirmed_curve() {
        async fn check(provider: impl TransportProvider, service: Option<[u8; 16]>) {
            let state = confirmed_state_with_service(provider, service).await;
            let model = state.model;
            let confirmed = state.equalizer.expect("the state reports a curve");
            let mut eq = EqState::new();
            eq.apply_view(&ready(state));
            assert!(eq.available(), "{model:?} shows its confirmed curve");
            assert!(!eq.one_earbud(), "{model:?} is a pair of earbuds");
            assert!(
                !eq.read_only(),
                "{model:?} admits the user's own equalizer curve"
            );
            assert!(
                custom_equalizer_curve_writable(model),
                "{model:?} registers the custom preset"
            );
            let shown = eq.shown_curve().expect("the confirmed curve is shown");
            assert_eq!(
                equalizer::CUSTOM_PRESET_ID,
                shown.preset_id,
                "{model:?} shows the confirmed curve as the user's own edit"
            );
            assert_eq!(
                confirmed.volume_adjustments, shown.volume_adjustments,
                "{model:?} shows the confirmed band values"
            );
            assert!(
                eq.curve_with(0, 0).is_some(),
                "{model:?} has a first editable band"
            );
        }
        check(VirtualA3952, None).await;
        check(VirtualA3947, None).await;
        check(VirtualA3955, None).await;
        check(VirtualA3957, None).await;
        check(VirtualD1202, Some(D1202_SERVICE_ID)).await;
        check(VirtualD1202C, Some(D1202C_SERVICE_ID)).await;
    }
}

//! The AppWindow backend's library: saved equalizer profiles on the existing Equalizer page and saved quick
//! presets on the existing Quick presets page and the overview's preset block.
//!
//! The entries live in the same versioned `ProfileStore` the closed pilot window uses ([`profiles`]), opened after
//! the first-start 1.x import by [`super::open_library`]. The pages are the release window's own: their models are
//! filled from the store and their existing actions map to typed session commands, so a saved profile or preset is
//! applied through the same `ApplyQuickPreset` command the rest of the window uses, never through a second path.
//!
//! An applied preset and a preset matching the current settings are different marks: the applied one lasts for the
//! shown connection, the matching one is the shared client rule on the confirmed snapshot. A lost link keeps the
//! saved entries listed; only the actions are withheld until the session synchronizes again.

use openscl4_models::{
    DeviceState, EQUALIZER_BANDS, EQUALIZER_MAX_GAIN, EQUALIZER_MIN_GAIN, EqualizerSetting,
    ModelDriver,
};
use openscl4_session::{SessionCommand, SessionView};
use openscq30_i18n::Translate;
use openscq30_lib::settings::SettingId;
use slint::{ComponentHandle, Model, ModelRc, VecModel};

use crate::{AppState, AppWindow, EqProfile, PresetCard, PresetItem};

use super::{
    Dispatch, Event,
    app_session::SessionRef,
    audio::{self, Area},
    banner::{BannerBinding, CommandToken, RetryAction},
    commands::{self, End},
    profiles::{self, Current},
};

/// A library command the banner's Retry repeats. It names a saved entry, which is user data, not a device
/// identifier.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum LibraryRequest {
    Preset(String),
    Profile(String),
}

/// The saved profiles and quick presets of the confirmed model, as the existing pages show them.
pub(super) struct LibraryBinding {
    session: SessionRef,
    runtime: tokio::runtime::Handle,
    dispatch: Dispatch,
    banner: BannerBinding,
    epoch: u64,
    generation: u64,
    revision: u64,
    profile_ready: bool,
    connection_ready: bool,
    /// The store contents; a failed first-start import leaves it unavailable, never empty-and-writable.
    library: profiles::Library,
    /// Why the library is unavailable, if it is.
    code: String,
    /// The confirmed model the saved entries belong to.
    model: Option<ModelDriver>,
    /// The last confirmed state, kept through a lost link.
    confirmed: Option<DeviceState>,
    /// The preset the session confirmed as applied on this connection.
    last_applied: Option<String>,
    /// The shape of the saved-profile model last published, so an unchanged library is not rebuilt on every
    /// confirmed snapshot (a rebuilt model would take the focus out of a profile row).
    profiles_fingerprint: String,
    /// The shape of the preset models last published, for the same reason.
    cards_fingerprint: String,
    busy: bool,
    pending: Option<CommandToken>,
    waiting: Option<tokio::task::JoinHandle<()>>,
}

impl LibraryBinding {
    pub(super) fn new(
        store: profiles::Store,
        session: SessionRef,
        runtime: tokio::runtime::Handle,
        dispatch: Dispatch,
        banner: BannerBinding,
    ) -> Self {
        let profiles::Store { library, error } = store;
        Self {
            session,
            runtime,
            dispatch,
            banner,
            epoch: 0,
            generation: 0,
            revision: 0,
            profile_ready: false,
            connection_ready: false,
            library,
            code: error.map_or_else(String::new, |error| error.code()),
            model: None,
            confirmed: None,
            last_applied: None,
            profiles_fingerprint: String::new(),
            cards_fingerprint: String::new(),
            busy: false,
            pending: None,
            waiting: None,
        }
    }

    /// Takes the attempt the window now shows.
    pub(super) fn attach(&mut self, epoch: u64) {
        self.forget_session();
        self.epoch = epoch;
    }

    /// Forgets the previous session before the worker closes it or a new one is opened.
    pub(super) fn detach(&mut self, window: &AppWindow) {
        self.forget_session();
        self.clear_published(window);
    }

    /// Drops the pending wait before the runtime stops.
    pub(super) fn stop(&mut self) {
        self.forget_session();
    }

    fn forget_session(&mut self) {
        self.generation = 0;
        self.revision = 0;
        self.profile_ready = false;
        self.connection_ready = false;
        self.model = None;
        self.confirmed = None;
        self.last_applied = None;
        self.busy = false;
        self.pending = None;
        if let Some(waiting) = self.waiting.take() {
            waiting.abort();
        }
    }

    /// Clears the pages' library models while the next session opens.
    fn clear_published(&mut self, window: &AppWindow) {
        // The next session must publish its models even when its library has the same fingerprints.
        self.profiles_fingerprint.clear();
        self.cards_fingerprint.clear();
        let state = window.global::<AppState>();
        state.set_has_saved_profiles(false);
        state.set_eq_profiles(ModelRc::new(VecModel::default()));
        state.set_eq_name("".into());
        state.set_preset_cards(ModelRc::new(VecModel::default()));
        state.set_presets(ModelRc::new(VecModel::default()));
        state.set_presets_need_both_earbuds(false);
    }

    /// Applies one session snapshot and republishes the saved entries with their marks.
    pub(super) fn apply_view(
        &mut self,
        window: &AppWindow,
        view: &SessionView,
        profile_ready: bool,
    ) {
        self.generation = view.generation;
        self.revision = view.revision;
        self.profile_ready = profile_ready;
        self.connection_ready =
            matches!(view.connection, openscl4_session::ConnectionState::Ready(_));
        self.confirmed = view.last_confirmed;
        self.model = view.last_confirmed.map(|state| state.model);
        self.publish(window);
    }

    /// The library is only usable when the store was read successfully.
    fn available(&self) -> bool {
        self.code.is_empty()
    }

    /// Whether the shown connection admits a typed library command.
    fn write_ready(&self) -> bool {
        self.available()
            && !self.busy
            && self.session.handle().is_some()
            && self.profile_ready
            && self.connection_ready
    }

    /// The confirmed mode and curve, as a new profile or preset saves them.
    fn current(&self) -> Current {
        Current {
            sound_mode: self.confirmed.and_then(DeviceState::sound_mode_setting),
            equalizer: self
                .confirmed
                .and_then(|state| state.equalizer.or(state.equalizer_left)),
        }
    }

    /// Publishes the saved profiles onto the Equalizer page and the saved presets onto the presets page and the
    /// overview's preset block.
    pub(super) fn publish(&mut self, window: &AppWindow) {
        let state = window.global::<AppState>();
        let ready = self.available();
        state.set_has_saved_profiles(ready);
        let Some(model) = self.model else {
            state.set_eq_profiles(ModelRc::new(VecModel::default()));
            state.set_eq_name("".into());
            state.set_preset_cards(ModelRc::new(VecModel::default()));
            state.set_presets(ModelRc::new(VecModel::default()));
            state.set_presets_need_both_earbuds(false);
            return;
        };
        let current = self.current();
        let confirmed = self.confirmed.and_then(|state| state.equalizer);
        let mut matched_profile = String::new();
        let profiles: Vec<EqProfile> = self
            .library
            .profiles(model)
            .into_iter()
            .map(|profile| {
                let in_effect = curve_matches(&profile.volume_adjustments, confirmed.as_ref());
                if in_effect && matched_profile.is_empty() {
                    matched_profile = profile.key.name.clone();
                }
                EqProfile {
                    name: profile.key.name.clone().into(),
                    curve: curve_text(&profile.volume_adjustments),
                    bands: i32::try_from(profile.volume_adjustments.len()).unwrap_or_default(),
                    in_effect,
                    export: false,
                }
            })
            .collect();
        let profiles_fingerprint = profiles
            .iter()
            .map(|profile| {
                format!(
                    "{}:{}:{}:{}:{},",
                    profile.name, profile.curve, profile.bands, profile.in_effect, profile.export
                )
            })
            .collect::<String>();
        if profiles_fingerprint != self.profiles_fingerprint {
            self.profiles_fingerprint = profiles_fingerprint;
            state.set_eq_profiles(ModelRc::new(VecModel::from(profiles)));
        }
        state.set_eq_name(matched_profile.into());

        let one_earbud = self
            .confirmed
            .is_some_and(|state| state.tws_connected == Some(false));
        state.set_presets_need_both_earbuds(one_earbud);
        let applied_now =
            |name: &str| self.connection_ready && self.last_applied.as_deref() == Some(name);
        let cards: Vec<PresetCard> = self
            .library
            .presets(model)
            .into_iter()
            .map(|preset| {
                let enabled: Vec<&openscl4_profiles::QuickPresetField> = preset
                    .fields
                    .iter()
                    .filter(|field| field.is_enabled)
                    .collect();
                let labels: Vec<slint::SharedString> = enabled
                    .iter()
                    .take(3)
                    .map(|field| field_label(&field.setting_id).into())
                    .collect();
                let applied = applied_now(&preset.key.name);
                let matches = self
                    .library
                    .preset_matches(model, &preset.key.name, current);
                PresetCard {
                    name: preset.key.name.clone().into(),
                    status: if applied {
                        2
                    } else if matches {
                        1
                    } else {
                        0
                    },
                    fields: ModelRc::new(VecModel::from(labels)),
                    more: i32::try_from(enabled.len().saturating_sub(3)).unwrap_or_default(),
                    enabled_count: i32::try_from(enabled.len()).unwrap_or_default(),
                    curve: preset_curve(&preset.fields),
                }
            })
            .collect();
        let cards_fingerprint = cards
            .iter()
            .map(|card| {
                format!(
                    "{}:{}:{}:{}:{}:{},",
                    card.name,
                    card.status,
                    card.enabled_count,
                    card.more,
                    card.curve,
                    card.fields
                        .iter()
                        .map(|field| field.to_string())
                        .collect::<Vec<_>>()
                        .join(",")
                )
            })
            .collect::<String>();
        if cards_fingerprint != self.cards_fingerprint {
            self.cards_fingerprint = cards_fingerprint;
            state.set_preset_cards(ModelRc::new(VecModel::from(cards.clone())));
        }
        let items: Vec<PresetItem> = cards
            .iter()
            .map(|card| PresetItem {
                name: card.name.clone(),
                detail: card
                    .fields
                    .iter()
                    .map(|field| field.to_string())
                    .collect::<Vec<_>>()
                    .join(" · ")
                    .into(),
                status: card.status,
                enabled_count: card.enabled_count,
            })
            .collect();
        state.set_presets(ModelRc::new(VecModel::from(items)));
    }

    /// Applies a saved quick preset through the session.
    pub(super) fn apply_preset(&mut self, window: &AppWindow, name: &str) {
        self.apply(window, LibraryRequest::Preset(name.to_owned()), None);
    }

    /// Applies a saved equalizer profile through the session.
    pub(super) fn apply_profile(&mut self, window: &AppWindow, name: &str) {
        self.apply(window, LibraryRequest::Profile(name.to_owned()), None);
    }

    /// Repeats the exact library command the banner belongs to.
    pub(super) fn retry(
        &mut self,
        window: &AppWindow,
        request: LibraryRequest,
        token: CommandToken,
    ) {
        self.apply(window, request, Some(token));
    }

    fn apply(&mut self, window: &AppWindow, request: LibraryRequest, retry: Option<CommandToken>) {
        if !self.write_ready() {
            return;
        }
        let Some(model) = self.model else {
            return;
        };
        let Some(handle) = self.session.handle() else {
            return;
        };
        let (area, name, values) = match &request {
            LibraryRequest::Preset(name) => {
                let Some(values) = self.library.preset_values(model, name) else {
                    return;
                };
                (Area::Presets, name.clone(), values)
            }
            LibraryRequest::Profile(name) => {
                let Some(values) = self.library.profile_values(model, name) else {
                    return;
                };
                (Area::Profiles, name.clone(), values)
            }
        };
        let generation = self.generation;
        let epoch = self.epoch;
        let token = retry.unwrap_or_else(|| {
            self.banner.submit(
                generation,
                match &request {
                    LibraryRequest::Preset(name) => RetryAction::Preset(name.clone()),
                    LibraryRequest::Profile(name) => RetryAction::Profile(name.clone()),
                },
            )
        });
        let waiting = match commands::submit(
            &handle,
            generation,
            SessionCommand::ApplyQuickPreset(values),
            &self.runtime,
            &self.dispatch,
            move |finished| Event::AudioFinished {
                epoch,
                report: audio::Report {
                    area,
                    name: Some(name),
                    generation: finished.generation,
                    revision: finished.revision,
                    end: finished.end,
                },
            },
        ) {
            Ok(waiting) => waiting,
            Err(error) => {
                self.banner
                    .fail(window, token, super::banner::tone_of_dispatch_error(&error));
                return;
            }
        };
        self.busy = true;
        self.pending = Some(token);
        self.waiting = Some(waiting);
    }

    /// Publishes the typed end of one library command.
    pub(super) fn apply_report(&mut self, window: &AppWindow, report: audio::Report) {
        let Some(token) = self.pending.take() else {
            return;
        };
        self.busy = false;
        self.waiting = None;
        if report.generation != self.generation {
            return;
        }
        let tone = tone_of_end(&report.end);
        match tone {
            None => {
                self.banner.succeed(window, token);
                if report.area == Area::Presets
                    && let Some(name) = report.name
                {
                    self.last_applied = Some(name);
                    self.publish(window);
                }
            }
            Some(tone) => self.banner.fail(window, token, tone),
        }
    }

    /// Saves the confirmed mode and curve as a quick preset, or replaces the saved values of an existing name.
    pub(super) fn create_preset(&mut self, window: &AppWindow, name: &str, replace: bool) {
        let Some(model) = self.model else {
            return;
        };
        let Some(existing) = self.existing_preset(model, name) else {
            return;
        };
        if existing {
            if !replace {
                let state = window.global::<AppState>();
                state.set_preset_existing(name.into());
                state.set_preset_create_problem(2);
                return;
            }
            return self.save_preset(window, model, name);
        }
        self.save_preset(window, model, name);
    }

    fn save_preset(&mut self, window: &AppWindow, model: ModelDriver, name: &str) {
        let result = self.library.save_preset(model, name, self.current());
        let state = window.global::<AppState>();
        match result {
            Ok(()) => {
                state.set_creating_preset(false);
                state.set_preset_create_problem(0);
                self.publish(window);
            }
            Err(error) => self.show_store_error(&state, &error),
        }
    }

    /// Deletes a saved quick preset.
    pub(super) fn delete_preset(&mut self, window: &AppWindow, name: &str) {
        let Some(model) = self.model else {
            return;
        };
        match self.library.delete_preset(model, name) {
            Ok(_) => self.publish(window),
            Err(error) => self.show_store_error(&window.global::<AppState>(), &error),
        }
    }

    /// Saves the confirmed curve as an equalizer profile, or replaces an existing name's values.
    pub(super) fn save_profile(&mut self, window: &AppWindow, name: &str, replace: bool) {
        let Some(model) = self.model else {
            return;
        };
        let Some(curve) = self.current().equalizer else {
            return;
        };
        let existing = self
            .library
            .profiles(model)
            .iter()
            .any(|profile| profile.key.name == name);
        let state = window.global::<AppState>();
        if existing && !replace {
            state.set_eq_save_existing(name.into());
            state.set_eq_save_problem(2);
            return;
        }
        match self
            .library
            .save_profile(model, name, &curve.volume_adjustments)
        {
            Ok(()) => {
                state.set_eq_saving(false);
                state.set_eq_save_problem(0);
                self.publish(window);
            }
            Err(error) => self.show_store_error(&state, &error),
        }
    }

    /// Deletes a saved equalizer profile.
    pub(super) fn delete_profile(&mut self, window: &AppWindow, name: &str) {
        let Some(model) = self.model else {
            return;
        };
        match self.library.delete_profile(model, name) {
            Ok(_) => self.publish(window),
            Err(error) => self.show_store_error(&window.global::<AppState>(), &error),
        }
    }

    /// Whether a preset of `name` is already saved for the confirmed model, or `None` when no model is confirmed.
    fn existing_preset(&self, model: ModelDriver, name: &str) -> Option<bool> {
        self.model?;
        Some(
            self.library
                .presets(model)
                .iter()
                .any(|preset| preset.key.name == name),
        )
    }

    /// Shows a store failure with its stable code, so a save that could not be committed is not silent.
    fn show_store_error(&self, state: &AppState<'_>, error: &profiles::LibraryError) {
        let code = error.code();
        tracing::warn!("the profile library could not be written: {code}");
        state.set_error_label(code.into());
        state.set_error_unconfirmed(false);
    }
}

/// The banner tone of a library command's typed end.
fn tone_of_end(end: &End) -> Option<super::banner::FailureTone> {
    match end {
        End::Outcome(outcome) => super::banner::tone_of_outcome(&Ok(outcome.as_ref().clone())),
        End::Command(error) => super::banner::tone_of_outcome(&Err(error.clone())),
    }
}

/// The shared catalog's name of a preset field's setting, so the card's tags are in the app language.
fn field_label(setting_id: &str) -> String {
    setting_id
        .parse::<SettingId>()
        .map_or_else(|_| setting_id.to_owned(), |setting| setting.translate())
}

/// The saved curve as the page's chart path, at the size the existing views draw it.
fn curve_text(gains: &[i16]) -> slint::SharedString {
    let mut padded = [0i16; EQUALIZER_BANDS];
    for (band, gain) in padded.iter_mut().zip(gains) {
        *band = *gain;
    }
    crate::overview::curve(
        &padded,
        EQUALIZER_MIN_GAIN,
        EQUALIZER_MAX_GAIN,
        600.0,
        100.0,
    )
    .into()
}

/// The saved preset's curve, when one of its fields carries the equalizer.
fn preset_curve(fields: &[openscl4_profiles::QuickPresetField]) -> slint::SharedString {
    for field in fields.iter().filter(|field| field.is_enabled) {
        if field.setting_id == "volumeAdjustments"
            && let openscl4_profiles::PresetValue::I16Vec(gains) = &field.value
        {
            return curve_text(gains);
        }
    }
    slint::SharedString::default()
}

/// Whether the saved gains are the confirmed curve, padded to the stored band count.
fn curve_matches(gains: &[i16], confirmed: Option<&EqualizerSetting>) -> bool {
    let Some(confirmed) = confirmed else {
        return false;
    };
    let mut padded = [0i16; EQUALIZER_BANDS];
    for (band, gain) in padded.iter_mut().zip(gains) {
        *band = *gain;
    }
    padded == confirmed.volume_adjustments
}

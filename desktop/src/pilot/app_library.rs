//! The AppWindow backend's library: saved equalizer profiles on the existing Equalizer page and saved quick
//! presets on the existing Quick presets page and the overview's preset block.
//!
//! The entries live in the same versioned `ProfileStore` the closed pilot window uses ([`profiles`]), opened after
//! the first-start 1.x import by [`super::open_library`]. The pages are the release window's own: their models are
//! filled from the store and their existing actions map to typed session commands, so a saved profile or preset is
//! applied through the same `ApplyQuickPreset` command the rest of the window uses, never through a second path.
//!
//! The existing Equalizer page's import and export panels move profiles in and out of that store in the release
//! client's own 1.x file format ([`app_transfer`]): a preview is checked with the shared client rule before a single
//! record is written, so a bad file is a typed note and the library stays as it was. The existing Quick presets page's
//! editor toggles which stored fields a preset applies and reloads a preset's values from the confirmed state while
//! keeping the user's choice of fields; applying writes only the supported enabled fields, and the skipped and
//! partially confirmed fields are published for the page to name.
//!
//! An applied preset and a preset matching the current settings are different marks: the applied one lasts for the
//! shown connection, the matching one is the shared client rule on the confirmed snapshot. A lost link keeps the
//! saved entries listed; only the actions are withheld until the session synchronizes again.

use super::app_preferences::toast;
use std::sync::Arc;

use openscl4_models::{
    DeviceState, EQUALIZER_BANDS, EQUALIZER_MAX_GAIN, EQUALIZER_MIN_GAIN, EqualizerSetting,
    ModelDriver,
};
use openscl4_profiles::QuickPresetRevision;
use openscl4_session::{
    CommandError, ConnectionState, PresetFieldMismatch, QuickPresetValues, SessionCommand,
    SessionView,
};
use openscq30_lib::settings::SettingId;
use slint::{ComponentHandle, Model, ModelRc, VecModel};

use crate::{
    AppState, AppWindow, EqProfile, PresetCard, PresetItem, PresetTarget, ProfileSaveState,
    ToastKind, TransferNote,
    app::tray::{
        TrayNoticeClock, TrayPanelNotice, TrayPanelPreset, TrayPresetField, TrayPresetProgress,
        TrayPresetState, TrayPresetStopReason,
    },
};

use super::{
    Dispatch, Event,
    app_eq::EqBinding,
    app_session::SessionRef,
    app_transfer::{self, ImportPreview},
    audio::{self, Area},
    banner::{BannerBinding, CommandToken, RetryAction},
    commands::{self, End},
    profiles::{self, Current},
};

/// The saved quick preset record a command was admitted for: its model, name, the revision of the stored
/// record and the attempt/connection generation that admitted it.
///
/// The banner's Retry repeats this payload instead of the bare name, so a record edited, overwritten, deleted,
/// recreated or reloaded after the failed attempt, and a device switch or reconnect, cannot turn the stale
/// Retry into an application of different content. The fields are record identity and bookkeeping; the name is
/// user data, never a device identifier.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct PresetRequest {
    pub(super) model: ModelDriver,
    pub(super) name: String,
    pub(super) preset_revision: u64,
    pub(super) generation: u64,
    pub(super) epoch: u64,
}

/// A library command the banner's Retry repeats. It names a saved entry, which is user data, not a device
/// identifier.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum LibraryRequest {
    Preset(PresetRequest),
    Profile(String),
}

pub(super) struct Setup {
    pub(super) store: profiles::Store,
    pub(super) transfer: app_transfer::Setup,
}

/// The saved profiles and quick presets of the confirmed model, as the existing pages show them.
pub(super) struct LibraryBinding {
    session: SessionRef,
    eq: EqBinding,
    runtime: tokio::runtime::Handle,
    dispatch: Dispatch,
    banner: BannerBinding,
    /// The platform dialogs and clipboard of the transfer panels.
    transfer: app_transfer::Setup,
    epoch: u64,
    generation: u64,
    snapshot_revision: u64,
    profile_ready: bool,
    connection_ready: bool,
    /// The store contents; a failed first-start import leaves it unavailable, never empty-and-writable.
    library: profiles::Library,
    config_profiles: Vec<(String, crate::model::legacy::LegacyEqualizerProfile)>,
    /// Why the library is unavailable, if it is.
    code: String,
    /// The confirmed model the saved entries belong to.
    model: Option<ModelDriver>,
    /// The last confirmed state, kept through a lost link.
    confirmed: Option<DeviceState>,
    /// The stored record the session confirmed on this connection, not just its display name.
    last_applied: Option<QuickPresetRevision>,
    /// The shape of the saved-profile model last published, so an unchanged library is not rebuilt on every
    /// confirmed snapshot (a rebuilt model would take the focus out of a profile row).
    profiles_fingerprint: String,
    /// The shape of the preset models last published, for the same reason.
    cards_fingerprint: String,
    /// The profile import waiting for its confirmation, with the text it was previewed from.
    import: Option<ImportPreview>,
    /// The import/export panel's last typed note and its count.
    note: Option<(TransferNote, i32)>,
    /// Saved profiles the user cleared in the export list; every profile starts selected.
    export_unchecked: Vec<String>,
    /// The preset the editor is open for.
    editing: Option<String>,
    /// Keep the version offered for replacement even if another action refreshes the library.
    replacing: Option<PresetTarget>,
    /// How many enabled fields of the edited or last applied preset are outside the pilot's write.
    skipped: i32,
    /// The last preset application stopped before confirming every field.
    partial: bool,
    /// The fields of the stopped application that the confirmed device state carries. The setting ids are stored
    /// without a frozen translation, so publishing in another language localizes them again.
    preset_confirmed: Vec<TrayPresetField>,
    /// The enabled fields of the preset being applied, so a partial stop can name the fields the confirmed
    /// snapshot carries instead of re-reading the saved preset.
    pending_values: Option<QuickPresetValues>,
    /// The saved record's revision when the pending preset application was accepted: a completion that
    /// arrives after that record was changed or replaced must not mark the new record as applied.
    pending_preset_revision: Option<QuickPresetRevision>,
    /// Per-record revisions, bumped when a preset is saved, edited, reloaded or deleted. A request admitted from
    /// an older view carries the old revision, so a replacement under the same name cannot be applied by it.
    preset_revisions: std::collections::HashMap<(String, String), u64>,
    preset_revision_clock: u64,
    /// The tray panel's preset progress: the preset waiting to confirm and the last typed failure or partial stop.
    /// It is updated from the existing preset command's completion, so the panel and the presets page share one
    /// application path and one result.
    tray_presets: TrayPresetProgress,
    busy: bool,
    pending: Option<CommandToken>,
    waiting: Option<tokio::task::JoinHandle<()>>,
}

impl LibraryBinding {
    pub(super) fn new(
        Setup { store, transfer }: Setup,
        session: SessionRef,
        runtime: tokio::runtime::Handle,
        dispatch: Dispatch,
        banner: BannerBinding,
        eq: EqBinding,
        notice_clock: TrayNoticeClock,
    ) -> Self {
        let profiles::Store {
            library,
            error,
            config_profiles,
        } = store;
        Self {
            session,
            eq,
            runtime,
            dispatch,
            banner,
            transfer,
            epoch: 0,
            generation: 0,
            snapshot_revision: 0,
            profile_ready: false,
            connection_ready: false,
            library,
            config_profiles,
            code: error.map_or_else(String::new, |error| error.code()),
            model: None,
            confirmed: None,
            last_applied: None,
            profiles_fingerprint: String::new(),
            cards_fingerprint: String::new(),
            import: None,
            note: None,
            export_unchecked: Vec::new(),
            editing: None,
            replacing: None,
            skipped: 0,
            partial: false,
            preset_confirmed: Vec::new(),
            pending_values: None,
            pending_preset_revision: None,
            preset_revisions: std::collections::HashMap::new(),
            preset_revision_clock: 0,
            tray_presets: TrayPresetProgress::with_clock(notice_clock),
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
        self.snapshot_revision = 0;
        self.profile_ready = false;
        self.connection_ready = false;
        self.model = None;
        self.confirmed = None;
        self.last_applied = None;
        self.import = None;
        self.note = None;
        self.export_unchecked.clear();
        self.editing = None;
        self.replacing = None;
        self.skipped = 0;
        self.partial = false;
        self.preset_confirmed.clear();
        self.pending_values = None;
        self.pending_preset_revision = None;
        self.preset_revisions.clear();
        self.tray_presets.reset();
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
        state.set_eq_export_count(0);
        state.set_eq_legacy(ModelRc::new(VecModel::default()));
        state.set_preset_cards(ModelRc::new(VecModel::default()));
        state.set_presets(ModelRc::new(VecModel::default()));
        state.set_presets_need_both_earbuds(false);
        state.set_transfer_note(TransferNote::None);
        state.set_transfer_count(0);
        if state.get_toast() == ToastKind::Imported {
            state.set_toast(ToastKind::None);
            state.set_toast_count(0);
        }
        state.set_import_items(ModelRc::new(VecModel::default()));
        state.set_importing(false);
        state.set_import_blocked(false);
        Self::dismiss_editor(window);
        state.set_deleting_preset(PresetTarget::default());
        state.set_preset_selection_expired(false);
        state.set_preset_skipped(0);
        state.set_preset_partial(false);
        state.set_preset_confirmed("".into());
    }

    /// Applies one session snapshot and republishes the saved entries with their marks.
    pub(super) fn apply_view(
        &mut self,
        window: &AppWindow,
        view: &SessionView,
        profile_ready: bool,
    ) {
        let generation_changed = view.generation != self.generation;
        self.generation = view.generation;
        self.snapshot_revision = view.revision;
        self.profile_ready = profile_ready;
        self.connection_ready = matches!(view.connection, ConnectionState::Ready(_));
        if !self.connection_ready || generation_changed {
            // A watch receiver can skip the disconnect and see the next Ready directly.
            // Matching values on that link do not establish an application there.
            // Keep the old result available for an interruption notice only until the next request.
            self.busy = false;
            self.last_applied = None;
            self.pending_preset_revision = None;
            self.tray_presets.connection_left_ready();
        }
        self.confirmed = view.last_confirmed;
        self.model = view.last_confirmed.map(|state| state.model);
        self.publish(window);
    }

    /// The tray panel's preset progress for this connection.
    pub(super) fn tray_preset_progress(&self) -> &TrayPresetProgress {
        &self.tray_presets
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

    /// Whether the shown library Retry can actually start an application now. A click the
    /// binding would refuse for a missing session, model or busy command must not spend a fresh
    /// banner submission: the shown failure keeps its Retry until the command can be attempted.
    pub(super) fn retry_ready(&self) -> bool {
        self.write_ready() && self.model.is_some()
    }

    /// The confirmed mode and curve, as a new profile or preset saves them.
    fn current(&self) -> Current {
        Current {
            sound_mode: self.confirmed.and_then(DeviceState::sound_mode_setting),
            ambient_sound_mode: self.confirmed.and_then(|state| {
                state.sound_mode.filter(|&mode| {
                    state.model.capabilities().ambient_sound_mode_write
                        && state.model.supports_ambient_mode(mode)
                })
            }),
            equalizer: self
                .confirmed
                .and_then(|state| state.equalizer.or(state.equalizer_left)),
        }
    }

    /// A snapshot refresh can reveal a new record under the same name even when
    /// a different profile was edited. Only the exact stored revision owns the mark.
    fn preset_state(&self, model: ModelDriver, name: &str, current: Current) -> TrayPresetState {
        let owns_mark = self.connection_ready
            && self.last_applied.as_ref().is_some_and(|applied| {
                applied.key.name == name
                    && self.library.preset_version(model, name).as_ref() == Some(applied)
            });
        self.library
            .preset_status(model, name, current, owns_mark)
            .into()
    }

    /// The saved quick presets as the tray panel's view sees them: the same list, order, shared match rule and
    /// last-applied mark as the release window's preset cards. Only the library and confirmed state are read; no
    /// command, subscription or connection is started. A library showing another model offers no presets.
    pub(super) fn tray_presets(&self, model: ModelDriver) -> Vec<TrayPanelPreset> {
        if self.model != Some(model) {
            return Vec::new();
        }
        let current = self.current();
        self.library
            .presets(model)
            .into_iter()
            .map(|preset| {
                let name = preset.key.name.clone();
                let state = self.preset_state(model, &name, current);
                let revision = self.preset_revision(model, &name);
                // The effective-field rule: only fields the modular apply path actually writes count. An action-only
                // preset, or enabled fields the model cannot write, leave nothing to apply (as the shared
                // `preset_summary` effective fields do for the release window), so the tray offers no write for it.
                let writes_something = self
                    .library
                    .stored_quick_preset_values(model, &name)
                    .is_some_and(|(values, _)| preset_writes_something(&values));
                TrayPanelPreset {
                    key: name.clone(),
                    name,
                    state,
                    enabled: self.write_ready() && writes_something,
                    revision,
                }
            })
            .collect()
    }

    /// The revision of the saved preset `(model, name)` on this library binding: 0 until its record changes.
    fn preset_revision(&self, model: ModelDriver, name: &str) -> u64 {
        self.preset_revisions
            .get(&(
                super::profiles::key_model(model).to_owned(),
                name.to_owned(),
            ))
            .copied()
            .unwrap_or(0)
    }

    /// The request for the saved preset `name` of `model` as this binding holds it now.
    fn preset_request(&self, model: ModelDriver, name: &str) -> PresetRequest {
        PresetRequest {
            model,
            name: name.to_owned(),
            preset_revision: self.preset_revision(model, name),
            generation: self.generation,
            epoch: self.epoch,
        }
    }

    /// Marks a saved preset as changed: its old revision no longer describes the record, and the last-applied
    /// mark cannot survive a change to the record that carries it. Other saved presets keep both.
    fn preset_changed(&mut self, model: ModelDriver, name: &str) {
        // Even saving identical values invalidates the local selection and its pending attempt.
        for mark in [&mut self.last_applied, &mut self.pending_preset_revision] {
            if mark.as_ref().is_some_and(|record| {
                record.key.model == profiles::key_model(model) && record.key.name == name
            }) {
                *mark = None;
            }
        }
        self.preset_revision_clock = self.preset_revision_clock.wrapping_add(1).max(1);
        self.preset_revisions.insert(
            (
                super::profiles::key_model(model).to_owned(),
                name.to_owned(),
            ),
            self.preset_revision_clock,
        );
    }

    /// Any write can refresh the entire library, including changes made by another client.
    /// Invalidate only requests for replaced records and the locally edited selection.
    fn update_library<T>(
        &mut self,
        model: ModelDriver,
        edited_preset: Option<&str>,
        update: impl FnOnce(&mut profiles::Library) -> Result<T, profiles::LibraryError>,
    ) -> Result<T, profiles::LibraryError> {
        let before = self.library.preset_versions(model);
        let result = update(&mut self.library);
        let now = self.library.preset_versions(model);
        let edited = edited_preset.filter(|_| result.is_ok());
        for (name, revision) in before {
            if edited != Some(name.as_str()) && now.get(&name) != Some(&revision) {
                self.preset_changed(model, &name);
            }
        }
        if let Some(name) = edited {
            self.preset_changed(model, name);
        }
        result
    }

    /// Recheck both the selected model and saved names when a button is pressed.
    /// The empty selection is the window's "move all" action.
    fn movable_profiles(&self, model: ModelDriver, selected: &str) -> Vec<(String, Vec<i16>)> {
        if self.config_profiles.is_empty() || !self.available() {
            return Vec::new();
        }
        let Some(eq) = crate::equalizer::core_equalizer(model) else {
            return Vec::new();
        };
        let mut names: Vec<_> = self
            .library
            .profiles(model)
            .into_iter()
            .map(|p| p.key.name.clone())
            .collect();
        let mut offered = Vec::new();
        for (name, profile) in &self.config_profiles {
            let Some(name) = self.library.profile_write_name(model, name) else {
                continue;
            };
            let gains = &profile.volume_offsets;
            if gains.len() != eq.band_hz.len()
                || gains.iter().any(|gain| !(eq.min..=eq.max).contains(gain))
                || !can_move_curve(model, gains)
                || crate::equalizer::existing_name(&names, name).is_some()
            {
                continue;
            }
            names.push(name.to_owned());
            if selected.is_empty() || selected == name {
                offered.push((name.to_owned(), gains.clone()));
            }
        }
        offered
    }

    pub(super) fn migrate_profiles(&mut self, window: &AppWindow, selected: &str) {
        let Some(model) = self.model else { return };
        let Some(eq) = crate::equalizer::core_equalizer(model) else {
            return;
        };
        let entries = self.movable_profiles(model, selected);
        if entries.is_empty() {
            return;
        }
        let profiles = app_transfer::exported_profiles(entries, &eq);
        self.import_profiles(window, model, &profiles);
    }

    /// Publishes the saved profiles onto the Equalizer page and the saved presets onto the presets page and the
    /// overview's preset block.
    pub(super) fn publish(&mut self, window: &AppWindow) {
        let state = window.global::<AppState>();
        let ready = self.available();
        // The transfer and editor panels act on a confirmed model whose curve this client can show; before that
        // there is nothing they could name, so they stay out of the page instead of offering a no-op.
        let model = self
            .model
            .filter(|model| crate::equalizer::core_equalizer(*model).is_some());
        state.set_has_saved_profiles(ready && model.is_some());
        state.set_eq_export_count(0);
        let offered = model
            .map(|model| self.movable_profiles(model, ""))
            .unwrap_or_default();
        let rows = offered
            .into_iter()
            .map(|(name, gains)| EqProfile {
                name_padded: name.trim() != name,
                name: name.into(),
                curve: curve_text(&gains),
                bands: gains.len() as i32,
                in_effect: false,
                export: false,
            })
            .collect();
        if let Some(rows) = crate::models::updated(&state.get_eq_legacy(), rows) {
            state.set_eq_legacy(rows);
        }
        state.set_preset_skipped(self.skipped);
        state.set_preset_partial(self.partial);
        state.set_preset_confirmed(
            self.preset_confirmed
                .iter()
                .map(|field| field.label())
                .collect::<Vec<_>>()
                .join(", ")
                .into(),
        );
        self.publish_transfer(window);
        let Some(model) = model else {
            state.set_eq_profiles(ModelRc::new(VecModel::default()));
            state.set_eq_name("".into());
            state.set_preset_cards(ModelRc::new(VecModel::default()));
            state.set_presets(ModelRc::new(VecModel::default()));
            state.set_presets_need_both_earbuds(false);
            self.publish_editor(window);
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
                    name_padded: profile.key.name.trim() != profile.key.name,
                    name: profile.key.name.clone().into(),
                    curve: curve_text(&profile.volume_adjustments),
                    bands: i32::try_from(profile.volume_adjustments.len()).unwrap_or_default(),
                    in_effect,
                    export: !self.export_unchecked.contains(&profile.key.name),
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
        let selected = profiles.iter().filter(|profile| profile.export).count();
        state.set_eq_export_count(i32::try_from(selected).unwrap_or(i32::MAX));
        if profiles_fingerprint != self.profiles_fingerprint {
            // Recheck the selection only when the profile rows change. The
            // callbacks also validate their own snapshot before any side effect.
            state.set_eq_export_conflict(
                selected > 0
                    && !app_transfer::can_export(
                        &self.export_profiles(model, &self.export_selection(model)),
                    ),
            );
            self.profiles_fingerprint = profiles_fingerprint;
            state.set_eq_profiles(ModelRc::new(VecModel::from(profiles)));
        }
        state.set_eq_name(matched_profile.into());

        let one_earbud = self
            .confirmed
            .is_some_and(|state| state.tws_connected == Some(false));
        state.set_presets_need_both_earbuds(one_earbud);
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
                let status = self.preset_state(model, &preset.key.name, current);
                PresetCard {
                    target: self.preset_target(model, &preset.key.name),
                    status: match status {
                        TrayPresetState::NotApplied => 0,
                        TrayPresetState::MatchesCurrent => 1,
                        TrayPresetState::AppliedLast => 2,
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
                    card.target.token,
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
                name: card.target.name.clone(),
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
        self.publish_editor(window);
    }

    // A session change can dismiss the editor while its Load confirmation is still on top.
    fn dismiss_editor(window: &AppWindow) {
        let state = window.global::<AppState>();
        state.set_loading_preset(false);
        state.set_editing_preset("".into());
        state.set_preset_groups(ModelRc::new(VecModel::default()));
    }

    /// Publishes the editor's rows for the preset whose editor is open, and closes it when it cannot be shown.
    fn publish_editor(&mut self, window: &AppWindow) {
        let state = window.global::<AppState>();
        let Some((model, name)) = self.model.zip(self.editing.clone()) else {
            Self::dismiss_editor(window);
            return;
        };
        let Some(preset) = self.library.preset(model, &name) else {
            // The preset was replaced or removed under the open editor: close it instead of showing stale rows.
            self.editing = None;
            Self::dismiss_editor(window);
            return;
        };
        let words = window.global::<crate::Strings>();
        let (on, off) = (words.get_on(), words.get_off());
        let mut groups = app_transfer::editor_groups(
            preset,
            &self.preset_target(model, &name),
            crate::equalizer::core_equalizer(model).as_ref(),
            on.as_str(),
            off.as_str(),
        );
        // The editor names the stored fields this device cannot write for the edited preset.
        if let Some((_, omitted)) = self.library.stored_quick_preset_values(model, &name) {
            self.skipped = i32::try_from(omitted).unwrap_or(i32::MAX);
        }
        state.set_preset_skipped(self.skipped);
        let current = state.get_preset_groups();
        let same_preset = state.get_editing_preset() == name;
        if same_preset {
            for (group, old) in groups.iter_mut().zip(current.iter()) {
                if group.page == old.page {
                    group.fields = super::dialog_rows::refresh(
                        old.fields,
                        group.fields.iter().collect(),
                        |old, new| old.id == new.id,
                    );
                }
            }
        }
        state.set_editing_preset(name.into());
        state.set_preset_groups(super::dialog_rows::refresh(current, groups, |old, new| {
            same_preset && old.page == new.page
        }));
    }

    /// Publishes the import and export panels' last note.
    fn publish_transfer(&self, window: &AppWindow) {
        let state = window.global::<AppState>();
        let (note, count) = self.note.unwrap_or((TransferNote::None, 0));
        state.set_transfer_note(note);
        state.set_transfer_count(count);
    }

    /// Applies a saved quick preset through the session. Returns whether the session accepted the command.
    pub(super) fn apply_stored_quick_preset(&mut self, window: &AppWindow, name: &str) -> bool {
        let Some(model) = self.model else {
            return false;
        };
        let request = self.preset_request(model, name);
        self.apply(window, LibraryRequest::Preset(request), None)
    }

    /// Applies a saved equalizer profile through the session.
    pub(super) fn apply_equalizer_profile(&mut self, window: &AppWindow, name: &str) {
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

    fn apply(
        &mut self,
        window: &AppWindow,
        request: LibraryRequest,
        retry: Option<CommandToken>,
    ) -> bool {
        if !self.write_ready() {
            return false;
        }
        let Some(model) = self.model else {
            return false;
        };
        let Some(handle) = self.session.handle() else {
            return false;
        };
        if let Some(token) = &retry
            && token.generation() != self.generation
        {
            // A retry of a superseded connection generation never reaches the session; its stale banner (if
            // it is somehow still shown) is dismissed instead.
            self.banner.dismiss_token(window, token);
            return false;
        }
        let (area, name, values, skipped) = match &request {
            LibraryRequest::Preset(preset) => {
                // Re-check the record and its attempt/generation immediately before sending: the saved
                // record may have changed since the failed attempt and the banner's Retry must not apply
                // content the user never selected for retry.
                if preset.model != model
                    || preset.epoch != self.epoch
                    || preset.generation != self.generation
                    || preset.preset_revision != self.preset_revision(model, &preset.name)
                {
                    if let Some(token) = &retry {
                        self.banner.dismiss_token(window, token);
                    }
                    return false;
                }
                let Some((values, skipped)) =
                    self.library.stored_quick_preset_values(model, &preset.name)
                else {
                    if let Some(token) = &retry {
                        self.banner.dismiss_token(window, token);
                    }
                    return false;
                };
                (Area::Presets, preset.name.clone(), values, skipped)
            }
            LibraryRequest::Profile(name) => {
                let Some(values) = self.library.profile_values(model, name) else {
                    if let Some(token) = &retry {
                        self.banner.dismiss_token(window, token);
                    }
                    return false;
                };
                (Area::Profiles, name.clone(), values, 0)
            }
        };
        // The tray panel shows the same application the page does: a preset application, whoever started it, is
        // pending until its typed end, and its result is the one the tray view names.
        let tracked_preset = (area == Area::Presets).then(|| name.clone());
        let tracked_revision = tracked_preset
            .as_deref()
            .and_then(|name| self.library.preset_version(model, name));
        let generation = self.generation;
        let epoch = self.epoch;
        let token = retry.unwrap_or_else(|| {
            self.banner.submit(
                generation,
                match &request {
                    LibraryRequest::Preset(preset) => RetryAction::Preset(preset.clone()),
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
                    snapshot_revision: finished.snapshot_revision,
                    end: finished.end,
                },
            },
        ) {
            Ok(waiting) => {
                if let Some(preset) = &tracked_preset {
                    self.tray_presets.begin(preset);
                    self.tray_presets.set_skipped(skipped);
                }
                waiting
            }
            Err(error) => {
                if let Some(preset) = &tracked_preset {
                    // The command never entered the session queue, so its failure is this attempt's own result.
                    self.tray_presets.begin(preset);
                    self.tray_presets.set_skipped(skipped);
                    self.tray_presets.finish(
                        preset,
                        TrayPanelNotice::CommandFailed,
                        Vec::new(),
                        None,
                        TrayPresetStopReason::Failed,
                    );
                }
                self.banner
                    .fail(window, token, super::banner::tone_of_dispatch_error(&error));
                return false;
            }
        };
        self.busy = true;
        self.waiting = Some(waiting);
        if values.equalizer.is_some() {
            self.eq.begin_curve(window, &token);
        }
        self.pending = Some(token);
        // The page names the fields this application leaves out while the session confirms the rest.
        self.skipped = i32::try_from(skipped).unwrap_or(i32::MAX);
        self.partial = false;
        self.preset_confirmed.clear();
        // A partial stop names the applied fields from this request against the confirmed snapshot the stop
        // carries; nothing is re-read from the store.
        self.pending_values = (area == Area::Presets).then_some(values);
        self.pending_preset_revision = tracked_revision;
        self.publish(window);
        true
    }

    /// Publishes the typed end of one library command.
    pub(super) fn apply_report(&mut self, window: &AppWindow, report: audio::Report) {
        let Some(token) = self
            .pending
            .take_if(|pending| pending.generation() == report.generation)
        else {
            return;
        };
        let requested = self.pending_values.take();
        let requested_revision = self.pending_preset_revision.take();
        self.busy = false;
        self.waiting = None;
        let partial = report.area == Area::Presets && partial_application(&report.end);
        let confirmed_fields = if partial {
            confirmed_preset_fields(&report.end, requested)
        } else {
            Vec::new()
        };
        // The tray panel follows every preset application of this connection, whoever started it. Its typed result
        // is recorded before the generation check: a command of an earlier generation still reports why the
        // pending mark went away, while the applied mark below is not set from stale outcomes.
        if report.area == Area::Presets
            && let Some(name) = report.name.as_deref()
        {
            if tone_of_end(&report.end).is_none() {
                self.tray_presets.succeed(name);
            } else {
                let (notice, unconfirmed_field, reason) =
                    tray_preset_notice(&report.end, requested, partial, &confirmed_fields);
                self.tray_presets.finish(
                    name,
                    notice,
                    confirmed_fields.clone(),
                    unconfirmed_field,
                    reason,
                );
            }
        }
        if report.generation != self.generation {
            return;
        }
        if report.area == Area::Presets {
            // A preset that stopped at a field still carries the fields it confirmed before it; the page says the
            // application was partial instead of claiming it was not applied at all, and names the fields the
            // stop's own confirmed snapshot reports.
            self.partial = partial;
            self.preset_confirmed = confirmed_fields;
        }
        self.eq.finish_curve(window, &token);
        let tone = tone_of_end(&report.end);
        match tone {
            None => {
                self.banner.succeed(window, token);
                if report.area == Area::Presets
                    && let Some(name) = report.name
                {
                    // Even a superseded record's successful application displaced the old mark.
                    // Its replacement cannot inherit that success.
                    self.last_applied = None;
                    if self.connection_ready
                        && let Some(model) = self.model
                        && let Some(record) = requested_revision
                        && self.library.preset_version(model, &name).as_ref() == Some(&record)
                    {
                        self.last_applied = Some(record);
                        toast_preset_applied(window, &name);
                    }
                    self.publish(window);
                }
            }
            Some(tone) => {
                self.banner.fail(window, token, tone);
                // The banner names the preset; the failed field is the more useful cause when it is known. The page
                // publishes the field's subject key, and the catalog words the sentence (#319).
                if let Some(subject) = failed_subject(&report.end) {
                    window
                        .global::<AppState>()
                        .set_error_message(super::banner::failure_message(tone, subject));
                }
                if self.partial {
                    self.publish(window);
                }
            }
        }
    }

    /// Saves the confirmed mode and curve as a quick preset, or replaces the saved values of an existing name.
    pub(super) fn save_quick_preset(&mut self, window: &AppWindow, name: &str, replace: bool) {
        let Some(model) = self.model else {
            return;
        };
        // Use the store's key for collision detection, the write and revision invalidation.
        let Ok(name) = profiles::checked_name(name) else {
            window.global::<AppState>().set_preset_create_problem(1);
            return;
        };
        let state = window.global::<AppState>();
        let current = self.current();
        let expired = replace
            && state.get_preset_create_problem() == 2
            && self.replacing.as_ref() != Some(&self.preset_target(model, name));
        let result = self.update_library(model, Some(name), |library| {
            if expired {
                Err(profiles::LibraryError::UnknownPreset)
            } else if replace {
                library.reload_preset(model, name, current)
            } else {
                library.insert_quick_preset(model, name, current)
            }
        });
        match result {
            Ok(()) => {
                // Open the new preset's editor so the user can adjust the fields included by default.
                if !replace {
                    self.editing = Some(name.to_owned());
                }
                self.replacing = None;
                state.set_creating_preset(false);
                state.set_preset_create_problem(0);
                state.set_preset_selection_expired(false);
                self.publish(window);
            }
            Err(profiles::LibraryError::PresetExists) => {
                self.replacing = Some(self.preset_target(model, name));
                state.set_preset_existing(name.into());
                state.set_preset_create_problem(2);
                self.publish(window);
            }
            Err(profiles::LibraryError::UnknownPreset) => {
                self.replacing = None;
                state.set_creating_preset(false);
                state.set_preset_create_problem(0);
                self.reject_preset_selection(window);
            }
            Err(error) => self.show_store_error(window, &error),
        }
    }

    /// Keep the full-width record and connection versions in Rust. Slint copies this
    /// token with the card or editor row and never parses or rebuilds it.
    fn preset_target(&self, model: ModelDriver, name: &str) -> PresetTarget {
        let Some(stored) = self.library.preset_version(model, name) else {
            return PresetTarget::default();
        };
        let local = self.preset_revision(model, name);
        PresetTarget {
            name: name.into(),
            token: format!(
                "{}:{}:{}:{local}:{}:{name}",
                self.epoch,
                self.generation,
                model.code(),
                stored.revision
            )
            .into(),
        }
    }

    pub(super) fn delete_quick_preset(&mut self, window: &AppWindow, shown: &PresetTarget) {
        self.edit_saved_preset(window, shown, profiles::PresetEdit::Delete);
    }

    fn edit_saved_preset(
        &mut self,
        window: &AppWindow,
        shown: &PresetTarget,
        edit: profiles::PresetEdit,
    ) {
        let name = shown.name.as_str();
        let Some(model) = self.model else {
            self.reject_preset_selection(window);
            return;
        };
        let selected = self
            .library
            .preset_version(model, name)
            .filter(|_| self.connection_ready && *shown == self.preset_target(model, name));

        // The worker can replace a connection before its view reaches the UI thread.
        // Check the live handle again once the store has acquired its mutation lock.
        let generation = self.generation;
        let session = self.session.clone();
        let still_connected = || {
            session.handle().is_some_and(|handle| {
                let views = handle.subscribe();
                let view = views.borrow();
                view.generation == generation
                    && matches!(view.connection, ConnectionState::Ready(device) if device.model == model)
            })
        };
        let result = self.update_library(model, Some(name), |library| match selected {
            Some(record) => library.edit_preset(&record, edit, still_connected),
            None => library
                .refresh()
                .and(Err(profiles::LibraryError::UnknownPreset)),
        });
        match result {
            Ok(()) => {
                if matches!(edit, profiles::PresetEdit::Delete)
                    && self.editing.as_deref() == Some(name)
                {
                    self.editing = None;
                }
                window
                    .global::<AppState>()
                    .set_preset_selection_expired(false);
                self.publish(window);
            }
            Err(profiles::LibraryError::UnknownPreset) => self.reject_preset_selection(window),
            Err(error) => self.show_store_error(window, &error),
        }
    }

    fn reject_preset_selection(&mut self, window: &AppWindow) {
        // A delayed callback can arrive in an already reopened editor. Keep the
        // latest rows visible. publish_editor closes it if its record is gone.
        window
            .global::<AppState>()
            .set_preset_selection_expired(true);
        self.publish(window);
    }

    /// Saves the confirmed curve as an equalizer profile, or replaces an existing name's values.
    pub(super) fn save_equalizer_profile(&mut self, window: &AppWindow, name: &str, replace: bool) {
        let Some(model) = self.model else {
            return;
        };
        let Some(curve) = self.current().equalizer else {
            return;
        };
        let state = window.global::<AppState>();
        if let Some(key) = self.library.profile_write_name(model, name)
            && self
                .library
                .profiles(model)
                .iter()
                .any(|profile| profile.key.name == key)
            && !(replace
                && state.get_eq_save_state() == ProfileSaveState::ConfirmReplace
                && state.get_eq_save_existing().as_str() == key)
        {
            state.set_eq_save_existing(key.into());
            state.set_eq_save_state(ProfileSaveState::ConfirmReplace);
            return;
        }
        // A failed write can reload a different key or curve. A retry must ask again.
        state.set_eq_save_state(ProfileSaveState::Editing);
        state.set_eq_save_existing("".into());
        match self.update_library(model, None, |library| {
            library.save_equalizer_profile(model, name, &curve.volume_adjustments)
        }) {
            Ok(()) => {
                state.set_eq_saving(false);
                self.clear_profile_failure();
                self.publish(window);
            }
            Err(error) => {
                state.set_eq_save_state(if matches!(error, profiles::LibraryError::EmptyName) {
                    ProfileSaveState::EmptyName
                } else {
                    ProfileSaveState::Failed
                });
                self.show_store_error(window, &error);
            }
        }
    }

    /// Deletes a saved equalizer profile.
    pub(super) fn delete_equalizer_profile(&mut self, window: &AppWindow, name: &str) {
        let Some(model) = self.model else {
            return;
        };
        match self.update_library(model, None, |library| {
            library.delete_equalizer_profile(model, name)
        }) {
            Ok(_) => {
                self.clear_profile_failure();
                self.publish(window);
            }
            Err(error) => self.show_store_error(window, &error),
        }
    }

    /// Opens the release window's file dialog and previews the profiles file it names.
    ///
    /// The dialog and the file read block, so they run off the window's thread and dispatch their typed result. A
    /// cancelled dialog dispatches nothing, so the page keeps exactly what it showed.
    pub(super) fn import_file(&mut self) {
        let Some(model) = self.model else {
            return;
        };
        if crate::equalizer::core_equalizer(model).is_none() {
            return;
        }
        let chooser = Arc::clone(&self.transfer.open);
        let epoch = self.epoch;
        let dispatch = self.dispatch.clone();
        self.runtime.spawn(async move {
            let chosen = tokio::task::spawn_blocking(move || chooser()).await;
            let Ok(Some(path)) = chosen else {
                return;
            };
            let result = app_transfer::read_profiles_file(&path);
            dispatch(Event::ProfileTransferFinished {
                epoch,
                report: app_transfer::Report::ImportText(result),
            });
        });
    }

    /// Previews the clipboard's text as a profiles file.
    pub(super) fn import_paste(&mut self, window: &AppWindow) {
        match (self.transfer.clipboard_text)() {
            Some(text) if !text.trim().is_empty() => self.preview_import(window, &text),
            _ => self.set_note(window, TransferNote::ClipboardEmpty, 0),
        }
    }

    /// Publishes the typed end of a file read or write the transfer panel asked for.
    pub(super) fn transfer_report(&mut self, window: &AppWindow, report: app_transfer::Report) {
        match report {
            app_transfer::Report::ImportText(Ok(text)) => self.preview_import(window, &text),
            app_transfer::Report::ImportText(Err(note)) => self.set_note(window, note, 0),
            app_transfer::Report::Exported(Ok((_, count))) => {
                self.set_note(
                    window,
                    TransferNote::FileSaved,
                    i32::try_from(count).unwrap_or(i32::MAX),
                );
                toast(window, ToastKind::FileSaved);
            }
            app_transfer::Report::Exported(Err(note)) => self.set_note(window, note, 0),
        }
    }

    /// Writes the profiles chosen for export to the file the user names.
    pub(super) fn export_file(&mut self) {
        let Some(model) = self.model else {
            return;
        };
        let profiles = self.export_profiles(model, &self.export_selection(model));
        self.save_export(profiles);
    }

    /// Writes one saved profile to the file the user names, whatever its export selection is.
    pub(super) fn export_one(&mut self, name: &str) {
        let Some(model) = self.model else {
            return;
        };
        let profiles = self.export_profiles(model, &[name.to_owned()]);
        self.save_export(profiles);
    }

    /// Copies the profiles chosen for export to the clipboard in the client's own file format.
    pub(super) fn export_copy(&mut self, window: &AppWindow) {
        let Some(model) = self.model else {
            return;
        };
        let profiles = self.export_profiles(model, &self.export_selection(model));
        if !app_transfer::can_export(&profiles) {
            return;
        }
        app_transfer::copy(
            window,
            &self.transfer.set_clipboard_text,
            &app_transfer::export_text(&profiles),
        );
    }

    /// Marks the saved profiles the export panel's checkbox list selects.
    pub(super) fn export_choose(&mut self, window: &AppWindow, name: &str, chosen: bool) {
        let Some(model) = self.model else {
            return;
        };
        let names: Vec<String> = self
            .library
            .profiles(model)
            .iter()
            .map(|profile| profile.key.name.clone())
            .collect();
        match (name, chosen) {
            ("", true) => self.export_unchecked.clear(),
            ("", false) => self.export_unchecked = names,
            (name, true) => self.export_unchecked.retain(|saved| saved != name),
            (name, false) => {
                if !self.export_unchecked.iter().any(|saved| saved == name) {
                    self.export_unchecked.push(name.to_owned());
                }
            }
        }
        self.publish(window);
    }

    /// Opens or closes the preset editor; an empty name closes it.
    pub(super) fn edit_preset(&mut self, window: &AppWindow, name: &str) {
        window
            .global::<AppState>()
            .set_preset_selection_expired(false);
        self.editing = (!name.is_empty()).then(|| name.to_owned());
        self.publish(window);
    }

    /// Enables or disables one stored field in the open preset and commits the store.
    pub(super) fn set_quick_preset_field_enabled(
        &mut self,
        window: &AppWindow,
        shown: &PresetTarget,
        setting_id: &str,
        enabled: bool,
    ) {
        let Ok(setting_id) = setting_id.parse::<SettingId>() else {
            return;
        };
        self.edit_saved_preset(
            window,
            shown,
            profiles::PresetEdit::SetFieldEnabled(setting_id, enabled),
        );
    }

    /// Replaces the open preset's saved values with the confirmed settings, keeping its enabled fields.
    pub(super) fn load_preset(&mut self, window: &AppWindow, name: &str) {
        let Some(model) = self.model else {
            return;
        };
        let current = self.current();
        match self.update_library(model, Some(name), |library| {
            library.reload_preset(model, name, current)
        }) {
            Ok(()) => {
                window
                    .global::<AppState>()
                    .set_preset_selection_expired(false);
                toast(window, ToastKind::PresetLoaded);
                self.publish(window);
            }
            Err(profiles::LibraryError::UnknownPreset) => self.reject_preset_selection(window),
            Err(error) => self.show_store_error(window, &error),
        }
    }

    /// The profiles chosen for export, in the client's own file format.
    fn export_profiles(
        &self,
        model: ModelDriver,
        selected: &[String],
    ) -> Vec<openscq30_lib::client::equalizer::TransferProfile> {
        let Some(equalizer) = crate::equalizer::core_equalizer(model) else {
            return Vec::new();
        };
        app_transfer::exported_profiles(self.library.export_values(model, selected), &equalizer)
    }

    /// The saved profile names the export panel has selected.
    fn export_selection(&self, model: ModelDriver) -> Vec<String> {
        self.library
            .profiles(model)
            .iter()
            .filter(|profile| !self.export_unchecked.contains(&profile.key.name))
            .map(|profile| profile.key.name.clone())
            .collect()
    }

    /// Asks where to save the profiles and writes them off the window's thread.
    fn save_export(&mut self, profiles: Vec<openscq30_lib::client::equalizer::TransferProfile>) {
        if !app_transfer::can_export(&profiles) {
            return;
        }
        let chooser = Arc::clone(&self.transfer.save);
        let epoch = self.epoch;
        let dispatch = self.dispatch.clone();
        self.runtime.spawn(async move {
            let chosen = tokio::task::spawn_blocking(move || chooser()).await;
            let Ok(Some(path)) = chosen else {
                return;
            };
            let count = profiles.len();
            let result =
                app_transfer::write_profiles_file(&path, &profiles).map(|()| (path, count));
            dispatch(Event::ProfileTransferFinished {
                epoch,
                report: app_transfer::Report::Exported(result),
            });
        });
    }

    /// Previews a profiles text and opens the import dialog, or shows why it is not a profiles file.
    fn preview_import(&mut self, window: &AppWindow, text: &str) {
        let Some(model) = self.model else {
            return;
        };
        let equalizer = crate::equalizer::core_equalizer(model);
        let saved_names: Vec<String> = self
            .library
            .profiles(model)
            .iter()
            .map(|profile| profile.key.name.clone())
            .collect();
        match app_transfer::import_preview(text, equalizer.as_ref(), &saved_names) {
            Some(preview) => {
                let state = window.global::<AppState>();
                state.set_import_blocked(preview.blocked);
                state.set_import_items(ModelRc::new(VecModel::from(preview.items.clone())));
                state.set_importing(true);
                self.import = Some(preview);
            }
            None => {
                self.import = None;
                window.global::<AppState>().set_importing(false);
                self.set_note(window, TransferNote::NotProfiles, 0);
            }
        }
    }

    /// Confirms the previewed import: every profile of the file is committed in one store write.
    pub(super) fn confirm_import(&mut self, window: &AppWindow) {
        let Some(preview) = self.import.take() else {
            return;
        };
        let state = window.global::<AppState>();
        if !state.get_importing() {
            return;
        }
        state.set_importing(false);
        if preview.blocked {
            // The file was parsed as profiles but carries a profile the confirmed model cannot take. That is a
            // different cause from "not a profiles file", so it gets its own typed note; nothing is written.
            self.set_note(window, TransferNote::IncompatibleProfiles, 0);
            return;
        }
        let Some(model) = self.model else {
            return;
        };
        self.import_profiles(window, model, &preview.profiles);
    }

    fn import_profiles(
        &mut self,
        window: &AppWindow,
        model: ModelDriver,
        profiles: &[openscq30_lib::equalizer_profiles::TransferProfile],
    ) {
        match self.update_library(model, None, |library| {
            library.import_profiles(model, profiles)
        }) {
            Ok(count) => {
                let count = i32::try_from(count).unwrap_or(i32::MAX);
                self.set_note(window, TransferNote::Imported, count);
                window.global::<AppState>().set_toast_count(count);
                toast(window, ToastKind::Imported);
                self.publish(window);
            }
            Err(error) => self.show_store_error(window, &error),
        }
    }

    /// Shows one transfer note on the import/export panel.
    fn set_note(&mut self, window: &AppWindow, note: TransferNote, count: i32) {
        self.note = Some((note, count));
        self.publish_transfer(window);
    }

    fn clear_profile_failure(&mut self) {
        if matches!(
            self.note,
            Some((TransferNote::ProfileConflict | TransferNote::StoreFailed, _))
        ) {
            self.note = None;
        }
    }

    /// Shows a store failure as a localized transfer note.
    ///
    /// A store refusal is not a device write: the error banner's wording ("the device kept its previous value")
    /// would be false here, and the store's stable code is diagnostics, not user-facing text. The code stays in the
    /// log; the page's transfer note carries the localized message and the store is left as it was.
    fn show_store_error(&mut self, window: &AppWindow, error: &profiles::LibraryError) {
        tracing::warn!("the profile library could not be written: {}", error.code());
        // A refused write may still have refreshed the store from another writer.
        let note = match error {
            profiles::LibraryError::ProfileConflict => TransferNote::ProfileConflict,
            _ => TransferNote::StoreFailed,
        };
        self.note = Some((note, 0));
        self.publish(window);
    }
}

/// The banner tone of a library command's typed end.
fn tone_of_end(end: &End) -> Option<super::banner::FailureTone> {
    match end {
        End::Outcome(outcome) => super::banner::tone_of_outcome(&Ok(outcome.as_ref().clone())),
        End::Command(error) => super::banner::tone_of_outcome(&Err(error.clone())),
        End::Dispatch(error) => Some(super::banner::tone_of_dispatch_error(error)),
    }
}

/// The shared catalog's name of a preset field's setting, so the card's tags are in the app language.
fn field_label(setting_id: &str) -> String {
    app_transfer::field_label(setting_id)
}

/// Whether the typed end of a preset application confirmed only part of the preset.
///
/// The session reports the fields it confirmed before the failing one with the failure, so the window can say that
/// the application was partial instead of claiming it was refused or fully applied.
fn partial_application(end: &End) -> bool {
    matches!(
        end,
        End::Command(CommandError::PresetMismatch { .. } | CommandError::PresetInterrupted { .. })
    )
}

/// The preset fields the confirmed snapshot of a stopped application carries, as localized setting names.
///
/// A partial stop returns the snapshot it confirmed before the field that failed; a field is named here only when
/// that device state reports the requested value. The saved preset is not re-read, so the names describe what the
/// device confirmed, not what the library happens to hold now. An empty list means the stop happened at the first
/// field and nothing was confirmed.
fn confirmed_preset_fields(
    end: &End,
    requested: Option<QuickPresetValues>,
) -> Vec<TrayPresetField> {
    let Some(requested) = requested else {
        return Vec::new();
    };
    let confirmed = match end {
        End::Command(CommandError::PresetMismatch { field, confirmed }) => {
            // A preset applies its mode fields before its curve: a stop at the mode has no confirmed predecessor.
            if matches!(
                field,
                PresetFieldMismatch::SoundMode { .. } | PresetFieldMismatch::AmbientMode { .. }
            ) {
                return Vec::new();
            }
            confirmed
        }
        End::Command(CommandError::PresetInterrupted { confirmed, .. }) => confirmed,
        _ => return Vec::new(),
    };
    let mut fields = Vec::new();
    let mode_confirmed = requested.sound_mode.map_or_else(
        || {
            requested
                .ambient_sound_mode
                .is_some_and(|mode| confirmed.sound_mode == Some(mode))
        },
        |setting| confirmed.sound_mode_setting() == Some(setting),
    );
    if mode_confirmed {
        fields.push(TrayPresetField::new(SettingId::AmbientSoundMode));
    }
    if let Some(curve) = requested.equalizer
        && curve_confirmed(curve, confirmed)
    {
        fields.push(TrayPresetField::new(SettingId::VolumeAdjustments));
    }
    fields
}

/// The tray panel's notice and typed detail of a finished preset application.
///
/// Only a typed partial result (`PresetMismatch` or `PresetInterrupted`) is `PartialPreset`; a mismatch names the
/// field whose read-back differed, an interruption names the first requested field the confirmed snapshot does not
/// carry and whether the unfinished write may have reached the device. Every other failure is `CommandFailed`.
fn tray_preset_notice(
    end: &End,
    requested: Option<QuickPresetValues>,
    partial: bool,
    confirmed: &[TrayPresetField],
) -> (
    TrayPanelNotice,
    Option<TrayPresetField>,
    TrayPresetStopReason,
) {
    if !partial {
        return (
            TrayPanelNotice::CommandFailed,
            None,
            TrayPresetStopReason::Failed,
        );
    }
    let unconfirmed_field = unconfirmed_preset_field(requested, confirmed);
    let reason = match end {
        End::Command(CommandError::PresetInterrupted {
            may_have_written, ..
        }) => TrayPresetStopReason::Interrupted {
            may_have_written: *may_have_written,
        },
        _ => TrayPresetStopReason::NotConfirmed,
    };
    (TrayPanelNotice::PartialPreset, unconfirmed_field, reason)
}

/// The first requested preset field the confirmed fields do not include, in application order: the field the
/// modular session stopped at (it applies sound mode first and the curve second).
fn unconfirmed_preset_field(
    requested: Option<QuickPresetValues>,
    confirmed: &[TrayPresetField],
) -> Option<TrayPresetField> {
    let requested = requested?;
    let is_confirmed = |setting: SettingId| confirmed.iter().any(|field| field.setting == setting);
    if (requested.sound_mode.is_some() || requested.ambient_sound_mode.is_some())
        && !is_confirmed(SettingId::AmbientSoundMode)
    {
        return Some(TrayPresetField::new(SettingId::AmbientSoundMode));
    }
    if requested.equalizer.is_some() && !is_confirmed(SettingId::VolumeAdjustments) {
        return Some(TrayPresetField::new(SettingId::VolumeAdjustments));
    }
    None
}

/// Whether the confirmed snapshot reports the requested curve, in every channel the model confirms.
///
/// The expected channels come from the model, the same expectation the session confirms a write against, so a model
/// whose read-back reports the measured first channel alone confirms without a second channel. A model that writes
/// no curve expects no channel at all, and such an expectation must not report the curve as confirmed.
fn curve_confirmed(curve: EqualizerSetting, confirmed: &DeviceState) -> bool {
    let expected = confirmed.model.equalizer_expected_channels(curve);
    expected.iter().any(Option::is_some) && confirmed.equalizer_matches(expected)
}

/// The field a partial preset application stopped at, named as the banner names a setting.
fn failed_subject(end: &End) -> Option<&'static str> {
    let End::Command(CommandError::PresetMismatch { field, .. }) = end else {
        return None;
    };
    Some(match field {
        PresetFieldMismatch::SoundMode { .. } | PresetFieldMismatch::AmbientMode { .. } => {
            crate::messages::SUBJECT_SOUND_MODE
        }
        PresetFieldMismatch::Equalizer { .. } | PresetFieldMismatch::StereoEqualizer { .. } => {
            crate::messages::SUBJECT_EQUALIZER_BANDS
        }
    })
}

/// The toast of a preset the session confirmed as applied, naming it.
fn toast_preset_applied(window: &AppWindow, name: &str) {
    let state = window.global::<AppState>();
    state.set_toast_name(name.into());
    toast(window, ToastKind::PresetApplied);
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

/// Whether the modular preset path would send at least one field: the pilot counterpart of the effective-field
/// count of the shared `preset_summary`. Duplicate fields collapse to one written value in the conversion, and an
/// action-only or unsupported field leaves every value empty.
fn preset_writes_something(values: &QuickPresetValues) -> bool {
    values.sound_mode.is_some() || values.ambient_sound_mode.is_some() || values.equalizer.is_some()
}

/// The TOML banner offers to move a profile for use on this device. File
/// import and export remain independent of the model's write support.
fn can_move_curve(model: ModelDriver, gains: &[i16]) -> bool {
    model.equalizer_is_writable(openscq30_lib::client::saved_presets::saved_curve(gains))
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn toml_move_requires_a_curve_the_device_accepts() {
        let fractional = [1, 0, 0, 0, 0, 0, 0, 0];
        assert!(!can_move_curve(ModelDriver::A3949, &[0; 8]));
        assert!(!can_move_curve(ModelDriver::A3909, &fractional));
        assert!(can_move_curve(ModelDriver::A3909, &[10; 8]));
        assert!(can_move_curve(ModelDriver::A3954, &fractional));
    }
}

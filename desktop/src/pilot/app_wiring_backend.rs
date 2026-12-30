//! The release-window backend: session and catalog callbacks, page bindings and installed actions.
//!
//! This is a structural split of the parent module. Everything private to `app_wiring` (the `Backend`
//! fields, the device list and the state-publication helpers) is reached through `super`, so the move
//! adds no public surface and changes no behavior.

use openscl4_models::{DeviceState, ModelDriver, SoundModeSetting};
use openscl4_session::{ConnectionState, SessionCommand, SessionView};
use openscl4_transport::RedactedMac;
use openscq30_lib::{client::groups::SettingGroup, settings::SettingId};
use slint::{ComponentHandle, ModelRc, VecModel};

use super::{
    Backend, block_kind, block_supported, clear_confirmed, failure_kind_for_open, failure_message,
    overview_fingerprint, overview_rows, panels_fingerprint, publish_confirmed, publish_connection,
    scale_setting, storage_model, with_backend,
};
use crate::pilot::{
    CLOSE_TIMEOUT, Event, app_catalog,
    app_library::LibraryBinding,
    app_modes,
    app_preferences::{Preferences, Republish},
    app_settings::{CaseFeature, RowEdit},
    app_transfer,
    banner::{self, CommandToken, RetryAction, tone_of_outcome},
    devices::{self, DeviceEntry},
    dialog_rows,
};
use crate::{
    Actions, AppState, AppWindow, Connection as ConnectionView, ControlSide, LayoutBlock,
    LocalizedText, Page, QuickToggle, Strings,
    app::{
        tray::{
            TrayPanelAction, TrayPanelConnection, TrayPanelNotice, TrayPanelNoticeOwner,
            TrayPanelRequest, TrayPanelView, tray_menu_capabilities, tray_menu_view,
        },
        tray_panel_host::TrayPanelHost,
    },
    config::TrayPlatform,
    equalizer::Numbers,
    model::overview::{OverviewBlock, OverviewPreset},
    tray_window::TrayToggle,
};

impl Backend {
    fn window(&self) -> Option<AppWindow> {
        self.window.upgrade()
    }

    /// Whether `view` is at least as new as every session state this window has already
    /// accepted, and records its revision when it is. A watcher snapshot queued before a typed
    /// completion carries an older revision; it must not publish its older confirmed values over
    /// the mode/audio/settings state that completion already applied.
    fn accept_snapshot(&mut self, view: &SessionView) -> bool {
        if view.generation < self.generation {
            return false;
        }
        if view.generation == self.generation && view.revision < self.snapshot_revision {
            return false;
        }
        self.snapshot_revision = view.revision;
        true
    }

    /// Advances the snapshot watermark to the revision on which a typed command of the shown
    /// generation completed. Later stale snapshots cannot roll back the state that outcome carried.
    fn observe_snapshot_revision(&mut self, generation: u64, snapshot_revision: u64) {
        if generation == self.generation && snapshot_revision > self.snapshot_revision {
            self.snapshot_revision = snapshot_revision;
        }
    }

    /// The session publishes its snapshot before resolving a typed result. Its watcher may deliver the event
    /// later, so publish the snapshot already available from the session, subject to the same watermark.
    fn publish_latest_snapshot(&mut self) {
        if let Some(handle) = self.session.handle() {
            let view = handle.subscribe().borrow().clone();
            if self.accept_snapshot(&view) {
                self.publish(&view);
            }
        }
    }

    /// Publishes the catalog and opens the first entry.
    pub(super) fn begin(&mut self) {
        let Some(window) = self.window() else {
            return;
        };
        window
            .global::<AppState>()
            .set_connection(ConnectionView::Connecting);
        self.devices.publish(&window, self.preferences.color());
        if let Some(entry) = self.devices.first() {
            self.open(entry);
        }
    }

    /// Starts one catalog entry through the serialized worker, which closes the previous session first.
    fn open(&mut self, entry: DeviceEntry) {
        self.reset_attempt_views();
        let Some(window) = self.window() else {
            return;
        };
        self.devices.opening(entry.id);
        self.tray_connection = TrayPanelConnection::Connecting;
        // The attempt's views are reset once by `reset_attempt_views`, before this point.
        window
            .global::<AppState>()
            .set_connection(ConnectionView::Connecting);
        self.devices.publish(&window, self.preferences.color());
        self.publish_overview();
        self.publish_panels();
        self.render_tray();
        self.lifecycle.open(self.epoch, entry);
    }

    pub(super) fn on_event(&mut self, event: Event) {
        match event {
            Event::Opening { epoch, entry } => {
                if epoch == self.epoch
                    && let Some(window) = self.window()
                {
                    self.devices.opening(entry.id);
                    self.tray_connection = TrayPanelConnection::Connecting;
                    self.devices.publish(&window, self.preferences.color());
                    self.publish_overview();
                }
            }
            Event::Opened {
                epoch,
                entry,
                handle,
            } => {
                if epoch == self.epoch {
                    self.session.set(handle);
                    self.devices.opening(entry.id);
                    self.settings.attach(epoch);
                    self.library.attach(epoch);
                    self.diagnostics.attach();
                }
            }
            Event::OpenFailed {
                epoch,
                entry,
                error,
            } => {
                if epoch != self.epoch {
                    return;
                }
                self.session.clear();
                let Some(window) = self.window() else {
                    return;
                };
                self.devices.opening(entry.id);
                self.devices.publish(&window, self.preferences.color());
                let speaker = storage_model(entry.model).is_some_and(crate::view::is_speaker);
                let state = window.global::<AppState>();
                state.set_connection(ConnectionView::Failed);
                self.tray_connection = TrayPanelConnection::Failed;
                let kind = failure_kind_for_open(error);
                state.set_failure_message(failure_message(kind, speaker));
                self.publish_overview();
                self.publish_panels();
            }
            Event::ViewChanged { epoch, view } => {
                if epoch == self.epoch && self.accept_snapshot(&view) {
                    self.publish(&view);
                    self.resume_deferred_mode_retry();
                }
            }
            Event::ModeFinished {
                epoch,
                token,
                tone,
                snapshot_revision,
            } => {
                if epoch == self.epoch
                    && let Some(window) = self.window()
                {
                    let generation = token.generation();
                    self.observe_snapshot_revision(generation, snapshot_revision);
                    self.modes.finish_direct_retry(&token);
                    match tone {
                        None => self.banner.succeed(&window, token),
                        Some(tone) => {
                            let applied = self.banner.fail_applied(&window, token, tone);
                            if applied && generation == self.generation {
                                self.retire_unoffered_mode_retry();
                            }
                        }
                    }
                }
            }
            Event::FactoryPresetFinished {
                token,
                tone,
                snapshot_revision,
            } => {
                if token.epoch() == self.epoch
                    && token.generation() == self.generation
                    && let Some(window) = self.window()
                {
                    self.observe_snapshot_revision(token.generation(), snapshot_revision);
                    self.publish_latest_snapshot();
                    self.eq.finish_curve(&window, &token);
                    match tone {
                        None => self.banner.succeed(&window, token),
                        Some(tone) => self.banner.fail(&window, token, tone),
                    }
                }
            }
            Event::AudioFinished { epoch, report } => {
                if epoch == self.epoch
                    && let Some(window) = self.window()
                {
                    let generation = report.generation;
                    let snapshot_revision = report.snapshot_revision;
                    self.observe_snapshot_revision(generation, snapshot_revision);
                    // A typed completion may precede the queued ViewChanged. Read the
                    // already published watch value once, without starting another
                    // watcher. A later settings completion may have advanced the
                    // watermark beyond this report. Use the same accepted snapshot
                    // for modes, preset cards and edits before enabling Retry.
                    if generation == self.generation
                        && crate::pilot::commands::confirmed_state(&report.end).is_some()
                    {
                        self.publish_latest_snapshot();
                    }
                    self.library.apply_report(&window, report);
                    self.resume_deferred_mode_retry();
                    self.publish_overview();
                }
            }
            Event::SettingsFinished { epoch, report } => {
                if epoch == self.epoch
                    && let Some(window) = self.window()
                {
                    self.observe_snapshot_revision(report.generation, report.snapshot_revision);
                    self.settings.apply_report(&window, report);
                    self.publish_panels();
                }
            }
            Event::ReadoutFinished { epoch, report } => {
                if epoch == self.epoch
                    && let Some(window) = self.window()
                {
                    self.settings.apply_readout(report);
                    // The new reports can add a page: the Alarms page exists only once its list is readable, and the
                    // SOUND section follows the catalog a targeted report (LDAC, alarms) fills (#358).
                    let groups = self.settings.page_groups();
                    self.settings.publish(&window);
                    app_modes::publish_sound_pages(
                        &window,
                        self.devices.confirmed.as_ref(),
                        &groups,
                    );
                    self.publish_panels();
                }
            }
            // The comparison stand's panel export reached its end; this window's diagnostics page has its own run
            // and save events below, so this result belongs to the stand and changes nothing here.
            Event::DiagnosticsFinished { .. } => {}
            // The modular diagnostics page: a probe of the running capture, the run's end and the save's end. All
            // three belong to the selection they were submitted for, so one of a replaced selection changes nothing.
            Event::DiagnosticsProbe { report: probe } => {
                self.diagnostics.apply_probe(probe);
                self.publish_panels();
            }
            Event::DiagnosticsRun { report } => {
                self.diagnostics.apply_run(report);
                self.publish_panels();
            }
            Event::DiagnosticsSaved { report } => {
                self.diagnostics.apply_save(report);
                self.publish_panels();
            }
            // A profile import or export the local transfer panels submitted. A result of a superseded open
            // attempt is dropped, exactly like a session result of that attempt.
            Event::ProfileTransferFinished { epoch, report } => {
                if epoch == self.epoch
                    && let Some(window) = self.window()
                {
                    self.library.transfer_report(&window, report);
                    self.publish_overview();
                }
            }
            Event::EqSettled { .. } => {}
            // A tray-panel sound-mode command reached its typed end. Its view can have changed without a session
            // snapshot (an unconfirmed write leaves the connection Ready); the event's render_tray republishes the
            // panel and menu from `tray_panel_view()`.
            Event::TrayModeFinished {
                epoch,
                generation,
                key,
                snapshot_revision,
            } => {
                if epoch == self.epoch && generation == self.generation {
                    self.observe_snapshot_revision(generation, snapshot_revision);
                    tracing::debug!("the tray mode command for {key} finished");
                    if let Some(window) = self.window()
                        && self.modes.tray_finished(&window, generation).is_some()
                    {
                        // The mode page has a new confirmation. Publish it through the same snapshot path so
                        // the tray, preset marks and new saves all see the same confirmed state.
                        self.publish_latest_snapshot();
                    }
                }
            }
            // The Add dialog's results. The dialog owns the request token, so a result of a request it already
            // abandoned (closed, another model, a refresh) changes nothing; a stored record is still returned to
            // the catalog when the write finished after the dialog was closed.
            Event::DiscoveryFinished { token, result } => {
                if let Some(window) = self.window() {
                    let color = self.preferences.color();
                    self.catalog.discovered(&window, color, token, result);
                }
            }
            Event::Paired { token, result } => {
                if let Some(window) = self.window() {
                    let color = self.preferences.color();
                    if let Some(outcome) = self.catalog.paired(&window, color, token, result) {
                        self.catalog_paired(outcome);
                    }
                }
            }
            Event::ForgottenForCatalog => self.catalog_forgotten(),
            Event::RecordRemoved { mac, error } => self.catalog_removed(mac, error),
            // The worker's confirmation that a cancelled attempt or session was released. The window already
            // stopped showing it when it asked, so there is nothing left to change.
            Event::Cancelled => {}
            // The shell stopped showing the icon: only a window the pilot hid into the notification area has nowhere
            // to come back from, so only that window is shown again. A visible, background or hand-minimized window
            // keeps its state and focus. The session is not touched, so the restore never opens a second connection.
            Event::TrayStatus(status) => {
                let lost = self.preferences.apply_tray_status(status);
                if lost && self.hidden_to_tray && !self.exiting {
                    self.show_window();
                }
                // The page says whether the icon is hosted, which decides what closing the window means.
                if let Some(window) = self.window() {
                    self.preferences.publish(&window);
                }
            }
        }
        self.render_tray();
    }

    /// Publishes one session snapshot: connection, confirmed values, device cards, equalizer page, the saved
    /// library, the settlement pages, the overview's blocks and the banner's generation.
    pub(super) fn publish(&mut self, view: &SessionView) {
        let Some(window) = self.window() else {
            return;
        };
        if self.attempt_rejected {
            // The attempt was blocked for answering as another model; its later snapshots cannot change that.
            return;
        }
        // The model is confirmed by the session itself, and the snapshot belongs to the selected record only when
        // the session identified the record's model. Anything else is another device: the record is blocked and
        // none of the state on this attempt is published under it.
        if let Some(actual) = devices::confirmed_model(view)
            && Some(actual) != self.devices.active_model()
        {
            self.reject_attempt(actual);
            return;
        }
        self.generation = view.generation;
        self.tray_connection = tray_connection(&view.connection);
        self.devices.confirmed = view.last_confirmed;
        let profile_ready = matches!(
            &view.connection,
            ConnectionState::Ready(device) if Some(device.model) == self.devices.active_model()
        );
        {
            let state = window.global::<AppState>();
            let expected = self.devices.active_model();
            let speaker = expected
                .and_then(storage_model)
                .is_some_and(crate::view::is_speaker);
            match &view.connection {
                ConnectionState::Ready(device) if Some(device.model) != expected => {
                    // The entry was opened on a device of another model: the session is not the selected profile,
                    // so the card cannot present its values as this entry's confirmed state.
                    state.set_connection(ConnectionView::Failed);
                    state.set_connection_message(crate::messages::empty());
                    state.set_failure_message(crate::messages::connect_unidentified());
                }
                connection => publish_connection(&state, connection, speaker),
            }
            if let Some(confirmed) = view.last_confirmed.as_ref()
                && Some(confirmed.model) == expected
            {
                publish_confirmed(&window, confirmed, self.preferences.color());
            }
        }
        self.devices.publish(&window, self.preferences.color());
        // The library publishes the confirmed profile name first: a device factory preset is not a saved profile,
        // so the equalizer page may then name the confirmed factory preset instead.
        self.settings.apply_view(&window, view, profile_ready);
        self.library.apply_view(&window, view, profile_ready);
        self.eq.publish(&window, view);
        self.modes.publish(&window, view);
        let groups = self.settings.page_groups();
        app_modes::publish_sound_pages(&window, view.last_confirmed.as_ref(), &groups);
        self.publish_overview();
        self.publish_panels();
        self.retire_unoffered_mode_retry();
        self.banner.apply_generation(&window, view.generation);
    }

    /// Ends the attempt whose session identified another model than the selected record.
    ///
    /// The saved record stays blocked: its address answered as a different public code, so this session is not the
    /// saved device and no confirmed state of it may be shown under the record's card. Its transport is released
    /// with the session, and only the next attempt for that record can clear the block.
    fn reject_attempt(&mut self, actual: ModelDriver) {
        let Some(window) = self.window() else {
            return;
        };
        self.attempt_rejected = true;
        // The blocked record is no active target (`devices.block` clears active and confirmed), so the tray shows
        // NoDevice rather than an unreachable Failed. The window keeps the blocked card and its own Connect action
        // for retrying that record.
        self.tray_connection = TrayPanelConnection::NoDevice;
        let expected = self.devices.active_model();
        if let (Some(id), Some(expected)) = (self.devices.active, expected) {
            tracing::warn!(
                "the session identified {} at the saved {} record; the record stays blocked",
                actual.code(),
                expected.code()
            );
            self.devices.block(id, expected, actual);
        }
        // Release the transport of the session that is not the selected record. The worker that opened the session
        // is its only closer: it closes the session and waits until its transport is released, so the window never
        // closes a session it only observes and the next attempt cannot start behind a live transport.
        self.lifecycle.close();
        self.session.clear();
        // The rejected attempt does not go through the next open's reset: retire the banner's epoch now so a
        // late completion of this attempt cannot show its banner or Retry on the blocked Failed view. The next
        // reset advances the backend epoch to this same value, keeping the two in step for the next attempt.
        self.banner.set_epoch(&window, self.epoch + 1);
        self.banner.dismiss(&window);
        self.eq.reset_for_open(&window);
        self.modes.reset_for_open(&window);
        self.settings.detach();
        self.library.detach(&window);
        self.diagnostics.detach();
        clear_confirmed(&window);
        {
            let state = window.global::<AppState>();
            state.set_connection(ConnectionView::Failed);
            state.set_connection_message(crate::messages::empty());
            state.set_failure_message(crate::messages::connect_unidentified());
        }
        self.devices.publish(&window, self.preferences.color());
        self.publish_overview();
        self.publish_panels();
        self.render_tray();
    }

    /// The confirmation a release action may read: only a confirmed state from the shown connection.
    fn window_state(&self) -> Option<AppWindow> {
        self.window()
    }

    /// Publishes the panels of the page the window shows, unless their shape did not change since the last publish.
    fn publish_panels(&mut self) {
        let Some(window) = self.window() else {
            return;
        };
        let state = window.global::<AppState>();
        let page = state.get_page();
        let panels = self.settings.panels(&window, page);
        let fingerprint = panels_fingerprint(&panels);
        if fingerprint != self.panels_fingerprint {
            self.panels_fingerprint = fingerprint;
            state.set_panels(ModelRc::new(VecModel::from(panels)));
        }
        self.publish_diagnostics(&window);
    }

    /// Publishes the diagnostics page's step, probe rows and result words, and whether the device the page shows is
    /// the modular demo responder.
    fn publish_diagnostics(&self, window: &AppWindow) {
        self.diagnostics.publish(window);
        let demo = self.devices.active_entry().is_some_and(|entry| entry.demo);
        window.global::<AppState>().set_diagnostic_demo(demo);
    }

    /// Publishes the overview's blocks in the saved order, keeping only the blocks this backend fills.
    ///
    /// The models are rebuilt only when their shape changes: a confirmed snapshot that leaves the overview as it was
    /// must not replace the scale's slider, because the replaced element would lose the keyboard focus a user is
    /// holding while a write is confirmed.
    fn publish_overview(&mut self) {
        let Some(window) = self.window() else {
            return;
        };
        let state = window.global::<AppState>();
        let localized = window.global::<LocalizedText>();
        let confirmed = self.devices.confirmed;
        let quick = self.quick_toggles(&localized, confirmed.as_ref());
        let layout = self.preferences.layout().clone();
        let wired = self.wired_pages();
        let supported = |block: OverviewBlock| {
            block_supported(block, confirmed.as_ref(), self.library_ready(), &wired)
        };
        let blocks: Vec<OverviewBlock> = layout
            .visible_blocks()
            .into_iter()
            .filter(|block| supported(*block))
            .collect();
        let rows = overview_rows(&blocks, confirmed.as_ref(), &wired, &self.settings);
        let blocks: Vec<LayoutBlock> = layout
            .blocks
            .iter()
            .filter(|(block, _)| supported(*block))
            .map(|(block, visible)| LayoutBlock {
                kind: block_kind(*block),
                visible: *visible,
            })
            .collect();
        let preset = layout
            .preset()
            .and_then(|preset| {
                OverviewPreset::ALL
                    .iter()
                    .position(|known| *known == preset)
            })
            .map_or(-1, |index| index as i32);
        let fingerprint = overview_fingerprint(&rows, &blocks, preset, &state, &quick);
        if fingerprint == self.overview_fingerprint {
            return;
        }
        self.overview_fingerprint = fingerprint;
        state.set_quick_toggle_note(crate::overview::quick_toggle_note(&quick.0).into());
        state.set_quick_toggles(ModelRc::new(VecModel::from(quick.0)));
        state.set_all_toggles(dialog_rows::refresh(
            state.get_all_toggles(),
            quick.1,
            |old, new| old.id == new.id,
        ));
        state.set_overview_rows(ModelRc::new(VecModel::from(rows)));
        state.set_layout_blocks(dialog_rows::refresh(
            state.get_layout_blocks(),
            blocks,
            |old, new| old.kind == new.kind,
        ));
        state.set_layout_preset(preset);
    }

    /// The overview's quick toggles: the on/off settings the confirmed state reports, with the viewer's saved
    /// choice for that model.
    ///
    /// The chosen ids come from the same `quickToggles` entry of the settings document the release window reads and
    /// writes, keyed by the storage spelling of the model, so both cores open the same choice.
    fn quick_toggles(
        &self,
        localized: &LocalizedText,
        confirmed: Option<&DeviceState>,
    ) -> (Vec<QuickToggle>, Vec<QuickToggle>) {
        let Some(confirmed) = confirmed else {
            return (Vec::new(), Vec::new());
        };
        let chosen = storage_model(confirmed.model).and_then(|model| {
            let key: &'static str = model.into();
            self.preferences.quick_toggles(key)
        });
        self.settings.quick_toggles(localized, chosen.as_deref())
    }

    /// Whether the saved library can back the presets block and page.
    fn library_ready(&self) -> bool {
        self.window()
            .is_some_and(|window| window.global::<AppState>().get_has_saved_profiles())
    }

    /// The pages this backend fills that an overview shortcut can open.
    ///
    /// The settings binding publishes the device pages and fills the Sound and effects page from the shared catalog,
    /// the audio binding owns the Equalizer page and the library binding owns the Presets page, so each of those
    /// shortcuts stays a real navigation. The sound-mode page is not filled here: the pilot presents the sound mode
    /// on the Overview itself, so its block keeps its shortcut hidden instead of opening an empty page. The Sound and
    /// effects page is a SOUND-section page since #358, so it is named here instead of coming from the device list.
    fn wired_pages(&self) -> Vec<Page> {
        let mut pages = self.settings.device_pages();
        pages.push(Page::Equalizer);
        pages.push(Page::Presets);
        if self
            .settings
            .page_groups()
            .contains(&SettingGroup::SoundEffects)
        {
            pages.push(Page::Effects);
        }
        pages
    }

    /// The blocks the layout editor lists, in the saved order: the cards this backend fills, as
    /// [`Backend::publish_overview`] filters them for the dialog.
    ///
    /// The dialog's row numbers are positions in this list, while a card's saved position is its index in the full
    /// [`OverviewLayout`](crate::model::overview::OverviewLayout); the two differ by the blocks the current device
    /// does not report, so a row must be mapped to its block before the saved order is changed.
    fn listed_layout_blocks(&self) -> Vec<OverviewBlock> {
        let confirmed = self.devices.confirmed;
        let wired = self.wired_pages();
        self.preferences
            .layout()
            .blocks
            .iter()
            .map(|(block, _)| *block)
            .filter(|block| {
                block_supported(*block, confirmed.as_ref(), self.library_ready(), &wired)
            })
            .collect()
    }

    /// Submits one scale position as a typed sound-mode command and shows its typed result in the existing banner.
    fn set_scale(&mut self, position: i32) {
        let Some(setting) = scale_setting(position) else {
            return;
        };
        self.submit_mode(setting);
    }

    /// The Settings page's theme choice: saved, applied to the window and the system title bar, and the device art
    /// is filled again in the colour the theme draws. The open session is not touched.
    fn set_app_theme(&mut self, index: i32) {
        let Some(window) = self.window() else {
            return;
        };
        if self.preferences.set_theme(&window, index) == Republish::Art {
            self.republish_art();
        }
        self.render_tray();
    }

    /// The Settings page's accent choice: saved and applied to the window's palette. The session is not touched.
    fn set_app_palette(&mut self, index: i32) {
        let Some(window) = self.window() else {
            return;
        };
        let _ = self.preferences.set_palette(&window, index);
        self.render_tray();
    }

    /// The Settings page's content scale: saved and applied to the window. The session is not touched.
    fn set_app_content_scale(&mut self, index: i32) {
        let Some(window) = self.window() else {
            return;
        };
        let _ = self.preferences.set_content_scale(&window, index);
        self.render_tray();
    }

    /// The Settings page's device colour: saved, and the art is filled again in it. The session is not touched.
    fn set_app_device_color(&mut self, index: i32) {
        let Some(window) = self.window() else {
            return;
        };
        if self.preferences.set_device_color(&window, index) == Republish::Art {
            self.republish_art();
        }
        self.render_tray();
    }

    /// The Settings page's one-earbud badge choice: saved and shown at once. The session is not touched.
    fn set_app_badge(&mut self, on: bool) {
        let Some(window) = self.window() else {
            return;
        };
        self.preferences.set_badge(&window, on);
    }

    /// The Settings page's language choice: the release client's live language change. The bundled translation is
    /// selected at once, so Slint re-evaluates every `@tr` binding, and every word the bindings materialized from the
    /// library is filled again in the new language. The open session is not touched.
    fn set_app_language(&mut self, index: i32) {
        let Some(window) = self.window() else {
            return;
        };
        let language = self.preferences.set_language(&window, index);
        self.retranslate(&window, language);
    }

    /// Fills the language-dependent words this backend published again, as the release window's render does after
    /// its language change (its library re-read is this window's typed snapshot, already in hand). Only the text
    /// changes; the session, its generation and every confirmed value stay.
    fn retranslate(&mut self, window: &AppWindow, language: &'static str) {
        let numbers = Numbers {
            comma: crate::model::languages::find(language)
                .is_some_and(|language| language.decimal_comma),
        };
        let color = self.preferences.color();
        self.devices.publish(window, color);
        if let Some(confirmed) = self.devices.confirmed {
            publish_confirmed(window, &confirmed, color);
        }
        self.library.publish(window);
        self.catalog.publish(window, color);
        self.eq.retranslate(window, numbers);
        self.modes.retranslate(window);
        self.publish_overview();
        self.publish_panels();
        self.banner.retranslate(window);
        self.render_tray();
    }

    #[cfg(windows)]
    pub(super) fn poll_windows_tray(&mut self, check: crate::app::tray::WindowsTrayCheck) {
        if let Some((status, retry)) = self.preferences.tray_mut().poll_windows(check) {
            self.on_event(Event::TrayStatus(status));
            if retry {
                self.preferences.tray_mut().retry_windows_registration();
            }
        }
    }

    /// The Settings page's notification-area icon: shown or taken away at once, without touching the session.
    fn set_app_tray(&mut self, on: bool) {
        let Some(window) = self.window() else {
            return;
        };
        if !on && self.hidden_to_tray && !self.exiting {
            self.show_window();
        }
        self.preferences.set_tray(&window, on);
        self.render_tray();
    }

    /// One section of the notification area's menu: kept with the other saved settings.
    fn set_app_tray_item(&mut self, index: i32, on: bool) {
        let Some(window) = self.window() else {
            return;
        };
        self.preferences.set_tray_item(&window, index, on);
        self.retire_unoffered_mode_retry();
        self.render_tray();
    }

    /// Whether closing the window keeps the app in the notification area: saved and used by the close rule at once.
    fn set_app_close_to_tray(&mut self, on: bool) {
        let Some(window) = self.window() else {
            return;
        };
        self.preferences.set_close_to_tray(&window, on);
        self.render_tray();
    }

    /// Opens the home-screen layout editor; the saved order it changes is published by the layout actions.
    fn edit_layout(&mut self) {
        let Some(window) = self.window() else {
            return;
        };
        self.preferences.edit_layout(&window);
    }

    /// Shows or hides one home-screen block and saves the order.
    ///
    /// `index` is the row the layout editor lists; the block it names is changed at its position in the full saved
    /// order, past the blocks the device does not have.
    fn layout_visible(&mut self, index: i32, visible: bool) {
        let Ok(index) = usize::try_from(index) else {
            return;
        };
        let Some(block) = self.listed_layout_blocks().get(index).copied() else {
            return;
        };
        self.preferences.layout_visible(block, visible);
        self.publish_overview();
    }

    /// Moves one home-screen block and saves the order.
    ///
    /// The two rows are mapped to the blocks they list, and the move happens between those blocks' positions in the
    /// full saved order.
    fn layout_move(&mut self, index: i32, delta: i32) {
        let (Ok(from), Ok(to)) = (usize::try_from(index), usize::try_from(index + delta)) else {
            return;
        };
        let listed = self.listed_layout_blocks();
        let (Some(from), Some(to)) = (listed.get(from).copied(), listed.get(to).copied()) else {
            return;
        };
        if self.preferences.layout_move(from, to) {
            self.publish_overview();
        }
    }

    /// Replaces the home screen with a ready-made set and saves it.
    fn layout_use(&mut self, preset: i32) {
        if self.preferences.layout_use(preset) {
            self.publish_overview();
        }
    }

    /// Chooses whether one on/off setting is a quick toggle of the overview.
    ///
    /// The choice is saved in the settings document's own `quickToggles` entry for the confirmed model, in the
    /// order the viewer picked, so the release window and the pilot share one list. The ids are filtered through
    /// the shared client rule, so a setting the confirmed device does not report is never saved.
    fn choose_toggle(&mut self, id: &str, on: bool) {
        let Some(confirmed) = self.devices.confirmed else {
            return;
        };
        let Some(model) = storage_model(confirmed.model) else {
            return;
        };
        let key: &'static str = model.into();
        let available = self.settings.quick_toggle_ids();
        let chosen = self.preferences.quick_toggles(key);
        let mut ids = crate::model::quick_toggles::quick_toggle_ids(chosen.as_deref(), &available);
        ids.retain(|other| other != id);
        if on && available.contains(&id) {
            ids.push(id.to_string());
        }
        self.preferences.set_quick_toggles(key, ids);
        self.publish_overview();
    }

    pub(super) fn system_theme_changed(&mut self, dark: bool) {
        if self.preferences.system_theme_changed(dark) {
            self.refresh_appearance();
        }
    }

    pub(super) fn refresh_appearance(&mut self) {
        if let Some(window) = self.window() {
            self.preferences.apply_presentation(&window);
            self.republish_art();
            self.render_tray();
        }
    }

    /// Opens a link in the system's browser, as the release window's About panel does.
    fn open_uri(&mut self, uri: &str) {
        Preferences::open_uri(uri);
    }

    /// Keeps the system title bar on the saved theme, for the platform that calls this after each round of events.
    pub(super) fn keep_title_bar(&mut self) {
        let Some(window) = self.window() else {
            return;
        };
        self.preferences.keep_title_bar(&window);
    }

    /// Fills the device cards, the device hero and the overview again after the saved appearance changed the art.
    fn republish_art(&mut self) {
        let Some(window) = self.window() else {
            return;
        };
        let color = self.preferences.color();
        self.devices.publish(&window, color);
        if let Some(confirmed) = self.devices.confirmed {
            publish_confirmed(&window, &confirmed, color);
        }
        self.publish_overview();
    }

    /// Dismisses the shown banner; the request it belonged to is abandoned.
    fn dismiss_error(&mut self) {
        if let Some(window) = self.window() {
            self.banner.dismiss(&window);
        }
    }

    /// Repeats the command the shown banner belongs to, while it is still relevant to the shown connection.
    fn retry(&mut self) {
        let Some(window) = self.window() else {
            return;
        };
        if window.global::<AppState>().get_connection() != ConnectionView::Connected {
            return;
        }
        let Some(action) = self.banner.retry_action(self.generation) else {
            // The connection is already live. A late click on a retired command
            // banner must not reopen it or start another session.
            return;
        };
        if matches!(action, RetryAction::Mode(_) | RetryAction::ModeSelection(_))
            && self.modes.retry_waiting()
        {
            // A mode command is still pending (or a Retry waits behind a pending preset): repeating the
            // click is a no-op and must not advance the shown banner's submission identity before the
            // pending command's own typed result arrives.
            return;
        }
        if matches!(action, RetryAction::Preset(_) | RetryAction::Profile(_))
            && !self.library.retry_ready()
        {
            // The library cannot admit an application while a previous command is in flight or
            // the session is not ready. Do not advance the shown failure's submission identity
            // for a click that would be refused and never produce a typed result of its own.
            return;
        }
        let Some(token) = self.banner.retry(self.generation) else {
            return;
        };
        match token.action() {
            RetryAction::Mode(setting) => {
                let _ =
                    self.modes
                        .retry(&window, app_modes::ModeRequest::SoundMode(setting), token);
                self.render_tray();
            }
            RetryAction::ModeSelection(request) => {
                // A failed tray selection repeats through the same pending identity as the original tray
                // selection, independently of which command family currently owns the tray notice slot. The
                // exact request stored in the banner token is submitted; a stale, already-confirmed or no
                // longer offered mode is dismissed before any frame.
                if let Some(key) = request.tray_key()
                    && self.modes.owns_tray_retry(key)
                {
                    let _ = self.retry_failed_tray_mode(&window, request, token);
                } else {
                    let _ = self.modes.retry(&window, request, token);
                }
                self.render_tray();
            }
            RetryAction::Equalizer(setting) => self.eq.retry(&window, setting, token),
            RetryAction::FactoryPreset(setting) => self.eq.retry_factory(&window, setting, token),
            RetryAction::Setting(request) => self.settings.retry(&window, request, token),
            RetryAction::Preset(name) => {
                self.library.retry(
                    &window,
                    super::app_library::LibraryRequest::Preset(name),
                    token,
                );
                // A retried application makes the library busy immediately; republish the tray
                // panel/menu now so its preset controls show the disabled state concurrently.
                self.render_tray();
            }
            RetryAction::Profile(name) => {
                self.library.retry(
                    &window,
                    super::app_library::LibraryRequest::Profile(name),
                    token,
                );
                self.render_tray();
            }
        }
    }

    /// Repeats a failed tray mode selection from the main window's banner while preserving the exact
    /// command and tray pending identity. The tray panel's current notice owner does not gate this Retry.
    fn retry_failed_tray_mode(
        &mut self,
        window: &AppWindow,
        request: app_modes::ModeRequest,
        token: CommandToken,
    ) -> bool {
        let Some(key) = request.tray_key() else {
            return false;
        };
        let view = self.tray_panel_view();
        if view.pending_mode.is_some() {
            // This failed mode selection (or another mode command) is already pending: a second Retry is a
            // no-op and must not start another command.
            return false;
        }
        let Some(panel_request) = view.admit_mode_retry(key) else {
            self.modes.abandon_retry(window, token, request);
            return false;
        };
        if view.pending_preset.is_some() {
            // Do not queue behind the preset in the session: show the retry as pending on both surfaces
            // and revalidate it when the preset's own typed end settles the confirmed state.
            return self.modes.defer_tray_retry(
                window,
                request,
                token,
                panel_request,
                key.to_owned(),
                self.epoch,
            );
        }
        self.modes.retry_tray_mode(
            window,
            request,
            token,
            panel_request,
            key.to_owned(),
            self.epoch,
        )
    }

    /// Revalidates a main-window mode Retry that was clicked while a preset was pending. The preset's
    /// typed end (or the reconnect snapshot that dropped its pending progress) makes it eligible; a
    /// still-pending preset leaves it waiting. Both events re-render the tray at their end.
    fn resume_deferred_mode_retry(&mut self) {
        let Some(window) = self.window() else {
            return;
        };
        if self.tray_panel_view().pending_preset.is_some() {
            return;
        }
        let _ = self.modes.resume_deferred_retry(&window);
    }

    /// Clears a failed mode Retry when its tile is no longer offered by the current confirmed state or
    /// tray settings. A pending command keeps its own typed completion.
    fn retire_unoffered_mode_retry(&mut self) {
        let Some(window) = self.window() else {
            return;
        };
        let view = self.tray_panel_view();
        if view.connection != TrayPanelConnection::Ready {
            // A reconnecting or disconnected view disables every mode only because the link is not current;
            // its tiles are still offered once Ready returns, and the mode result owns its pending notice.
            return;
        }
        let offered: Vec<String> = view
            .modes
            .into_iter()
            .filter(|mode| mode.enabled)
            .map(|mode| mode.key)
            .collect();
        if let Some(key) = self
            .modes
            .retire_unoffered_tray_retry(|key| offered.iter().any(|candidate| candidate == key))
        {
            self.banner
                .clear_mode_selection(&window, self.generation, &key);
        }
    }

    /// Opens the catalog entry a card names. The worker closes the current session before the new one opens.
    fn connect(&mut self, mac: &str) {
        let Some(entry) = self.devices.entry_for_card(mac) else {
            return;
        };
        // A live card offers Open, not Connect; a repeated Connect from a stale tree is a no-op, not a reconnect.
        if self.devices.active == Some(entry.id)
            && self.window().is_some_and(|window| {
                window.global::<AppState>().get_connection() == ConnectionView::Connected
            })
        {
            return;
        }
        self.open(entry);
    }

    /// Opens the active entry again, or the first one when nothing is selected.
    pub(super) fn reopen(&mut self) {
        let Some(entry) = self.devices.active_entry().or_else(|| self.devices.first()) else {
            return;
        };
        self.open(entry);
    }

    /// The window's Add device action: the release client's own dialog over the app's catalog path.
    fn open_add_device(&mut self) {
        let Some(window) = self.window() else {
            return;
        };
        self.catalog.open(&window, self.preferences.color());
        window.global::<AppState>().set_add_step(0);
    }

    /// The dialog's model search and kind chip.
    fn filter_models(&mut self, query: &str, kind: i32) {
        let Some(window) = self.window() else {
            return;
        };
        self.catalog
            .filter(&window, self.preferences.color(), query, kind);
    }

    /// The dialog's model choice: the window moves to its paired-device step and the platform discovery starts.
    fn choose_model(&mut self, code: &str) {
        let Some(window) = self.window() else {
            return;
        };
        let known = crate::view::find_model(code).is_some();
        self.catalog.choose(&window, self.preferences.color(), code);
        if known {
            window.global::<AppState>().set_add_step(1);
        }
    }

    /// The dialog's Refresh: the platform's paired devices of the chosen model are listed again.
    fn refresh_paired(&mut self) {
        let Some(window) = self.window() else {
            return;
        };
        self.catalog.refresh(&window, self.preferences.color());
    }

    /// The dialog's paired-device choice: the record is written into the app's catalog.
    fn pair(&mut self, handle: &str) {
        let Some(window) = self.window() else {
            return;
        };
        self.catalog.pair(&window, self.preferences.color(), handle);
    }

    /// The dialog's demo-mode switch.
    ///
    /// The pilot's catalog opens saved records through its transport and presents the virtual entry as its demo
    /// device, so a saved demonstration record would be a record this window could never open: the dialog does not
    /// offer the choice, and a stale tree asking for it writes no record. The release window keeps its own mode.
    fn set_demo(&mut self, demo: bool) {
        if demo {
            tracing::debug!("the pilot's catalog has no demo transport; no record was written");
        }
    }

    /// A catalog write finished: the new card appears and the device opens, as the release window does after
    /// pairing. A model the modular core cannot open stays a card with its reason and is not claimed as connected.
    fn catalog_paired(&mut self, outcome: app_catalog::PairOutcome) {
        let Some(window) = self.window() else {
            return;
        };
        let id = self.devices.add_record(&outcome.record);
        let color = self.preferences.color();
        if !outcome.open {
            self.devices.publish(&window, color);
            return;
        }
        match id.and_then(|id| self.devices.entry(id)) {
            Some(entry) => self.open(entry),
            None => {
                self.devices.publish(&window, color);
                self.publish_overview();
            }
        }
    }

    /// The Forget confirmation.
    ///
    /// The record's session and transport belong to the one worker: when it owns this record, the worker closes
    /// and releases them first and only then may the catalog write remove the record. A record whose session the
    /// worker does not hold (another entry is active, or nothing is) is removed at once.
    fn forget(&mut self, card: &str) {
        let Some(target) = self.devices.target_for_card(card) else {
            return;
        };
        let Some(mac) = self.devices.saved_mac(target) else {
            return;
        };
        if self.devices.owns_session(target) {
            self.pending_forget = Some(mac);
            self.clear_session_view();
            self.lifecycle.forget();
        } else {
            self.catalog.remove_record(mac);
        }
    }

    /// The worker released the forgotten record's session: the catalog write may remove the record now.
    fn catalog_forgotten(&mut self) {
        let Some(mac) = self.pending_forget.take() else {
            return;
        };
        self.catalog.remove_record(mac);
    }

    /// The catalog path removed a saved record, or refused with its typed cause.
    ///
    /// A failed write leaves the card in place: the record is still in the catalog, so the window must not pretend
    /// it was removed.
    fn catalog_removed(&mut self, mac: RedactedMac, error: Option<app_catalog::CatalogFailure>) {
        if let Some(error) = error {
            tracing::warn!("the catalog could not remove a saved record: {error:?}");
            return;
        }
        if self.devices.remove_by_mac(mac).is_none() {
            return;
        }
        let Some(window) = self.window() else {
            return;
        };
        self.devices.publish(&window, self.preferences.color());
        self.publish_overview();
        self.publish_panels();
        self.render_tray();
    }

    /// The window's Cancel and Disconnect: the one worker drops a running discovery or closes the open session, and
    /// every event still in flight for the shown attempt is stale, so a late result cannot make the window
    /// connected. The selected record stays in the catalog, so its card's Connect opens it again.
    fn release_session(&mut self) {
        self.clear_session_view();
        self.lifecycle.cancel(self.epoch);
    }

    /// Drops every view of the attempt that is ending: its epoch, its session and the pages that showed it.
    fn reset_attempt_views(&mut self) {
        self.epoch += 1;
        self.generation = 0;
        self.snapshot_revision = 0;
        self.attempt_rejected = false;
        self.tray_connection = TrayPanelConnection::NoDevice;
        // A tray mode selection of the previous target or connection cannot be sent or confirmed any more.
        self.modes.clear_tray();
        self.session.clear();
        self.devices.confirmed = None;
        let Some(window) = self.window() else {
            return;
        };
        // A new attempt epoch invalidates every token of the previous target: its late completion can no
        // longer show a banner or make Retry repeat the previous device's command on this one.
        self.banner.set_epoch(&window, self.epoch);
        self.banner.dismiss(&window);
        self.eq.reset_for_open(&window);
        self.settings.detach();
        self.library.detach(&window);
        self.diagnostics.detach();
        clear_confirmed(&window);
    }

    /// Clears every view of the active attempt; the worker is asked separately to let go of its session.
    fn clear_session_view(&mut self) {
        self.reset_attempt_views();
        self.tray_connection = if self.devices.active_entry().is_some() {
            TrayPanelConnection::Disconnected
        } else {
            TrayPanelConnection::NoDevice
        };
        let Some(window) = self.window() else {
            return;
        };
        {
            let state = window.global::<AppState>();
            state.set_connection(ConnectionView::Off);
            state.set_connection_message(crate::messages::empty());
        }
        let color = self.preferences.color();
        self.devices.publish(&window, color);
        self.publish_overview();
        self.publish_panels();
        self.render_tray();
    }

    /// A device page's toggle, or a typed device setting.
    ///
    /// The settings this binding builds itself keep their own handlers; every other row id is a shared-catalog
    /// setting, and the catalog entry that published the row translates the toggle into its typed command.
    fn set_toggle(&mut self, id: &str, on: bool) {
        let Some(window) = self.window() else {
            return;
        };
        match id {
            "ldac" => self.settings.set_ldac(&window, on),
            "atmospheric" => {
                self.settings
                    .set_case_feature(&window, CaseFeature::Atmospheric, on);
            }
            "remoteCamera" => {
                self.settings
                    .set_case_feature(&window, CaseFeature::RemoteCamera, on);
            }
            "findDevice" => {
                self.settings
                    .set_case_feature(&window, CaseFeature::FindDevice, on);
            }
            "caseSpatialAudio" | "spatialAudio" => {
                self.settings
                    .set_case_feature(&window, CaseFeature::CaseSpatialAudio, on);
            }
            "dualConnections" => self.settings.set_dual_connections(&window, on),
            _ => self
                .settings
                .write_setting(&window, id, RowEdit::Toggle(on)),
        }
        self.publish_panels();
    }

    fn set_sound_mode(&mut self, index: i32) {
        if let Some(window) = self.window() {
            self.modes.set_sound_mode(&window, index);
            // A main-window mode choice can displace a deferred tray request or banner.
            self.render_tray();
        }
    }

    /// A device page's select row.
    fn set_option(&mut self, id: &str, index: i32) {
        let Some(window) = self.window() else {
            return;
        };
        // A select event must never bypass the tile visibility and offer checks.
        if id == "ambientSoundMode" {
            return;
        }
        if self.modes.try_set_submode(&window, id, index) {
            self.render_tray();
            return;
        }
        let Ok(selected) = usize::try_from(index) else {
            return;
        };
        if id == "caseLanguage" {
            self.settings.set_case_language(&window, selected);
        } else {
            self.settings
                .write_setting(&window, id, RowEdit::Option(index));
        }
        self.publish_panels();
    }

    /// A device page's range, hue or time row.
    fn set_number(&mut self, id: &str, value: i32) {
        let Some(window) = self.window() else {
            return;
        };
        self.settings
            .write_setting(&window, id, RowEdit::Number(value));
        self.publish_panels();
    }

    /// A device page's action row or a remembered source's Forget button.
    fn press(&mut self, id: &str) {
        let Some(window) = self.window() else {
            return;
        };
        match id {
            "resetButtonsToDefault" => self.settings.reset_buttons(&window),
            _ => self.settings.write_setting(&window, id, RowEdit::Press),
        }
        self.publish_panels();
    }

    /// Starts the diagnostics page's read-only run.
    fn start_diagnostics(&mut self) {
        self.diagnostics.start();
        self.publish_panels();
    }

    /// Drops the diagnostics page's running capture and returns to its device step.
    fn cancel_diagnostics(&mut self) {
        self.diagnostics.cancel();
        self.publish_panels();
    }

    /// Writes the diagnostics page's reviewed archive to the file the user chooses.
    fn save_diagnostics(&mut self) {
        self.diagnostics.save();
        self.publish_panels();
    }

    /// Opens the prefilled issue of the reviewed diagnostics run; nothing is sent or opened without this action.
    fn open_diagnostics_issue(&mut self) {
        self.diagnostics.open_issue();
    }

    /// Returns the diagnostics page to its device step with no result.
    fn restart_diagnostics(&mut self) {
        self.diagnostics.restart();
        self.publish_panels();
    }

    /// Writes the review step's optional note for the next archive.
    fn set_diagnostics_note(&mut self, note: &str) {
        self.diagnostics.set_note(note);
    }

    /// The Forget button of one remembered source, by its position in the published list.
    fn remove_item(&mut self, id: &str, index: i32) {
        let peers: &'static str = SettingId::DualConnectionsDevices.into();
        if id != peers {
            return;
        }
        let Some(window) = self.window() else {
            return;
        };
        self.settings.forget_source(&window, index);
        self.publish_panels();
    }

    /// The Controls page's earbud side.
    fn set_side(&mut self, side: ControlSide) {
        let Some(window) = self.window() else {
            return;
        };
        let state = window.global::<AppState>();
        if !state.get_has_sides() {
            return;
        }
        state.set_controls_side(side);
        self.publish_panels();
    }

    /// Shows a saved page and fills its panels.
    fn navigate(&mut self, page: Page) {
        let Some(window) = self.window() else {
            return;
        };
        window.global::<AppState>().set_page(page);
        // The diagnostics page owns the session's opt-in frame capture while it is shown; another page stops it. A
        // run or save in flight keeps its capture until it publishes, so the export contains what it recorded.
        if page == Page::Diagnostics {
            self.diagnostics.enter_page();
        } else {
            self.diagnostics.leave_page();
        }
        self.publish_panels();
    }

    fn library(&mut self) -> &mut LibraryBinding {
        &mut self.library
    }

    fn submit_mode(&mut self, setting: SoundModeSetting) {
        if let Some(token) = self.modes.take_deferred_retry_token() {
            if let Some(window) = self.window() {
                // The main window's new scale choice is newer than a Retry waiting behind a pending preset.
                self.banner.abandon_token(&window, &token);
            }
            self.render_tray();
        }
        let Some(handle) = self.session.handle() else {
            return;
        };
        let generation = self.generation;
        let token = self.banner.submit(generation, RetryAction::Mode(setting));
        match handle.dispatch_in_generation(SessionCommand::SetSoundMode(setting), generation) {
            Ok(pending) => {
                let dispatch = self.dispatch.clone();
                let epoch = token.epoch();
                self.runtime.spawn(async move {
                    let (result, snapshot_revision) =
                        pending.wait_with_admission_and_revision().await;
                    dispatch(Event::ModeFinished {
                        epoch,
                        token,
                        tone: tone_of_outcome(&result),
                        snapshot_revision,
                    });
                });
            }
            Err(error) => {
                if let Some(window) = self.window() {
                    self.banner
                        .fail(&window, token, banner::tone_of_dispatch_error(&error));
                }
                tracing::debug!("the pilot refused the sound-mode command: {error:?}");
            }
        }
    }

    /// The user closed the window. While the notification area hosts the icon the app and its session stay there;
    /// otherwise the app ends and [`stop`] closes the session once the event loop returns.
    pub(super) fn close_requested(&mut self) {
        if self.preferences.tray_mut().can_hide() {
            // Only a window the platform actually hid is in the notification area. A failed hide leaves the app on
            // screen, and a tray report has nothing to restore.
            if self.hide_window() {
                self.hidden_to_tray = true;
            }
        } else {
            self.quit();
        }
    }

    /// Takes the window off screen without touching the session. Returns whether the platform hid it.
    fn hide_window(&self) -> bool {
        let Some(window) = self.window() else {
            return false;
        };
        match window.hide() {
            Ok(()) => true,
            Err(error) => {
                tracing::warn!("could not hide the pilot window: {error}");
                false
            }
        }
    }

    /// Shows the window on the last confirmed snapshot the bindings published, without opening a connection.
    pub(super) fn show_window(&mut self) {
        self.hide_tray_panel();
        let Some(window) = self.window() else {
            return;
        };
        self.hidden_to_tray = false;
        (self.present)(&window);
    }

    /// Hides the tray panel if it exists; an error is logged and does not stop the main-window path.
    fn hide_tray_panel(&mut self) {
        if let Some(host) = &self.tray_panel
            && let Err(err) = host.hide()
        {
            tracing::warn!("could not hide the tray panel: {err}");
        }
    }

    /// Releases the panel window at Quit or shutdown.
    fn release_tray_panel(&mut self) {
        if let Some(host) = self.tray_panel.take()
            && let Err(err) = host.hide()
        {
            tracing::warn!("could not hide the tray panel on release: {err}");
        }
    }

    /// Creates the one panel host on first use. The closures route panel callbacks back into this backend.
    fn ensure_tray_panel(&mut self) -> bool {
        if self.tray_panel.is_some() {
            return true;
        }
        match TrayPanelHost::new(
            Box::new(|action| with_backend(|backend| backend.on_tray_panel_action(action))),
            Box::new(|| with_backend(Self::show_window)),
        ) {
            Ok(host) => {
                self.tray_panel = Some(host);
                true
            }
            Err(err) => {
                tracing::warn!("could not create the tray panel: {err}");
                false
            }
        }
    }

    /// A left click on the tray icon on Windows: toggle the single panel at the cursor. Every other platform and a
    /// missing hosted tray keep the previous behaviour of showing the main window. Any panel error falls back to it.
    pub(super) fn toggle_tray_panel(&mut self) {
        #[cfg(windows)]
        if !self.preferences.tray().hosted()
            && let Some(status) = self.preferences.tray_mut().observe_windows()
            && status.registered
        {
            self.on_event(Event::TrayStatus(status));
        }
        if TrayPlatform::current() != TrayPlatform::Windows || !self.preferences.tray().hosted() {
            self.show_window();
            return;
        }
        if !self.ensure_tray_panel() {
            self.show_window();
            return;
        }
        self.render_tray();
        let outcome = self.tray_panel.as_ref().map(|host| {
            let outcome = host.toggle_at_cursor();
            (outcome, host.take_fallback_needed())
        });
        match outcome {
            // A synchronous confirmed width clamp already hid the panel and recorded the fallback for this caller:
            // the backend is still borrowed here, so it presents the main window directly instead of re-entering
            // with_backend.
            Some((_, true)) => self.show_window(),
            Some((
                Ok(TrayToggle::Shown(_) | TrayToggle::Hidden(_) | TrayToggle::IgnoredFocusRace),
                false,
            )) => {}
            Some((Err(err), false)) => {
                tracing::warn!("could not toggle the tray panel: {err}");
                self.show_window();
            }
            None => self.show_window(),
        }
    }

    /// Routes one action from the panel's Slint unit through the existing W5/W6 session paths and republishes the
    /// panel afterwards. The view is read fresh at the moment of the click; no request is cached across edits.
    fn on_tray_panel_action(&mut self, action: TrayPanelAction) {
        match action {
            TrayPanelAction::Open => {
                self.show_window();
                return;
            }
            TrayPanelAction::Quit => {
                self.quit();
                return;
            }
            TrayPanelAction::Connect => self.tray_menu_connect(),
            TrayPanelAction::Retry => self.tray_panel_retry(),
            TrayPanelAction::ChooseMode(key) => {
                let view = self.tray_panel_view();
                if let Some(request) = view.admit(TrayPanelAction::ChooseMode(key)) {
                    let _ = self.tray_choose_mode(request);
                }
            }
            TrayPanelAction::ApplyStoredQuickPreset(key) => {
                let _ = self.tray_apply_stored_quick_preset(&key);
            }
        }
        self.render_tray();
    }

    /// Retry from the panel: only the panel's own failed sound-mode selection on a ready link, or the connection
    /// retry of a failed link through the existing reopen path. A preset failure never offers this action.
    fn tray_panel_retry(&mut self) {
        let view = self.tray_panel_view();
        if !view.can_retry {
            return;
        }
        match view.connection {
            TrayPanelConnection::Ready => {
                let _ = self.tray_retry();
            }
            TrayPanelConnection::Failed => self.reopen(),
            _ => {}
        }
    }

    /// The native menu's Connect item: only a view that offers the connection action (or the failure retry the same
    /// item has always re-opened) reaches the existing reopen path, which closes any previous session first.
    pub(super) fn tray_menu_connect(&mut self) {
        let view = self.tray_panel_view();
        let failed_retry =
            view.connection == TrayPanelConnection::Failed && view.can_retry && !view.busy();
        if view.accepts(&TrayPanelAction::Connect) || failed_retry {
            self.reopen();
        }
    }

    /// The native menu's sound-mode item. The position is resolved through the stable keys the menu published last,
    /// then that key is admitted from a fresh view; a reordered or shortened list never redirects a stale click.
    pub(super) fn tray_menu_choose_mode(&mut self, index: i32) {
        let Ok(index) = usize::try_from(index) else {
            return;
        };
        let Some(key) = self.tray_menu_modes.get(index).cloned() else {
            return;
        };
        let view = self.tray_panel_view();
        if let Some(request) = view.admit(TrayPanelAction::ChooseMode(key)) {
            let _ = self.tray_choose_mode(request);
        }
        self.render_tray();
    }

    /// The native menu's quick-preset item: the menu passes the saved name; the key is resolved from the fresh
    /// view and applied through W6's key-addressed path at click time.
    pub(super) fn tray_menu_apply_stored_quick_preset(&mut self, name: &str) {
        let view = self.tray_panel_view();
        let Some(preset) = view
            .presets
            .iter()
            .find(|preset| preset.enabled && preset.name == name)
        else {
            return;
        };
        let key = preset.key.clone();
        let _ = self.tray_apply_stored_quick_preset(&key);
        self.render_tray();
    }

    /// The native menu's LDAC item on platforms that keep it. The menu is only populated when the confirmed state
    /// reports LDAC, and the W4 visibility rule already hides the row on Windows.
    pub(super) fn tray_menu_set_ldac(&mut self, on: bool) {
        let view = self.tray_panel_view();
        if !TrayPlatform::current().offers_ldac()
            || !view.is_current()
            || view.busy()
            || self
                .devices
                .confirmed
                .and_then(|state| state.ldac)
                .is_none()
        {
            return;
        }
        self.set_toggle("ldac", on);
        self.render_tray();
    }

    /// Publishes the shared panel view to the notification-area menu, the panel window and the W4 visibility flags.
    /// A confirmed model makes the menu a device menu instead of "no devices"; the connection stage is shown while a
    /// session is opened or recovered.
    fn render_tray(&mut self) {
        // The Windows panel is created once from the first hosted icon, before the first click needs its settled
        // layout; a recreated icon reuses the same host.
        if TrayPlatform::current() == TrayPlatform::Windows
            && self.preferences.tray().hosted()
            && self.tray_panel.is_none()
        {
            let _ = self.ensure_tray_panel();
        }
        let Some(window) = self.window() else {
            return;
        };
        let view = self.tray_panel_view();
        let ldac = self.devices.confirmed.and_then(|state| state.ldac);
        let capabilities = tray_menu_capabilities(&view, ldac.is_some());
        let visibility = self.preferences.tray_visibility(capabilities);
        let menu_view = tray_menu_view(&view, self.preferences.settings().tray_items.airplane_mode);
        self.tray_menu_modes = if visibility.modes {
            menu_view
                .modes
                .iter()
                .filter(|mode| mode.enabled)
                .map(|mode| mode.key.clone())
                .collect()
        } else {
            Vec::new()
        };
        #[cfg(test)]
        {
            use crate::app::tray::TrayPresetState;
            self.tray_menu_presets = menu_view
                .presets
                .iter()
                .map(|preset| {
                    (
                        preset.name.clone(),
                        preset.enabled,
                        preset.state == TrayPresetState::AppliedLast,
                    )
                })
                .collect();
        }
        let battery_line = battery_line(&view, &window);
        self.preferences.tray_mut().apply_visibility(visibility);
        let mut menu_visibility = visibility;
        if view.busy() {
            menu_visibility.ldac = false;
        }
        self.preferences
            .tray_mut()
            .show_menu(&menu_view, menu_visibility, &battery_line, ldac);
        let Some(host) = &self.tray_panel else {
            return;
        };
        if !self.preferences.tray().hosted()
            && let Err(err) = host.hide()
        {
            tracing::warn!("could not hide the tray panel without a hosted tray icon: {err}");
        }
        host.render(
            &view,
            visibility,
            self.preferences.presentation(),
            self.preferences.settings(),
        );
    }

    /// The shared tray-panel view of the active target, built from the session's confirmed snapshot, the library and
    /// the current attempt stage. It reads only the state the window already has: no subscription, poll or
    /// connection is started. The stamp carries the attempt epoch and session generation, so an action admitted
    /// before a target switch or a new connection generation is rejected even for two devices of one model.
    pub(super) fn tray_panel_view(&self) -> TrayPanelView {
        let stamp = crate::app::tray::TrayPanelStamp::new(self.epoch, self.generation);
        let Some(entry) = self.devices.active_entry() else {
            return TrayPanelView {
                stamp,
                ..TrayPanelView::default()
            };
        };
        let model = storage_model(entry.model);
        let mut view = TrayPanelView {
            device_name: model
                .map_or_else(|| entry.model.code().to_owned(), crate::view::model_name),
            art: model.and_then(crate::view::model_art),
            connection: self.tray_connection,
            can_connect: self.tray_connection == TrayPanelConnection::Disconnected,
            can_retry: self.tray_connection == TrayPanelConnection::Failed,
            stamp,
            ..TrayPanelView::default()
        };
        let live = self.tray_connection == TrayPanelConnection::Ready;
        if !matches!(
            self.tray_connection,
            TrayPanelConnection::Connecting | TrayPanelConnection::NoDevice
        ) && let Some(confirmed) = self
            .devices
            .confirmed
            .filter(|state| state.model == entry.model)
        {
            let (name, art) = crate::app::tray_panel::state_name_art(&confirmed);
            view.device_name = name;
            view.art = art;
            view.batteries = crate::app::tray_panel::batteries_from_state(&confirmed);
            let (modes, mode_index) = crate::app::tray_panel::modes_from_state(&confirmed, live);
            view.modes = modes;
            view.mode_index = mode_index;
            view.presets = self.library.tray_presets(entry.model);
        }
        let (pending_mode, notice, mode_sequence) = self.modes.tray_feedback();
        let progress = self.library.tray_preset_progress();
        let preset_sequence = progress.sequence();
        view.pending_mode = pending_mode;
        view.pending_preset = progress.pending().map(str::to_owned);
        view.preset_skipped = progress.skipped();
        view.preset_result = progress.result().cloned();
        // Both notice producers stamp their changes from the one shared clock. The later sequence owns the
        // view's single notice slot; a success or a new selection that clears a notice is an event too, so an
        // older result of the other family cannot come back after it was replaced.
        let mut mode_owns_notice = false;
        if preset_sequence > mode_sequence {
            view.notice_sequence = preset_sequence;
            if let Some(result) = progress.result() {
                view.notice = result.notice;
                view.notice_owner = Some(TrayPanelNoticeOwner::Preset);
                view.preset_result = Some(result.clone());
            }
        } else if mode_sequence > preset_sequence {
            view.notice_sequence = mode_sequence;
            if notice != TrayPanelNotice::None {
                view.notice = notice;
                view.notice_owner = Some(TrayPanelNoticeOwner::Mode);
                mode_owns_notice = true;
            }
        }
        crate::app::tray_panel::apply_airplane_mode_visibility(
            &mut view,
            self.preferences.settings().tray_items.airplane_mode,
        );
        // Ready offers Retry only for the panel's own failed sound-mode selection whose notice is shown and
        // whose tile is still offered (a hidden Airplane Mode tile has no retryable panel action). A preset
        // result never offers it. A failed connection keeps its reconnect retry (`can_retry` above).
        view.can_retry |= live
            && self.preferences.settings().tray_items.modes
            && mode_owns_notice
            && self.modes.tray_retry_key().is_some_and(|key| {
                view.modes
                    .iter()
                    .any(|mode| mode.enabled && mode.key == key)
            });
        view
    }

    /// Handles a mode choice admitted from the tray panel view.
    ///
    /// The request's stamp and action are checked against the current view again, so an action admitted for
    /// another target, attempt or connection generation is never sent. The stable key is resolved against the
    /// confirmed state through [`app_modes::ModesBinding`] and dispatched to the one session in the shown
    /// generation; a stale, busy, disabled or already confirmed selection sends no frame. Returns whether the
    /// request was accepted.
    pub(super) fn tray_choose_mode(&mut self, request: TrayPanelRequest) -> bool {
        let Some(window) = self.window() else {
            return false;
        };
        let view = self.tray_panel_view();
        if view.stamp != request.stamp {
            // An action of a previous target or connection generation: reject it without touching the current view.
            return false;
        }
        if view.busy() {
            // Another selection is already waiting for its confirmation; a second click changes nothing.
            return false;
        }
        if !view.accepts(&request.action) {
            // The same view no longer offers the action (the link closed or the mode became unavailable): refuse
            // before any frame and show the failure.
            self.modes.tray_refused();
            return false;
        }
        self.modes.choose_tray_mode(&window, request, self.epoch)
    }

    /// Repeats the failed tray mode selection from the panel's notice as a fresh request of the current view.
    ///
    /// The key comes from the tray failure recorded by [`app_modes::ModesBinding`], never from the window's
    /// banner: another command's failure cannot make the panel retry a different command. The request is admitted
    /// again from the current view, so a Retry after a reconnect uses the new generation's stamp; while the retry
    /// is pending a second call sends nothing. Returns whether a retry was started.
    pub(super) fn tray_retry(&mut self) -> bool {
        let view = self.tray_panel_view();
        if view.connection != TrayPanelConnection::Ready || view.busy() || !view.can_retry {
            return false;
        }
        let Some(key) = self.modes.tray_retry_key() else {
            return false;
        };
        let Some(request) = view.admit(TrayPanelAction::ChooseMode(key)) else {
            return false;
        };
        let Some(window) = self.window() else {
            return false;
        };
        self.modes
            .repeat_tray_selection(&window, request, self.epoch)
    }

    /// Applies the saved quick preset with the stable `key` from the tray panel through the one session the window
    /// already uses: the same [`LibraryBinding::apply_stored_quick_preset`] the Presets page calls. The key is admitted against
    /// the current view, so a removed or renamed preset, another target's stamp or a busy view sends no command.
    /// It is called at the moment of the click and resolves the key against the current record, so a preset replaced
    /// under the same name is read fresh. Returns whether the existing path accepted the application.
    pub(super) fn tray_apply_stored_quick_preset(&mut self, key: &str) -> bool {
        let Some(request) = self
            .tray_panel_view()
            .admit(TrayPanelAction::ApplyStoredQuickPreset(key.to_owned()))
        else {
            return false;
        };
        self.tray_apply_stored_quick_preset_request(&request)
    }

    /// Applies the preset of a request admitted from an earlier view; a slot of the current view no longer offering
    /// the same key for the same target/attempt stamp is refused before any command reaches the session.
    ///
    /// The request carries the target/attempt stamp and the stable key, not the preset's content: prefer
    /// [`Self::tray_apply_stored_quick_preset`] with the key at click time and do not cache a request across edits. A request
    /// obtained right before this call is admitted against the current record, including a replaced preset of the
    /// same name.
    pub(super) fn tray_apply_stored_quick_preset_request(
        &mut self,
        request: &TrayPanelRequest,
    ) -> bool {
        let view = self.tray_panel_view();
        if !view.still_admits(request) || !view.accepts(&request.action) {
            return false;
        }
        let TrayPanelAction::ApplyStoredQuickPreset(key) = &request.action else {
            return false;
        };
        let Some(preset) = view
            .presets
            .iter()
            .find(|preset| preset.key == *key && preset.enabled)
        else {
            return false;
        };
        let Some(window) = self.window() else {
            return false;
        };
        self.library
            .apply_stored_quick_preset(&window, &preset.name)
    }

    /// Ends the app from the notification area's Quit item: the icon goes, then the event loop, after which [`stop`]
    /// closes the session and waits for the transport to be released. An explicit quit is not a hide into the
    /// notification area, so a late tray report cannot bring the window back.
    pub(super) fn quit(&mut self) {
        if self.exiting {
            return;
        }
        self.exiting = true;
        self.hidden_to_tray = false;
        self.release_tray_panel();
        self.preferences.tray_mut().remove();
        self.hide_window();
        (self.end_event_loop)();
    }

    pub(super) fn shutdown(mut self) {
        if let Some(window) = self.window() {
            self.banner.dismiss(&window);
            self.eq.stop();
            self.settings.stop();
            self.library.stop();
            self.diagnostics.stop();
            window
                .global::<AppState>()
                .set_connection(ConnectionView::Off);
        }
        self.release_tray_panel();
        self.preferences.tray_mut().remove();
        self.session.clear();
        // The lifecycle worker closes the session and waits for its transport release; the window's runtime stops
        // after it, so no session task outlives the process's window.
        self.lifecycle.shutdown(&self.runtime);
        self.runtime.shutdown_timeout(CLOSE_TIMEOUT);
    }

    /// Installs a headless panel host whose callbacks route through this backend, for the routing tests.
    #[cfg(test)]
    pub(super) fn install_test_tray_panel(
        &mut self,
    ) -> std::rc::Rc<crate::app::tray_panel_host::test_support::FakeTrayPanelSurface> {
        let (host, surface) = crate::app::tray_panel_host::test_support::headless_host_with(
            Box::new(|action| with_backend(|backend| backend.on_tray_panel_action(action))),
            Box::new(|| with_backend(Self::show_window)),
        );
        self.tray_panel = Some(host);
        surface
    }

    /// A strong handle to the headless panel's wrapper so a test can invoke its user callbacks.
    #[cfg(test)]
    pub(super) fn tray_panel_window_for_test(
        &self,
    ) -> Option<crate::tray_panel_window_ui::TrayPanelWindow> {
        self.tray_panel.as_ref().map(|host| host.panel())
    }

    /// A clone of the injected host so a test can invoke the asynchronous W2 callbacks outside the backend borrow.
    #[cfg(test)]
    pub(super) fn tray_panel_host_for_test(&self) -> Option<TrayPanelHost> {
        self.tray_panel.clone()
    }
}

/// Answers the window's callbacks from the backend.
pub(super) fn install_actions(window: &AppWindow, clipboard: app_transfer::ClipboardWriter) {
    let actions = window.global::<Actions>();

    window
        .global::<AppState>()
        .set_system_settings_available(crate::system_settings::available());
    actions.on_open_system_settings(|page| {
        if let Err(err) = crate::system_settings::open(page) {
            tracing::warn!("could not open the system's {page:?} settings: {err}");
        }
    });
    actions.on_navigate(|page| with_backend(|backend| backend.navigate(page)));
    {
        let weak = window.as_weak();
        actions.on_set_side(move |side| {
            let _ = weak;
            with_backend(|backend| backend.set_side(side));
        });
    }
    actions.on_dismiss_error(|| with_backend(Backend::dismiss_error));
    actions.on_set_scale(|position| with_backend(|backend| backend.set_scale(position)));
    actions.on_retry(|| with_backend(Backend::retry));
    actions.on_connect(|mac| with_backend(|backend| backend.connect(mac.as_str())));
    // The device page's actions this backend installs (#301): Cancel and Disconnect release the one session through
    // the worker, the catalog's Add dialog runs discovery and the record write through the modular catalog path,
    // and Forget releases the record's session before removing its record.
    actions.on_cancel_connect(|| with_backend(Backend::release_session));
    actions.on_disconnect(|| with_backend(Backend::release_session));
    actions.on_open_add_device(|| with_backend(Backend::open_add_device));
    actions.on_filter_models(|query, kind| {
        with_backend(|backend| backend.filter_models(query.as_str(), kind));
    });
    actions.on_choose_model(|code| with_backend(|backend| backend.choose_model(code.as_str())));
    actions.on_set_demo(|demo| with_backend(|backend| backend.set_demo(demo)));
    actions.on_refresh_paired(|| with_backend(Backend::refresh_paired));
    actions.on_pair(|handle, _name| with_backend(|backend| backend.pair(handle.as_str())));
    actions.on_forget(|mac| with_backend(|backend| backend.forget(mac.as_str())));
    actions.on_set_toggle(|id, on| with_backend(|backend| backend.set_toggle(id.as_str(), on)));
    actions
        .on_choose_toggle(|id, on| with_backend(|backend| backend.choose_toggle(id.as_str(), on)));
    actions.on_set_sound_mode(|index| with_backend(|backend| backend.set_sound_mode(index)));
    actions.on_set_option(|id, index| {
        with_backend(|backend| backend.set_option(id.as_str(), index));
    });
    actions.on_set_number(|id, value| {
        with_backend(|backend| backend.set_number(id.as_str(), value));
    });
    actions.on_press(|id| with_backend(|backend| backend.press(id.as_str())));
    actions.on_remove_item(|id, index| {
        with_backend(|backend| backend.remove_item(id.as_str(), index));
    });
    actions.on_apply_stored_quick_preset(|name| {
        with_backend(|backend| {
            if let Some(window) = backend.window_state() {
                backend
                    .library()
                    .apply_stored_quick_preset(&window, name.as_str());
            }
            backend.render_tray();
        });
    });
    actions.on_save_quick_preset(|name, replace| {
        with_backend(|backend| {
            if let Some(window) = backend.window_state() {
                backend
                    .library()
                    .save_quick_preset(&window, name.as_str(), replace);
            }
            backend.render_tray();
        });
    });
    actions.on_delete_quick_preset(|selection| {
        with_backend(|backend| {
            if let Some(window) = backend.window_state() {
                backend.library().delete_quick_preset(&window, &selection);
            }
            backend.render_tray();
        });
    });
    actions.on_save_equalizer_profile(|name, replace| {
        with_backend(|backend| {
            if let Some(window) = backend.window_state() {
                backend
                    .library()
                    .save_equalizer_profile(&window, name.as_str(), replace);
            }
        });
    });
    actions.on_delete_equalizer_profile(|name| {
        with_backend(|backend| {
            if let Some(window) = backend.window_state() {
                backend
                    .library()
                    .delete_equalizer_profile(&window, name.as_str());
            }
        });
    });
    actions.on_apply_equalizer_profile(|name| {
        with_backend(|backend| {
            if let Some(window) = backend.window_state() {
                backend
                    .library()
                    .apply_equalizer_profile(&window, name.as_str());
            }
            // The library is busy while the profile applies; an already shown tray panel/menu
            // must stop offering quick presets immediately, not only after the next session event.
            backend.render_tray();
        });
    });

    // The app's own Settings page: its choices are saved with the release client's own configuration and applied
    // without touching the one open session (`app_preferences`).
    actions.on_set_app_theme(|index| with_backend(|backend| backend.set_app_theme(index)));
    actions.on_set_palette(|index| with_backend(|backend| backend.set_app_palette(index)));
    actions.on_set_mode_view(|index| {
        with_backend(|backend| {
            if let Some(window) = backend.window()
                && window.global::<AppState>().get_app_mode_view_applies()
            {
                backend.preferences.set_mode_view(&window, index);
                backend.modes.retranslate(&window);
            }
        });
    });
    actions.on_set_content_scale(|index| {
        with_backend(|backend| backend.set_app_content_scale(index));
    });
    actions.on_set_device_color(|index| {
        with_backend(|backend| backend.set_app_device_color(index));
    });
    actions.on_set_badge(|on| with_backend(|backend| backend.set_app_badge(on)));
    actions.on_set_language(|index| with_backend(|backend| backend.set_app_language(index)));
    actions.on_set_tray(|on| with_backend(|backend| backend.set_app_tray(on)));
    actions.on_set_tray_item(|index, on| {
        with_backend(|backend| backend.set_app_tray_item(index, on));
    });
    actions.on_set_close_to_tray(|on| with_backend(|backend| backend.set_app_close_to_tray(on)));
    actions.on_edit_layout(|| with_backend(Backend::edit_layout));
    actions.on_layout_visible(|index, visible| {
        with_backend(|backend| backend.layout_visible(index, visible));
    });
    actions.on_layout_move(|index, delta| {
        with_backend(|backend| backend.layout_move(index, delta));
    });
    actions.on_layout_use(|preset| with_backend(|backend| backend.layout_use(preset)));
    let weak = window.as_weak();
    actions.on_copy(move |text| {
        if let Some(window) = weak.upgrade() {
            app_transfer::copy(&window, &clipboard, &text);
        }
    });
    let weak = window.as_weak();
    actions.on_copy_logs(move || {
        if let Some(window) = weak.upgrade() {
            window
                .global::<Actions>()
                .invoke_copy(crate::logs::recent().into());
        }
    });
    // The diagnostics page: the run, its cancel, the archive save, the prefilled issue and the review's note. The
    // issue is opened here alone; no other handler builds or opens that URL.
    actions.on_diagnostic_start(|| with_backend(Backend::start_diagnostics));
    actions.on_diagnostic_cancel(|| with_backend(Backend::cancel_diagnostics));
    actions.on_diagnostic_save_zip(|| with_backend(Backend::save_diagnostics));
    actions.on_diagnostic_open_issue(|| with_backend(Backend::open_diagnostics_issue));
    actions.on_diagnostic_restart(|| with_backend(Backend::restart_diagnostics));
    actions.on_diagnostic_note(|note| {
        with_backend(|backend| backend.set_diagnostics_note(note.as_str()));
    });
    actions.on_open_uri(|uri| with_backend(|backend| backend.open_uri(uri.as_str())));
    actions.on_quit_app(|| with_backend(Backend::quit));
    actions.on_eq_migrate(|name| {
        with_backend(|backend| {
            if let Some(window) = backend.window_state() {
                backend.library().migrate_profiles(&window, name.as_str());
            }
        });
    });
    actions.on_eq_import_file(|| {
        with_backend(|backend| backend.library().import_file());
    });
    actions.on_eq_import_paste(|| {
        with_backend(|backend| {
            if let Some(window) = backend.window_state() {
                backend.library().import_paste(&window);
            }
        });
    });
    actions.on_eq_import(|| {
        with_backend(|backend| {
            if let Some(window) = backend.window_state() {
                backend.library().confirm_import(&window);
            }
            backend.render_tray();
        });
    });
    actions.on_eq_export_choose(|name, chosen| {
        with_backend(|backend| {
            if let Some(window) = backend.window_state() {
                backend
                    .library()
                    .export_choose(&window, name.as_str(), chosen);
            }
        });
    });
    actions.on_eq_export_file(|| {
        with_backend(|backend| backend.library().export_file());
    });
    actions.on_eq_export_one(|name| {
        with_backend(|backend| backend.library().export_one(name.as_str()));
    });
    actions.on_eq_export_copy(|| {
        with_backend(|backend| {
            if let Some(window) = backend.window_state() {
                backend.library().export_copy(&window);
            }
        });
    });
    actions.on_preset_edit(|name| {
        with_backend(|backend| {
            if let Some(window) = backend.window_state() {
                backend.library().edit_preset(&window, name.as_str());
            }
        });
    });
    actions.on_set_quick_preset_field_enabled(|selection, id, enabled| {
        with_backend(|backend| {
            if let Some(window) = backend.window_state() {
                backend.library().set_quick_preset_field_enabled(
                    &window,
                    &selection,
                    id.as_str(),
                    enabled,
                );
            }
            backend.render_tray();
        });
    });
    actions.on_preset_load(|name| {
        with_backend(|backend| {
            if let Some(window) = backend.window_state() {
                backend.library().load_preset(&window, name.as_str());
            }
            backend.render_tray();
        });
    });
}

/// The native menu's one battery line, in the window's language and the same slot words the release window uses.
/// Unknown readings keep the shared dash, so a real 0 % is still shown as `0%`.
fn battery_line(view: &TrayPanelView, window: &AppWindow) -> String {
    let strings = window.global::<Strings>();
    view.batteries
        .iter()
        .map(|battery| {
            let label = match battery.slot {
                crate::app::tray_panel::TrayBatterySlot::Left => strings.get_left_battery(),
                crate::app::tray_panel::TrayBatterySlot::Right => strings.get_right_battery(),
                crate::app::tray_panel::TrayBatterySlot::Case => strings.get_case_battery(),
                crate::app::tray_panel::TrayBatterySlot::Device => strings.get_device_battery(),
            };
            let value = battery
                .percent
                .map_or_else(|| "—".to_owned(), |percent| format!("{percent}%"));
            format!("{label} {value}")
        })
        .collect::<Vec<_>>()
        .join(" · ")
}

/// The tray panel's connection stage for a session view. A session that lost its link keeps its last confirmed
/// snapshot, which the panel shows as stale; only a `Ready` state admits writes.
fn tray_connection(state: &ConnectionState) -> TrayPanelConnection {
    match state {
        ConnectionState::Connecting
        | ConnectionState::ProbingIdentity
        | ConnectionState::ProbingState(_)
        | ConnectionState::SyncingLdac(_)
        | ConnectionState::SyncingState(_) => TrayPanelConnection::Connecting,
        ConnectionState::Ready(_) => TrayPanelConnection::Ready,
        ConnectionState::Reconnecting { .. } => TrayPanelConnection::Recovering,
        ConnectionState::PoweringOff | ConnectionState::PoweredOff | ConnectionState::Closed => {
            TrayPanelConnection::Disconnected
        }
        ConnectionState::Unidentified(_) | ConnectionState::Failed(_) => {
            TrayPanelConnection::Failed
        }
    }
}

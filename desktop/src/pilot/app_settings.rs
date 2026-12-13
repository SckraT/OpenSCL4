//! The AppWindow backend's device-settings pages: button gestures, LDAC, the charging case's features and prompt
//! language, multipoint and the remembered sources, and the About page's confirmed identity, plus the pages the
//! shared settings catalog fills (Comfort, Power, Sleep, Lights, Alarms and Other) and the catalog's rows on the
//! pages above.
//!
//! The pages are the release window's own section pages, drawn from its existing `SettingsPanel`/`SettingRow` model,
//! so the pilot presents these settings in the existing interface instead of a second one. Row ids are the shared
//! setting ids the release window already translates, which is what gives a row its localized name and description;
//! the values, availability and typed results come from the core's `ModelDriver::capabilities()` and the confirmed
//! [`DeviceState`], never from a pilot-local table. The settings outside this binding's own four handlers are read
//! and written through the shared catalog in `openscq30_lib::client::catalog`, which lists a setting only while the
//! confirmed state reports it and the session exposes its command, and which translates a row's edit back into the
//! same typed command the command line sends. Two D1301 pages need targeted reports instead of the bulk state: the
//! alarm list (`ReadAlarms`) and the auto-stop timer (`ReadAutoStopTimer`) are read once per connection generation
//! (with one retry after a failed report) and their writes are confirmed by a fresh report, so those rows appear only
//! while that report is readable.
//!
//! A setting the state reports but cannot confirm as a write stays visible with its confirmed value and the shared
//! read-only reason (LDAC with one earbud). A lost or recovering link keeps the last confirmed rows on screen and only
//! disables their inputs, so a page does not empty itself while the session recovers. Every change is a typed
//! [`SessionCommand`] admitted against the connection generation the window shows; a refusal before a frame and a
//! write the device did not confirm are shown by the window's one banner, whose Retry repeats the exact command.
//!
//! The binding owns no session: [`SessionRef`] hands it the one the lifecycle worker opened, and every submission is
//! bound to the generation of the snapshot on screen, so a value chosen on a connection the window no longer shows is
//! refused before a frame.

use std::sync::Arc;

use openscl4_models::{
    Alarm, AutoStopTimer, CaseFeatures, CaseLanguage, DISABLED_ACTION, FamilyButton, PostSleepAudio,
};
use openscl4_session::{
    A3954_BUTTONS, CommandOutcome, ConnectionState, DeviceState, DispatchError,
    DoublePressConfiguration, PeerId, SessionCommand, SessionView,
};
use openscq30_i18n::Translate;
use openscq30_lib::client::availability::{self, SettingAvailability};
use openscq30_lib::client::catalog::{self, Command as CatalogCommand, Readout};
use openscq30_lib::client::groups::{SettingGroup, setting_group};
use openscq30_lib::settings::{Setting as LibrarySetting, SettingId, Value as SettingValue};
use slint::{ComponentHandle, Model, ModelRc, VecModel};

use crate::{
    AppState, AppWindow, ControlSide, LocalizedText, Page, PanelKind, PilotText, QuickToggle,
    RowKind, SettingRow, SettingsPanel,
};

use super::{
    Dispatch, Event,
    app_session::SessionRef,
    banner::{self, BannerBinding, CommandToken, FailureTone, RetryAction},
    commands::{self, End},
    settings,
};

/// A typed settings request the window's Retry repeats. It is `Copy`, so the banner keeps it by value and no
/// handle, address or name is stored with it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum SettingRequest {
    /// Enable or disable LDAC.
    Ldac(bool),
    /// Show or hide one charging-case feature.
    CaseFeature(CaseFeature, bool),
    /// Set the charging case's prompt language.
    CaseLanguage(CaseLanguage),
    /// Set one reported button gesture's action. `None` disables the gesture.
    Button {
        button: FamilyButton,
        action: Option<u8>,
        tws_connected: bool,
    },
    /// Set the A3035/A3040 double-press configuration. `None` disables it.
    DoublePress(Option<u8>),
    /// Reset every button gesture to the device's defaults (acknowledged, not read back).
    ResetButtons,
    /// Enable or disable simultaneous connections to two devices.
    DualConnections(bool),
    /// Forget the remembered source the window shows under this session-local ordinal.
    ForgetSource(i32),
    /// Another device setting the shared catalog exposes, as the row kind's edit.
    Catalog { setting: SettingId, edit: RowEdit },
}

/// One row edit in the terms the shared catalog understands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum RowEdit {
    /// A toggle row's new value.
    Toggle(bool),
    /// A select row's chosen option index; `0` is the disabled choice of an optional select.
    Option(i32),
    /// A range, hue or time row's new value.
    Number(i32),
    /// An action row was pressed.
    Press,
}

impl SettingRequest {
    /// The shared setting the request changes, so the window names it by one catalogue entry.
    fn setting(self) -> SettingId {
        match self {
            Self::Ldac(_) => SettingId::Ldac,
            Self::CaseFeature(CaseFeature::Atmospheric, _) => SettingId::Atmospheric,
            Self::CaseFeature(CaseFeature::RemoteCamera, _) => SettingId::RemoteCamera,
            Self::CaseFeature(CaseFeature::FindDevice, _) => SettingId::FindDevice,
            Self::CaseFeature(CaseFeature::CaseSpatialAudio, _) => SettingId::SpatialAudio,
            Self::CaseLanguage(_) => SettingId::CaseLanguage,
            Self::Button { button, .. } => family_setting_id(button),
            Self::DoublePress(_) => SettingId::DoublePress,
            Self::ResetButtons => SettingId::ResetButtonsToDefault,
            Self::DualConnections(_) => SettingId::DualConnections,
            Self::ForgetSource(_) => SettingId::DualConnectionsDevices,
            Self::Catalog { setting, .. } => setting,
        }
    }

    /// The banner's subject: the shared setting id the localization global translates, not a ready-made label. The
    /// model carries the identifier; the window quotes the translated name (#319).
    pub(super) fn subject(self) -> &'static str {
        self.setting().into()
    }

    /// Which part of the settings pages the request belongs to, so a result names its area.
    fn area(self) -> settings::Area {
        match self {
            Self::Ldac(_) => settings::Area::Ldac,
            Self::CaseFeature(..) => settings::Area::CaseFeatures,
            Self::CaseLanguage(_) => settings::Area::CaseLanguage,
            Self::Button { .. } | Self::DoublePress(_) | Self::ResetButtons => {
                settings::Area::Buttons
            }
            Self::DualConnections(_) => settings::Area::Connections,
            Self::ForgetSource(_) => settings::Area::Sources,
            Self::Catalog { .. } => settings::Area::Catalog,
        }
    }

    /// The command this request sends, or `None` when the confirmed state cannot express it any more.
    ///
    /// The device-settings rows beyond the four settings this binding writes itself are resolved through the shared
    /// catalog: the same entry that produced the row translates the row's edit into its typed command, so the two
    /// clients cannot disagree about an option code, a range or the command a choice sends.
    fn command(self, confirmed: &DeviceState, readout: &Readout) -> Option<SettingCommand> {
        Some(match self {
            Self::Ldac(enabled) => SettingCommand::Session(SessionCommand::SetLdac(enabled)),
            Self::CaseFeature(feature, enabled) => {
                let mut features = confirmed.case_features?;
                feature.apply(&mut features, enabled);
                SettingCommand::Session(SessionCommand::SetCaseFeatures(features))
            }
            Self::CaseLanguage(language) => {
                SettingCommand::Session(SessionCommand::SetCaseLanguage(language))
            }
            Self::Button {
                button,
                action,
                tws_connected,
            } => SettingCommand::Session(SessionCommand::SetFamilyButtonActionForTws {
                button,
                action,
                tws_connected,
            }),
            Self::DoublePress(action) => {
                SettingCommand::Session(SessionCommand::SetButtonDoublePress(
                    action.and_then(openscl4_models::ButtonAction::decode),
                ))
            }
            Self::ResetButtons => SettingCommand::Session(SessionCommand::ResetButtons),
            Self::DualConnections(enabled) => {
                SettingCommand::Session(SessionCommand::SetDualConnections(enabled))
            }
            // The remembered source is addressed by the binding's own ordinal table, so the command is built in
            // `submit` where that table is available.
            Self::ForgetSource(_) => return None,
            Self::Catalog { setting, edit } => {
                return catalog_command(confirmed, readout, setting, edit);
            }
        })
    }
}

/// The typed command of one request this binding submits.
enum SettingCommand {
    /// One session command.
    Session(SessionCommand),
    /// The two-step D1301 auto-switch-once-asleep choice: the enable flag, then the action when it differs.
    SleepAudio(Option<PostSleepAudio>),
}

/// Resolves a catalog row's edit into the shared catalog's typed command.
///
/// The value is built from the confirmed [`LibrarySetting`] the catalog reports, so an option index is resolved to
/// the option code the device accepts and a hue or a time reaches the command in the unit it expects. An edit the
/// confirmed setting no longer matches (for example a select's options changed between the snapshot and the click) is
/// refused before any frame instead of sending a value the device would reject.
fn catalog_command(
    confirmed: &DeviceState,
    readout: &Readout,
    setting: SettingId,
    edit: RowEdit,
) -> Option<SettingCommand> {
    let reported = catalog::setting(confirmed, readout, setting)?;
    let value = edit_value(edit, &reported)?;
    let strengths = catalog::RememberedStrengths::default();
    match catalog::command(confirmed, readout, setting, &value, &strengths) {
        Ok(CatalogCommand::Session(command)) => Some(SettingCommand::Session(command)),
        Ok(CatalogCommand::SleepAudio(action)) => Some(SettingCommand::SleepAudio(action)),
        // The saved-profile operations belong to the library binding, not a device page row.
        Ok(CatalogCommand::Local(_)) | Err(_) => None,
    }
}

/// The catalog value of one row edit, in the terms the reported setting's kind uses.
fn edit_value(edit: RowEdit, setting: &LibrarySetting) -> Option<SettingValue> {
    match (edit, setting) {
        (RowEdit::Toggle(on), LibrarySetting::Toggle { .. }) => Some(SettingValue::Bool(on)),
        (RowEdit::Option(index), LibrarySetting::Select { setting, .. }) => {
            let index = usize::try_from(index).ok()?;
            Some(SettingValue::String(setting.options.get(index)?.clone()))
        }
        (RowEdit::Option(index), LibrarySetting::OptionalSelect { setting, .. }) => {
            if index == 0 {
                Some(SettingValue::OptionalString(None))
            } else {
                let index = usize::try_from(index.checked_sub(1)?).ok()?;
                Some(SettingValue::OptionalString(Some(
                    setting.options.get(index)?.clone(),
                )))
            }
        }
        (RowEdit::Number(value), LibrarySetting::I32Range { .. }) => Some(SettingValue::I32(value)),
        (RowEdit::Number(value), LibrarySetting::HueColorPicker { .. }) => {
            Some(SettingValue::F32(value as f32))
        }
        (RowEdit::Number(value), LibrarySetting::TimeOfDay { .. }) => {
            Some(SettingValue::I32(value))
        }
        (RowEdit::Press, LibrarySetting::Action) => Some(SettingValue::Bool(true)),
        _ => None,
    }
}

/// One charging-case toggle the page can change.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum CaseFeature {
    Atmospheric,
    RemoteCamera,
    FindDevice,
    CaseSpatialAudio,
}

impl CaseFeature {
    /// Writes this toggle into a copy of the confirmed features, keeping every other reported toggle.
    fn apply(self, features: &mut CaseFeatures, enabled: bool) {
        match self {
            Self::Atmospheric => features.atmospheric = enabled,
            Self::RemoteCamera => features.remote_camera = enabled,
            Self::FindDevice => features.find_device = enabled,
            Self::CaseSpatialAudio => features.case_spatial_audio = enabled,
        }
    }
}

/// Why the pages cannot submit a settings change right now, from the shown connection.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Blocked {
    NoSession,
    ProfileUnconfirmed,
    ReadOnly,
    Recovering,
    Disconnected,
    NotReady,
}

/// One remembered multipoint source: its opaque identity and the session-local ordinal the window shows.
struct PeerSlot {
    id: PeerId,
    handle: i32,
}

/// How many targeted reads one connection generation may start: the first attempt and one retry after a failed
/// report. A connection whose report fails twice keeps the pages that need it unavailable until the next connection
/// generation, which starts the reads again from its own confirmed state instead of retrying in a loop.
const READOUT_ATTEMPTS: u8 = 2;

/// The device-settings pages of the AppWindow backend.
pub(super) struct SettingsBinding {
    session: SessionRef,
    runtime: tokio::runtime::Handle,
    dispatch: Dispatch,
    banner: BannerBinding,
    /// The attempt the window shows, so a report of a closed session is ignored.
    epoch: u64,
    /// The connection generation of the shown snapshot; a result of another generation is stale.
    generation: u64,
    revision: u64,
    /// Whether the session confirmed the selected profile for this connection.
    profile_ready: bool,
    connection_ready: bool,
    /// The reason the pages cannot submit right now, or `None` when they can.
    blocked: Option<Blocked>,
    /// The last confirmed state, kept through a lost link.
    confirmed: Option<DeviceState>,
    /// The targeted D1301 reports the Sleep and Alarms pages need next to the confirmed state.
    readout: Readout,
    /// The connection generation the readout belongs to, so a report of another connection is dropped.
    readout_generation: u64,
    /// Whether the targeted reports of the shown connection generation have been started. The ready view of a
    /// generation starts them once; later views of the same connection keep the report instead of restarting (and
    /// aborting) the read. A view before the connection confirms its state leaves the start for the ready view.
    readout_started: bool,
    /// How many targeted reads this generation has started, so a failed report is retried once and a report that
    /// keeps failing waits for the next connection instead of retrying on every view.
    readout_attempts: u8,
    /// The read of the current connection's targeted reports, so a new connection can replace it.
    readout_waiting: Option<tokio::task::JoinHandle<()>>,
    /// The remembered sources with their session-local ordinals.
    sources: Vec<PeerSlot>,
    /// Whether the current view publishes a confirmed source list.
    peers_published: bool,
    next_source: i32,
    /// The one settings command in flight, so a second submission cannot overtake it.
    busy: bool,
    pending: Option<CommandToken>,
    waiting: Option<tokio::task::JoinHandle<()>>,
}

impl SettingsBinding {
    pub(super) fn new(
        session: SessionRef,
        runtime: tokio::runtime::Handle,
        dispatch: Dispatch,
        banner: BannerBinding,
    ) -> Self {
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
            blocked: Some(Blocked::NoSession),
            confirmed: None,
            readout: Readout::default(),
            readout_generation: 0,
            readout_started: false,
            readout_attempts: 0,
            readout_waiting: None,
            sources: Vec::new(),
            peers_published: false,
            next_source: 0,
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
    pub(super) fn detach(&mut self) {
        self.forget_session();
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
        self.blocked = Some(Blocked::NoSession);
        self.confirmed = None;
        self.readout = Readout::default();
        self.readout_generation = 0;
        self.readout_started = false;
        self.readout_attempts = 0;
        if let Some(waiting) = self.readout_waiting.take() {
            waiting.abort();
        }
        self.sources.clear();
        self.peers_published = false;
        self.next_source = 0;
        self.busy = false;
        self.pending = None;
        if let Some(waiting) = self.waiting.take() {
            waiting.abort();
        }
    }

    /// Applies one session snapshot, then republishes the open page.
    pub(super) fn apply_view(
        &mut self,
        window: &AppWindow,
        view: &SessionView,
        profile_ready: bool,
    ) {
        self.generation = view.generation;
        self.revision = view.revision;
        self.profile_ready = profile_ready;
        self.connection_ready = matches!(view.connection, ConnectionState::Ready(_));
        self.blocked = self.blocked_reason(view);
        self.confirmed = view.last_confirmed;
        if self.readout_generation != view.generation {
            // The targeted reports belong to one connection: a new generation starts them again instead of
            // publishing the previous link's alarm list or timer.
            self.readout = Readout::default();
            self.readout_generation = view.generation;
            self.readout_started = false;
            self.readout_attempts = 0;
        }
        if !self.readout_started && self.readout_attempts < READOUT_ATTEMPTS {
            // Start the generation's targeted reads once; a later view of the same connection keeps the report and
            // must not abort the read already in flight. A failed report restarts them from `apply_readout`, not
            // from a view, so this condition only admits the first attempt and a retry the failure itself started.
            self.readout_started = self.read_targeted_reports();
        }
        if self.multipoint_confirmed_off(view) {
            self.sources.clear();
            self.peers_published = false;
            self.next_source = 0;
        } else {
            self.sync_sources(view.peers.as_deref());
        }
        self.publish(window);
    }

    /// Publishes the navigation's device pages and the confirmed values the pages share; the SOUND section belongs
    /// to [`super::app_modes`], which owns the sound-mode page.
    pub(super) fn publish(&self, window: &AppWindow) {
        let state = window.global::<AppState>();
        state.set_device_pages(ModelRc::new(VecModel::from(self.device_pages())));
        state.set_has_sides(self.has_sides());
        state.set_case_battery(self.case_battery().into());
        state.set_has_ldac(self.ldac_available());
        state.set_has_spatial(self.has_spatial());
    }

    /// Whether the confirmed state carries the spatial-audio controls, so the page's note explains their contract.
    fn has_spatial(&self) -> bool {
        self.confirmed
            .is_some_and(|state| state.spatial_audio.is_some())
    }

    /// The device pages this backend fills, from the confirmed state and the shared catalog, in the shared
    /// sidebar's DEVICE order. The overview's own shortcut rule reuses it to know which block pages this window
    /// really fills.
    ///
    /// A page is offered while the confirmed state reports at least one setting of its group, so a model without
    /// the setting gets no empty page and a model whose state gains it gets the page. The section rule and the order
    /// are [`crate::view::device_section`], the one the release window publishes too (#358); the Sound mode,
    /// Equalizer, Sound and effects and Quick presets pages belong to the SOUND section.
    pub(super) fn device_pages(&self) -> Vec<Page> {
        if self.confirmed.is_none() {
            return Vec::new();
        }
        crate::view::device_section(&self.page_groups())
    }

    /// The groups whose pages this binding fills, in the shared order: the confirmed catalog's groups plus About,
    /// which this binding fills from the confirmed identity even when the catalog exposes no information setting.
    pub(super) fn page_groups(&self) -> Vec<SettingGroup> {
        self.confirmed
            .map_or_else(Vec::new, |confirmed| page_groups(&confirmed, &self.readout))
    }

    /// The confirmed settings the shared catalog exposes, grouped by the shared page rule.
    ///
    /// The catalog lists a setting only while the confirmed state reports it and the session exposes a command for
    /// it, and it gives the legacy setting id and category. The grouping rule is the one both clients share, so a
    /// setting lands on the same page here as in the release window.
    fn catalog_groups(&self) -> Vec<(SettingGroup, Vec<SettingId>)> {
        self.confirmed.map_or_else(Vec::new, |confirmed| {
            catalog_groups(&confirmed, &self.readout)
        })
    }

    /// The ids of one group the catalog exposes, in the catalog's order.
    fn catalog_ids(&self, group: SettingGroup) -> Vec<SettingId> {
        self.catalog_groups()
            .into_iter()
            .find(|(known, _)| *known == group)
            .map_or_else(Vec::new, |(_, ids)| ids)
    }

    /// Whether the model reports both earbud sides, so the Controls page offers the side choice.
    fn has_sides(&self) -> bool {
        self.confirmed.is_some_and(|state| {
            A3954_BUTTONS.into_iter().any(|button| {
                button_side(button) == Side::Right && state.model.button_supported(button)
            })
        })
    }

    /// The panels of one page; called when the page changes and after every confirmed snapshot.
    pub(super) fn panels(&self, window: &AppWindow, page: Page) -> Vec<SettingsPanel> {
        match page {
            Page::Controls => self.control_panels(window),
            Page::Comfort
            | Page::Power
            | Page::Sleep
            | Page::Lights
            | Page::Alarms
            | Page::Other => self.catalog_page_panels(window, page, &[]),
            Page::Connections => self.connection_panels(window),
            Page::Case => self.case_panels(window),
            Page::Effects => self.effect_panels(window),
            Page::About => self.about_panels(window),
            _ => Vec::new(),
        }
    }

    /// The confirmed charging-case battery as the Case page's card shows it.
    fn case_battery(&self) -> String {
        self.confirmed
            .and_then(|state| state.battery.case)
            .map_or_else(String::new, |percent| format!("{percent}%"))
    }

    /// The shared client's availability of the LDAC flag, from the confirmed facts.
    ///
    /// The modular core reports the same measured facts as the legacy setting map, so the read-only reason and its
    /// wording come from the shared client rule instead of a window-local copy. LDAC is the only setting these pages
    /// show that a temporary device state can restrict: the other both-earbuds-gated settings (the equalizer curve and
    /// the saved preset ids) belong to the Equalizer page's own binding, and the shared catalog omits any setting the
    /// confirmed state cannot report, so no other row here needs a state-dependent reason.
    fn ldac_availability(&self) -> SettingAvailability {
        ldac_availability(self.confirmed.as_ref())
    }

    /// The overview's quick toggles: the chosen on/off settings, and every available one for the chooser.
    ///
    /// The chosen ids are the viewer's saved choice for the confirmed model; the shared client rule fills in LDAC
    /// when nothing was chosen, and the shared catalog decides what the confirmed state reports.
    pub(super) fn quick_toggles(
        &self,
        localized: &LocalizedText,
        chosen: Option<&[String]>,
    ) -> (Vec<QuickToggle>, Vec<QuickToggle>) {
        let Some(confirmed) = self.confirmed.as_ref() else {
            return (Vec::new(), Vec::new());
        };
        quick_toggles(
            localized,
            confirmed,
            &self.readout,
            chosen,
            self.write_ready(),
            self.blocked_text(),
        )
    }

    /// The ids the quick-toggle chooser lists, in the shared catalog's order.
    pub(super) fn quick_toggle_ids(&self) -> Vec<&'static str> {
        self.confirmed.as_ref().map_or_else(Vec::new, |confirmed| {
            available_quick_toggle_ids(confirmed, &self.readout)
                .into_iter()
                .map(setting_id_str)
                .collect()
        })
    }

    /// Whether the confirmed state reports the LDAC value.
    fn ldac_available(&self) -> bool {
        matches!(
            self.ldac_availability(),
            SettingAvailability::Available | SettingAvailability::ReadOnly { .. }
        )
    }

    /// The buttons and gestures of the Controls page, for the side the page shows.
    fn control_panels(&self, window: &AppWindow) -> Vec<SettingsPanel> {
        let Some(confirmed) = self.confirmed else {
            return Vec::new();
        };
        let writable = self.write_ready();
        let side = if window.global::<AppState>().get_controls_side() == ControlSide::Right {
            Side::Right
        } else {
            Side::Left
        };
        let texts = window.global::<PilotText>();
        let localized = window.global::<LocalizedText>();
        let mut rows = Vec::new();
        if let (Some(buttons), Some(tws_connected)) =
            (confirmed.family_buttons, confirmed.tws_connected)
        {
            for button in A3954_BUTTONS {
                if !confirmed.model.button_supported(button) || button_side(button) != side {
                    continue;
                }
                let Some(status) = buttons.status(button) else {
                    continue;
                };
                let Some(actions) = confirmed.model.family_button_actions(button) else {
                    continue;
                };
                let mut options: Vec<u8> = actions.to_vec();
                options.push(DISABLED_ACTION);
                let current = status.action(tws_connected);
                let position = options
                    .iter()
                    .position(|action| *action == current)
                    .unwrap_or(options.len() - 1);
                let labels: Vec<slint::SharedString> = options
                    .iter()
                    .map(|action| {
                        displayed_label(
                            &localized,
                            texts.invoke_action_name(i32::from(*action)).as_str(),
                        )
                    })
                    .collect();
                let setting = family_setting_id(button);
                rows.push(select_row(
                    &localized,
                    setting,
                    labels,
                    i32::try_from(position).unwrap_or_default(),
                    writable,
                    self.blocked_text(),
                ));
            }
        }
        if confirmed.model.capabilities().button_double_press_write
            && let Some(configuration) = confirmed.settings.button_double_press
        {
            let disabled = matches!(configuration, DoublePressConfiguration::Disabled);
            let labels = vec![
                displayed_label(&localized, texts.invoke_action_name(7).as_str()),
                displayed_label(
                    &localized,
                    texts
                        .invoke_action_name(i32::from(DISABLED_ACTION))
                        .as_str(),
                ),
            ];
            rows.push(select_row(
                &localized,
                SettingId::DoublePress,
                labels,
                i32::from(disabled),
                writable,
                self.blocked_text(),
            ));
        }
        let mut panels = Vec::new();
        if !rows.is_empty() {
            panels.push(SettingsPanel {
                kind: PanelKind::Presses,
                rows: ModelRc::new(VecModel::from(rows)),
            });
            if confirmed.model.capabilities().button_reset {
                panels.push(SettingsPanel {
                    kind: PanelKind::Plain,
                    rows: ModelRc::new(VecModel::from(vec![action_row(
                        &localized,
                        SettingId::ResetButtonsToDefault,
                        writable,
                        self.blocked_text(),
                    )])),
                });
            }
        }
        // The shared catalog adds the controls this binding does not build itself: the ambient-mode cycle, touch
        // tones and locks, the press sensitivity, the disable-all-buttons flag and the button layouts of the
        // families whose gestures the catalog translates. The rows already built above keep their ids excluded.
        let built = panel_row_ids(&panels);
        panels.extend(self.catalog_page_panels(window, Page::Controls, &built));
        panels
    }

    /// The multipoint flag and the remembered sources of the Connections page.
    fn connection_panels(&self, window: &AppWindow) -> Vec<SettingsPanel> {
        let Some(confirmed) = self.confirmed else {
            return Vec::new();
        };
        let capabilities = confirmed.model.capabilities();
        let writable = self.write_ready();
        let texts = window.global::<PilotText>();
        let localized = window.global::<LocalizedText>();
        let mut rows = Vec::new();
        if let Some(enabled) = confirmed.dual_connections_enabled() {
            rows.push(toggle_row(
                &localized,
                SettingId::DualConnections,
                enabled,
                writable && capabilities.dual_connections_write,
                self.blocked_text(),
            ));
        }
        let sources: Vec<slint::SharedString> = self
            .sources
            .iter()
            .map(|slot| texts.invoke_source_label(slot.handle))
            .collect();
        rows.push(list_row(
            &localized,
            SettingId::DualConnectionsDevices,
            sources,
            writable && self.peers_published && capabilities.dual_connections_peer_forget,
            self.sources_reason(&capabilities),
        ));
        vec![SettingsPanel {
            kind: PanelKind::DualDevices,
            rows: ModelRc::new(VecModel::from(rows)),
        }]
    }

    /// Why the remembered sources cannot be changed right now.
    fn sources_reason(&self, capabilities: &openscl4_models::Capabilities) -> &'static str {
        if !capabilities.dual_connections_peer_read || self.peers_published {
            return "";
        }
        self.blocked_text()
    }

    /// The panels of one page filled from the shared catalog, except the ids `excluded` rows already show.
    ///
    /// The catalog is the one mapping the command line and this window share: it lists a setting only while the
    /// confirmed state reports it and the session exposes the command that writes it, and its per-setting entry
    /// gives the row's value, options and range. The same entry translates an edited row back into the typed
    /// command, so a row and its write cannot disagree. A page's bespoke rows (the earbud gesture table, the
    /// multipoint flag and peer list) keep their own binding, and their ids are excluded here.
    fn catalog_page_panels(
        &self,
        window: &AppWindow,
        page: Page,
        excluded: &[String],
    ) -> Vec<SettingsPanel> {
        let Some(confirmed) = self.confirmed else {
            return Vec::new();
        };
        let Some(group) = setting_group_of(page) else {
            return Vec::new();
        };
        let side = window.global::<AppState>().get_controls_side();
        let mut rows = Vec::new();
        for id in self.catalog_ids(group) {
            let name: &'static str = id.into();
            if excluded.iter().any(|known| known == name) {
                continue;
            }
            // The Controls page shows one earbud side at a time, like the release window.
            if page == Page::Controls && !side_matches(name, side) {
                continue;
            }
            let Some(reported) = catalog::setting(&confirmed, &self.readout, id) else {
                continue;
            };
            if let Some(row) = self.catalog_setting_row(window, id, &reported) {
                rows.push(row);
            }
        }
        split_catalog_panels(page, rows)
    }

    /// One row of the shared catalog's setting, in the control its kind needs.
    ///
    /// The row's name comes from the window's localization catalogue by the shared setting id, and a select's
    /// options are the displayed English values the catalog publishes, translated through that same catalogue. A
    /// value without a catalogue branch keeps its English source, so a stable identifier is never shown and the
    /// page has no second translation source. An acknowledgement-only action is an action row and an unreadable
    /// value is an information row, so the page never shows a value the device did not report. LDAC keeps the
    /// shared read-only rule and its wording.
    fn catalog_setting_row(
        &self,
        window: &AppWindow,
        setting: SettingId,
        reported: &LibrarySetting,
    ) -> Option<SettingRow> {
        let localized = window.global::<LocalizedText>();
        let id: &'static str = setting.into();
        let writable = self.write_ready();
        let mut row = SettingRow {
            id: id.into(),
            kind: RowKind::Toggle,
            label: localized.invoke_setting_label(id.into(), setting.translate().into()),
            enabled: writable,
            reason: "".into(),
            checked: false,
            options: ModelRc::new(VecModel::default()),
            index: 0,
            minimum: 0,
            maximum: 0,
            step: 0,
            value: 0,
            text: slint::SharedString::default(),
        };
        match reported {
            LibrarySetting::Toggle { value } => row.checked = *value,
            LibrarySetting::I32Range {
                setting: range,
                value,
            } => {
                row.kind = RowKind::Range;
                row.minimum = *range.range.start();
                row.maximum = *range.range.end();
                row.step = range.step.max(1);
                row.value = *value;
            }
            LibrarySetting::Select {
                setting: select,
                value,
            } => {
                row.kind = RowKind::Select;
                row.options = ModelRc::new(VecModel::from(
                    select
                        .options
                        .iter()
                        .enumerate()
                        .map(|(index, code)| {
                            displayed_label(
                                &localized,
                                select
                                    .localized_options
                                    .get(index)
                                    .map_or(code.as_ref(), String::as_str),
                            )
                        })
                        .collect::<Vec<_>>(),
                ));
                row.index = select
                    .options
                    .iter()
                    .position(|code| code == value)
                    .map_or(-1, |index| index as i32);
            }
            LibrarySetting::OptionalSelect {
                setting: select,
                value,
            } => {
                // The first choice is the disabled one, as the release window's optional selects show it.
                row.kind = RowKind::Select;
                let mut options = Vec::with_capacity(select.options.len() + 1);
                options.push(displayed_label(&localized, "Disabled"));
                options.extend(select.options.iter().enumerate().map(|(index, code)| {
                    displayed_label(
                        &localized,
                        select
                            .localized_options
                            .get(index)
                            .map_or(code.as_ref(), String::as_str),
                    )
                }));
                row.options = ModelRc::new(VecModel::from(options));
                row.index = match value {
                    None => 0,
                    Some(value) => select
                        .options
                        .iter()
                        .position(|code| code == value)
                        .map_or(-1, |index| index as i32 + 1),
                };
            }
            LibrarySetting::MultiSelect {
                setting: select,
                values,
            } => {
                // The settings row model has no multi-select control, so the confirmed choice is shown as one
                // information line instead of an editor. This is a declared limitation, not a dropped setting: the
                // D1301 alarm repeat days are the only multi-select the catalog exposes today, they stay fully
                // writable through the shared catalog's `SetAlarm` command, and the catalog module,
                // `docs/development.md` and the alarm test in `app_wiring` state that boundary. A row that could
                // accept an edit would need a new `RowKind` and a multi-value edit in `RowEdit`, which no page needs
                // for this milestone.
                row.kind = RowKind::Info;
                row.text = select
                    .options
                    .iter()
                    .enumerate()
                    .filter(|(_, option)| values.iter().any(|value| value == *option))
                    .map(|(index, code)| {
                        displayed_label(
                            &localized,
                            select
                                .localized_options
                                .get(index)
                                .map_or(code.as_ref(), String::as_str),
                        )
                        .to_string()
                    })
                    .collect::<Vec<_>>()
                    .join(", ")
                    .into();
            }
            LibrarySetting::Information {
                translated_value, ..
            } => {
                row.kind = RowKind::Info;
                row.text = translated_value.clone().into();
            }
            LibrarySetting::Action => row.kind = RowKind::Action,
            LibrarySetting::HueColorPicker { hue } => {
                row.kind = RowKind::Hue;
                row.maximum = 360;
                row.step = 1;
                row.value = hue.round() as i32;
            }
            LibrarySetting::TimeOfDay {
                minutes_after_midnight,
            } => {
                row.kind = RowKind::Time;
                row.value = *minutes_after_midnight;
            }
            // The equalizer and profile operations have their own pages; no device page row carries them.
            _ => return None,
        }
        if setting == SettingId::Ldac
            && let SettingAvailability::ReadOnly { reason } = self.ldac_availability()
        {
            row.enabled = false;
            row.reason = reason.translate().into();
        }
        Some(row)
    }

    /// The charging-case features and the prompt language of the Case page.
    fn case_panels(&self, window: &AppWindow) -> Vec<SettingsPanel> {
        let Some(confirmed) = self.confirmed else {
            return Vec::new();
        };
        let capabilities = confirmed.model.capabilities();
        let writable = self.write_ready();
        let texts = window.global::<PilotText>();
        let localized = window.global::<LocalizedText>();
        let mut rows = Vec::new();
        if let Some(features) = confirmed.case_features {
            rows.push(toggle_row(
                &localized,
                SettingId::Atmospheric,
                features.atmospheric,
                writable && capabilities.case_features_write,
                self.blocked_text(),
            ));
            rows.push(toggle_row(
                &localized,
                SettingId::RemoteCamera,
                features.remote_camera,
                writable && capabilities.case_features_write,
                self.blocked_text(),
            ));
            rows.push(toggle_row(
                &localized,
                SettingId::FindDevice,
                features.find_device,
                writable && capabilities.case_features_write,
                self.blocked_text(),
            ));
            rows.push(toggle_row(
                &localized,
                SettingId::CaseSpatialAudio,
                features.case_spatial_audio,
                writable && capabilities.case_features_write,
                self.blocked_text(),
            ));
        }
        if let Some(language) = confirmed.case_language {
            let options: Vec<slint::SharedString> = (0..3)
                .map(|index| texts.invoke_case_language_name(index))
                .collect();
            rows.push(select_row(
                &localized,
                SettingId::CaseLanguage,
                options,
                case_language_index(language),
                writable && capabilities.case_language_write,
                self.blocked_text(),
            ));
        }
        let mut panels = Vec::new();
        if !rows.is_empty() {
            panels.push(SettingsPanel {
                kind: PanelKind::CaseScreen,
                rows: ModelRc::new(VecModel::from(rows)),
            });
        }
        // The case's own confirmed status (battery, pressure and case firmware) is reported as information, not as
        // a control: the shared catalog gives those rows their translated value, and the page says they are read
        // back from the device.
        let built = panel_row_ids(&panels);
        panels.extend(self.catalog_page_panels(window, Page::Case, &built));
        panels
    }

    /// The Sound and effects page: LDAC and the spatial-audio, gaming-mode and prompt flags the catalog exposes.
    fn effect_panels(&self, window: &AppWindow) -> Vec<SettingsPanel> {
        let localized = window.global::<LocalizedText>();
        let mut panels = Vec::new();
        if let Some(panel) = self.ldac_panel(&localized) {
            panels.push(panel);
        }
        panels.extend(self.catalog_page_panels(window, Page::Effects, &["ldac".to_string()]));
        panels
    }

    /// LDAC on the Sound and effects page, with the shared availability reason and its wording when the confirmed
    /// state reports the flag but cannot change it (one earbud connected).
    fn ldac_panel(&self, localized: &LocalizedText) -> Option<SettingsPanel> {
        let confirmed = self.confirmed?;
        let capabilities = confirmed.model.capabilities();
        let reports_value = capabilities.ldac_write && confirmed.ldac_enabled().is_some();
        let availability =
            availability::ldac_availability(reports_value, confirmed.ldac_write_available());
        let writable = self.write_ready();
        let (value, enabled, reason) = match availability {
            SettingAvailability::Available => (
                confirmed.ldac_enabled()?,
                writable,
                self.blocked_text().to_string(),
            ),
            SettingAvailability::ReadOnly { reason } => (
                confirmed.ldac_enabled().unwrap_or(false),
                false,
                if writable {
                    reason.translate()
                } else {
                    self.blocked_text().to_string()
                },
            ),
            SettingAvailability::Unavailable { .. } => return None,
        };
        Some(SettingsPanel {
            kind: PanelKind::Plain,
            rows: ModelRc::new(VecModel::from(vec![toggle_row(
                localized,
                SettingId::Ldac,
                value,
                enabled,
                &reason,
            )])),
        })
    }

    /// The confirmed information rows of the About page: the firmware row and the
    /// charging, TWS and host-device rows the shared catalog reports.
    ///
    /// The catalog decides which of those rows the confirmed state carries, and
    /// its translated value is the phrase the release window showed, so the page
    /// never invents a value the device did not report. The firmware row keeps
    /// the card's own combined `left / right / case / device` order.
    fn about_panels(&self, window: &AppWindow) -> Vec<SettingsPanel> {
        let Some(confirmed) = self.confirmed else {
            return Vec::new();
        };
        let localized = window.global::<LocalizedText>();
        vec![SettingsPanel {
            kind: PanelKind::Info,
            rows: ModelRc::new(VecModel::from(information_rows(
                &confirmed,
                &self.readout,
                &localized,
            ))),
        }]
    }

    /// The reason the pages cannot submit a settings change for this view, or none when they can.
    fn blocked_reason(&self, view: &SessionView) -> Option<Blocked> {
        if self.session.handle().is_none() {
            return Some(Blocked::NoSession);
        }
        if !self.connection_ready {
            return Some(match view.connection {
                ConnectionState::Reconnecting { .. } => Blocked::Recovering,
                ConnectionState::Failed(_)
                | ConnectionState::PoweringOff
                | ConnectionState::PoweredOff
                | ConnectionState::Closed => Blocked::Disconnected,
                ConnectionState::Unidentified(_) => Blocked::ReadOnly,
                _ => Blocked::NotReady,
            });
        }
        if !self.profile_ready {
            return Some(Blocked::ProfileUnconfirmed);
        }
        None
    }

    /// The wording under a disabled row.
    ///
    /// A connection that cannot accept writes is already named by the window's own localized recovering/connection
    /// banner, so the rows themselves carry no second, hardcoded sentence: the release window's pages keep their
    /// values and only their inputs are disabled while the session recovers.
    fn blocked_text(&self) -> &'static str {
        ""
    }

    /// Whether the shown connection has freshly synchronized and accepts writes at all.
    fn write_ready(&self) -> bool {
        self.blocked.is_none() && !self.busy
    }

    /// Whether this view confirms that multipoint is off; that is the only state that has no peer list.
    fn multipoint_confirmed_off(&self, view: &SessionView) -> bool {
        matches!(view.connection, ConnectionState::Ready(_))
            && view
                .last_confirmed
                .and_then(|state| state.dual_connections_enabled())
                == Some(false)
    }

    /// Synchronizes the session-local source ordinals with the confirmed list.
    ///
    /// A peer keeps its ordinal when the device reorders the list, so an action the user chose before the list moved
    /// still addresses the same remembered source. A view without a list keeps the remembered ordinals hidden
    /// instead of replacing them.
    fn sync_sources(&mut self, peers: Option<&[openscl4_session::DualConnectionsPeer]>) {
        let Some(peers) = peers else {
            self.peers_published = false;
            return;
        };
        let mut synchronized = Vec::with_capacity(peers.len());
        for peer in peers {
            let handle = self
                .sources
                .iter()
                .find(|slot| slot.id == peer.id)
                .map_or_else(
                    || {
                        let handle = self.next_source;
                        self.next_source += 1;
                        handle
                    },
                    |slot| slot.handle,
                );
            synchronized.push(PeerSlot {
                id: peer.id,
                handle,
            });
        }
        self.sources = synchronized;
        self.peers_published = true;
    }

    /// The opaque identity of the source under a session-local ordinal, when the list still holds it.
    fn source_id(&self, handle: i32) -> Option<PeerId> {
        if !self.peers_published {
            return None;
        }
        self.sources
            .iter()
            .find(|slot| slot.handle == handle)
            .map(|slot| slot.id)
    }

    /// Starts the targeted reads the confirmed model's protocol needs next to the bulk state.
    ///
    /// The D1301 reports its alarm list and auto-stop timer through separate requests instead of its state
    /// response, so the two pages that show them are filled from the same typed commands the command line uses.
    /// One start per attempt: a view of the same connection keeps the report instead of restarting (and aborting) a
    /// read already in flight, while [`apply_readout`](Self::apply_readout) starts the one retry of a generation
    /// whose report failed. A report of a replaced connection is dropped instead of being shown under the new one.
    fn read_targeted_reports(&mut self) -> bool {
        if let Some(waiting) = self.readout_waiting.take() {
            waiting.abort();
        }
        let Some(confirmed) = self.confirmed else {
            return false;
        };
        if !self.connection_ready || self.blocked.is_some() {
            return false;
        }
        let capabilities = confirmed.model.capabilities();
        if !capabilities.auto_stop_timer && !capabilities.alarms {
            return true;
        }
        let Some(handle) = self.session.handle() else {
            return false;
        };
        self.readout_attempts = self.readout_attempts.saturating_add(1);
        let generation = self.generation;
        let epoch = self.epoch;
        let dispatch = self.dispatch.clone();
        self.readout_waiting = Some(self.runtime.spawn(async move {
            let mut reports = Vec::new();
            if capabilities.auto_stop_timer {
                let result = match handle
                    .dispatch_in_generation(SessionCommand::ReadAutoStopTimer, generation)
                {
                    Ok(pending) => match pending.wait().await {
                        Ok(CommandOutcome::AutoStopTimer(timer)) => Ok(timer),
                        Ok(other) => Err(format!("unexpected auto-stop timer outcome: {other:?}")),
                        Err(error) => Err(format!("{error:?}")),
                    },
                    Err(error) => Err(format!("{error:?}")),
                };
                reports.push(TargetedReport::AutoStopTimer(result));
            }
            if capabilities.alarms {
                let result =
                    match handle.dispatch_in_generation(SessionCommand::ReadAlarms, generation) {
                        Ok(pending) => match pending.wait().await {
                            Ok(CommandOutcome::Alarms(alarms)) => Ok(alarms),
                            Ok(other) => Err(format!("unexpected alarm list outcome: {other:?}")),
                            Err(error) => Err(format!("{error:?}")),
                        },
                        Err(error) => Err(format!("{error:?}")),
                    };
                reports.push(TargetedReport::Alarms(result));
            }
            dispatch(Event::ReadoutFinished {
                epoch,
                report: ReadoutReport {
                    generation,
                    reports,
                },
            });
        }));
        true
    }

    /// Applies the targeted reports of the shown connection to the pages that read them.
    ///
    /// A report that failed starts the generation's one retry, because a later view of the same connection does not
    /// restart the read: without the retry the Sleep and Alarms pages would stay unavailable for the rest of a
    /// connection after one transient timeout. Once both attempts of a generation have failed the rows keep the
    /// typed cause and wait for the next connection, which starts its own reads.
    pub(super) fn apply_readout(&mut self, report: ReadoutReport) {
        if report.generation != self.generation {
            return;
        }
        let mut failed = false;
        for report in report.reports {
            match report {
                TargetedReport::AutoStopTimer(Ok(timer)) => {
                    self.readout.auto_stop_timer = Some(timer);
                    self.readout.auto_stop_timer_error = None;
                }
                TargetedReport::AutoStopTimer(Err(error)) => {
                    self.readout.auto_stop_timer = None;
                    self.readout.auto_stop_timer_error = Some(error);
                    failed = true;
                }
                TargetedReport::Alarms(Ok(alarms)) => {
                    self.readout.alarms = Some(alarms);
                    self.readout.alarms_error = None;
                }
                TargetedReport::Alarms(Err(error)) => {
                    self.readout.alarms = None;
                    self.readout.alarms_error = Some(error);
                    failed = true;
                }
            }
        }
        if failed && self.readout_started && self.readout_attempts < READOUT_ATTEMPTS {
            self.readout_started = self.read_targeted_reports();
        }
    }

    /// Publishes the typed end of one settings command.
    ///
    /// A fresh read-back (`Applied`/`AlreadyInState`), an acknowledgement of an action or a targeted report is the
    /// typed end of its own contract: the acknowledgement never becomes a value the page shows, because the
    /// confirmed snapshot the shell keeps is the only value source. A write the device did not confirm is the
    /// window's usual failure banner.
    pub(super) fn apply_report(&mut self, window: &AppWindow, report: settings::Report) {
        // A result without a request the window is waiting for belongs to a superseded command; it must not
        // resolve or replace the banner of the command actually shown.
        let Some(token) = self.pending.take() else {
            return;
        };
        self.busy = false;
        self.waiting = None;
        if report.generation != self.generation {
            return;
        }
        match &report.end {
            End::Outcome(outcome) => match outcome.as_ref() {
                CommandOutcome::Applied(state) | CommandOutcome::AlreadyInState(state) => {
                    if report.revision >= self.revision {
                        self.confirmed = Some(*state);
                    }
                    self.banner.succeed(window, token);
                }
                CommandOutcome::Accepted(state) => {
                    // The device acknowledged the action; it reports no value, so the page keeps whatever the
                    // confirmed state says and never echoes the requested one.
                    if report.revision >= self.revision {
                        self.confirmed = Some(*state);
                    }
                    self.banner.succeed(window, token);
                }
                CommandOutcome::AutoStopTimer(timer) => {
                    self.readout.auto_stop_timer = Some(*timer);
                    self.readout.auto_stop_timer_error = None;
                    self.banner.succeed(window, token);
                }
                CommandOutcome::Alarms(alarms) => {
                    self.readout.alarms = Some(alarms.clone());
                    self.readout.alarms_error = None;
                    self.banner.succeed(window, token);
                }
                // A diagnostic probe is not a settings command; an unexpected
                // probe outcome neither changes the page nor the banner.
                CommandOutcome::Probe(_) => {}
            },
            End::Command(error) => self.banner.fail(
                window,
                token,
                banner::tone_of_outcome(&Err(error.clone())).unwrap_or(FailureTone::Unconfirmed),
            ),
            End::Dispatch(error) => {
                self.banner
                    .fail(window, token, banner::tone_of_dispatch_error(error));
            }
        }
    }

    /// Sets a shared-catalog setting from the edit its row reported.
    ///
    /// The row's option index, range value or press is translated by the same catalog entry that published the
    /// row, so the window sends the device the option code and command the command line would. An id this window
    /// does not show, or a value the confirmed state cannot express, is refused in `submit` before any frame.
    pub(super) fn set_value(&mut self, window: &AppWindow, id: &str, edit: RowEdit) {
        let Ok(setting) = id.parse::<SettingId>() else {
            return;
        };
        self.submit(window, SettingRequest::Catalog { setting, edit }, None);
    }

    /// Enables or disables LDAC through the session.
    pub(super) fn set_ldac(&mut self, window: &AppWindow, enabled: bool) {
        self.submit(window, SettingRequest::Ldac(enabled), None);
    }

    /// Shows or hides one charging-case feature through the session.
    pub(super) fn set_case_feature(
        &mut self,
        window: &AppWindow,
        feature: CaseFeature,
        enabled: bool,
    ) {
        self.submit(window, SettingRequest::CaseFeature(feature, enabled), None);
    }

    /// Sets the charging case's prompt language from its select row's index.
    pub(super) fn set_case_language(&mut self, window: &AppWindow, index: usize) {
        let Some(language) = [
            CaseLanguage::Japanese,
            CaseLanguage::English,
            CaseLanguage::Chinese,
        ]
        .get(index)
        .copied() else {
            return;
        };
        self.submit(window, SettingRequest::CaseLanguage(language), None);
    }

    /// Enables or disables simultaneous connections to two devices.
    pub(super) fn set_dual_connections(&mut self, window: &AppWindow, enabled: bool) {
        self.submit(window, SettingRequest::DualConnections(enabled), None);
    }

    /// Sets one button gesture from the option index its row shows.
    ///
    /// Returns whether this binding owns the row: the earbud gesture table and the single double-press choice do,
    /// so their rows keep the window's own translation of the action names; every other button layout is a shared
    /// catalog row.
    pub(super) fn set_button(&mut self, window: &AppWindow, id: &str, index: usize) -> bool {
        let Some(confirmed) = self.confirmed else {
            return false;
        };
        let setting: &'static str = SettingId::DoublePress.into();
        if id == setting {
            let action = if index == 0 { Some(7) } else { None };
            self.submit(window, SettingRequest::DoublePress(action), None);
            return true;
        }
        let Some(button) = A3954_BUTTONS.into_iter().find(|button| {
            let button: &'static str = family_setting_id(*button).into();
            button == id
        }) else {
            return false;
        };
        let Some(tws_connected) = confirmed.tws_connected else {
            return true;
        };
        let Some(actions) = confirmed.model.family_button_actions(button) else {
            return true;
        };
        let mut options: Vec<u8> = actions.to_vec();
        options.push(DISABLED_ACTION);
        let Some(action) = options.get(index).copied() else {
            return true;
        };
        self.submit(
            window,
            SettingRequest::Button {
                button,
                action: (action != DISABLED_ACTION).then_some(action),
                tws_connected,
            },
            None,
        );
        true
    }

    /// Resets every button gesture to the device's defaults.
    pub(super) fn reset_buttons(&mut self, window: &AppWindow) {
        self.submit(window, SettingRequest::ResetButtons, None);
    }

    /// Forgets the remembered source under a session-local ordinal.
    pub(super) fn forget_source(&mut self, window: &AppWindow, index: i32) {
        self.submit(window, SettingRequest::ForgetSource(index), None);
    }

    /// Repeats the exact request the banner belongs to.
    pub(super) fn retry(
        &mut self,
        window: &AppWindow,
        request: SettingRequest,
        token: CommandToken,
    ) {
        self.submit(window, request, Some(token));
    }

    /// Submits one typed settings command and watches it on the runtime.
    ///
    /// `retry` passes the identity of the banner it repeats instead of starting a new one, so a successful retry
    /// resolves the banner the user saw.
    fn submit(&mut self, window: &AppWindow, request: SettingRequest, retry: Option<CommandToken>) {
        if self.busy || self.blocked.is_some() {
            return;
        }
        let Some(confirmed) = self.confirmed else {
            return;
        };
        // The remembered source is addressed by its opaque identity, resolved from the list the window shows.
        let command = if let SettingRequest::ForgetSource(handle) = request {
            let Some(id) = self.source_id(handle) else {
                return;
            };
            SettingCommand::Session(SessionCommand::ForgetPeer { id })
        } else {
            let Some(command) = request.command(&confirmed, &self.readout) else {
                return;
            };
            command
        };
        let Some(handle) = self.session.handle() else {
            return;
        };
        let generation = self.generation;
        let epoch = self.epoch;
        let token = retry.unwrap_or_else(|| {
            self.banner
                .submit(generation, RetryAction::Setting(request))
        });
        let finished = move |finished: commands::Finished| Event::SettingsFinished {
            epoch,
            report: settings::Report {
                area: request.area(),
                generation: finished.generation,
                revision: finished.revision,
                end: finished.end,
            },
        };
        let waiting = match command {
            SettingCommand::Session(command) => {
                match commands::submit(
                    &handle,
                    generation,
                    command,
                    &self.runtime,
                    &self.dispatch,
                    finished,
                ) {
                    Ok(waiting) => waiting,
                    Err(error) => {
                        self.banner
                            .fail(window, token, banner::tone_of_dispatch_error(&error));
                        return;
                    }
                }
            }
            SettingCommand::SleepAudio(action) => {
                match submit_sleep_audio(
                    &handle,
                    generation,
                    action,
                    &self.runtime,
                    &self.dispatch,
                    finished,
                ) {
                    Ok(waiting) => waiting,
                    Err(error) => {
                        self.banner
                            .fail(window, token, banner::tone_of_dispatch_error(&error));
                        return;
                    }
                }
            }
        };
        self.busy = true;
        self.pending = Some(token);
        self.waiting = Some(waiting);
    }
}

/// One targeted device report the pages need, with the typed cause when the session could not read it.
pub(super) enum TargetedReport {
    /// The D1301 `15 03` auto-stop timer report.
    AutoStopTimer(Result<AutoStopTimer, String>),
    /// The D1301 `14 01` alarm list.
    Alarms(Result<Vec<Alarm>, String>),
}

/// The targeted reports of one connection, handed to the UI thread as one event.
pub(super) struct ReadoutReport {
    /// The connection generation the reads were admitted for.
    pub(super) generation: u64,
    pub(super) reports: Vec<TargetedReport>,
}

/// Submits the D1301 auto-switch-once-asleep choice as one user action and one typed result.
///
/// The enable flag is written first and the action is sent only when the confirmed state does not already carry
/// it, so choosing the reported value still goes through the session's fresh pre-read. The last write's
/// read-back is the result the page reports: a failed flag leaves the action unsent, and a failed action reports
/// its own typed cause while the flag is already confirmed.
fn submit_sleep_audio(
    handle: &openscl4_session::SessionHandle,
    generation: u64,
    action: Option<PostSleepAudio>,
    runtime: &tokio::runtime::Handle,
    dispatch: &Dispatch,
    finished: impl FnOnce(commands::Finished) -> Event + Send + 'static,
) -> Result<tokio::task::JoinHandle<()>, DispatchError> {
    let enabled = action.is_some();
    let first = handle
        .dispatch_in_generation(SessionCommand::SetAutoSwitchOnceAsleep(enabled), generation)?;
    let handle = handle.clone();
    let dispatch = Arc::clone(dispatch);
    Ok(runtime.spawn(async move {
        let (result, mut revision) = first.wait_with_revision().await;
        let end = match result {
            Err(error) => End::Command(error),
            Ok(outcome) => {
                let action_pending = action.filter(|action| {
                    state_of(&outcome).and_then(|state| state.sleep_audio.map(|audio| audio.action))
                        != Some(*action)
                });
                match action_pending {
                    None => End::Outcome(Box::new(outcome)),
                    Some(action) => match handle.dispatch_in_generation(
                        SessionCommand::SetPostSleepAudio(action),
                        generation,
                    ) {
                        Ok(pending) => {
                            let (result, action_revision) = pending.wait_with_revision().await;
                            revision = action_revision;
                            match result {
                                Ok(outcome) => End::Outcome(Box::new(outcome)),
                                Err(error) => End::Command(error),
                            }
                        }
                        Err(error) => End::Dispatch(error),
                    },
                }
            }
        };
        dispatch(finished(commands::Finished {
            generation,
            revision,
            end,
        }));
    }))
}

/// The confirmed snapshot a command outcome carries, for the outcomes that carry one.
fn state_of(outcome: &CommandOutcome) -> Option<&DeviceState> {
    match outcome {
        CommandOutcome::Applied(state)
        | CommandOutcome::AlreadyInState(state)
        | CommandOutcome::Accepted(state) => Some(state),
        CommandOutcome::AutoStopTimer(_) | CommandOutcome::Alarms(_) => None,
        // A diagnostic probe result carries no device snapshot.
        CommandOutcome::Probe(_) => None,
    }
}

/// The groups the shared catalog exposes for one confirmed state and readout, with the ids in the device order.
///
/// The catalog lists a setting only while the confirmed state reports it and the session exposes a command for it,
/// and it gives the legacy setting id and category. The grouping rule is the one both clients share, so a setting
/// lands on the same page here as in the release window.
pub(super) fn catalog_groups(
    confirmed: &DeviceState,
    readout: &Readout,
) -> Vec<(SettingGroup, Vec<SettingId>)> {
    let mut grouped: Vec<(SettingGroup, Vec<SettingId>)> = Vec::new();
    for (category, ids) in catalog::categories(confirmed, readout) {
        let category = category.to_string();
        for id in ids {
            let name: &'static str = id.into();
            let group = setting_group(name, Some(category.as_str()));
            match grouped.iter_mut().find(|(known, _)| *known == group) {
                Some((_, settings)) => settings.push(id),
                None => grouped.push((group, vec![id])),
            }
        }
    }
    grouped
}

/// The confirmed information rows of the About page.
///
/// The firmware row comes first, in the card's own combined
/// `left / right / case / device` order. The charging, TWS and host-device rows
/// are the shared catalog's information settings: a row appears only while the
/// confirmed state reports it, and its text is the catalog's translated phrase,
/// so the page shows the same wording the release window showed for the flag.
pub(super) fn information_rows(
    confirmed: &DeviceState,
    readout: &Readout,
    localized: &LocalizedText,
) -> Vec<SettingRow> {
    let mut rows = vec![info_row(
        localized,
        SettingId::FirmwareVersion,
        super::app_wiring::firmware_text(confirmed),
    )];
    for setting in [
        SettingId::IsCharging,
        SettingId::IsChargingLeft,
        SettingId::IsChargingRight,
        SettingId::TwsStatus,
        SettingId::HostDevice,
        // Wave 3: the read-only sub-mode information of the packed families and
        // the D1202 family, and the wind-detection flag of the extended blocks,
        // reported by the same catalog as the other rows.
        SettingId::AdaptiveNoiseCanceling,
        SettingId::SinglePress,
        SettingId::WindNoiseDetected,
    ] {
        let Some(LibrarySetting::Information {
            translated_value, ..
        }) = catalog::setting(confirmed, readout, setting)
        else {
            continue;
        };
        rows.push(info_row(localized, setting, translated_value));
    }
    rows
}

/// The groups whose pages the shared section rule offers: the catalog's groups plus About, which the window fills
/// from the confirmed identity even when the catalog exposes no information setting.
pub(super) fn page_groups(confirmed: &DeviceState, readout: &Readout) -> Vec<SettingGroup> {
    let mut groups: Vec<SettingGroup> = catalog_groups(confirmed, readout)
        .into_iter()
        .map(|(group, _)| group)
        .collect();
    if !groups.contains(&SettingGroup::About) {
        groups.push(SettingGroup::About);
    }
    groups
}

/// The page of a groups-rule group, as the release window maps its section pages.
fn setting_group_of(page: Page) -> Option<SettingGroup> {
    match page {
        Page::Controls => Some(SettingGroup::Controls),
        Page::Comfort => Some(SettingGroup::Comfort),
        Page::Power => Some(SettingGroup::Power),
        Page::Connections => Some(SettingGroup::Connections),
        Page::Case => Some(SettingGroup::Case),
        Page::Effects => Some(SettingGroup::SoundEffects),
        Page::Sleep => Some(SettingGroup::Sleep),
        Page::Lights => Some(SettingGroup::Lights),
        Page::Alarms => Some(SettingGroup::Alarms),
        Page::Other => Some(SettingGroup::Other),
        _ => None,
    }
}

/// Whether a side-specific row belongs to the earbud side the Controls page shows.
fn side_matches(id: &str, side: crate::ControlSide) -> bool {
    if id.starts_with("left") {
        return side != crate::ControlSide::Right;
    }
    if id.starts_with("right") {
        return side != crate::ControlSide::Left;
    }
    true
}

/// The ids of the rows a page already built, so the catalog rows do not show them a second time.
fn panel_row_ids(panels: &[SettingsPanel]) -> Vec<String> {
    panels
        .iter()
        .flat_map(|panel| {
            panel
                .rows
                .iter()
                .map(|row| row.id.to_string())
                .collect::<Vec<_>>()
        })
        .collect()
}

/// Splits one page's catalog rows into the panels the release window shows them in.
fn split_catalog_panels(page: Page, rows: Vec<SettingRow>) -> Vec<SettingsPanel> {
    let panel = |kind, rows: Vec<SettingRow>| {
        (!rows.is_empty()).then(|| SettingsPanel {
            kind,
            rows: ModelRc::new(VecModel::from(rows)),
        })
    };
    match page {
        Page::Comfort => {
            let (volume, plain): (Vec<_>, Vec<_>) = rows
                .into_iter()
                .partition(|row| LIMIT_HIGH_VOLUME_IDS.contains(&row.id.as_str()));
            [
                panel(PanelKind::Plain, plain),
                panel(PanelKind::Volume, volume),
            ]
            .into_iter()
            .flatten()
            .collect()
        }
        Page::Power => {
            let (power_off, plain): (Vec<_>, Vec<_>) =
                rows.into_iter().partition(|row| row.id == "powerOff");
            [
                panel(PanelKind::Plain, plain),
                panel(PanelKind::PowerOff, power_off),
            ]
            .into_iter()
            .flatten()
            .collect()
        }
        Page::Controls => {
            let (cycle, plain): (Vec<_>, Vec<_>) = rows
                .into_iter()
                .partition(|row| MODE_CYCLE_IDS.contains(&row.id.as_str()));
            [
                panel(PanelKind::Cycle, cycle),
                panel(PanelKind::Plain, plain),
            ]
            .into_iter()
            .flatten()
            .collect()
        }
        Page::Case => [panel(PanelKind::CaseStatus, rows)]
            .into_iter()
            .flatten()
            .collect(),
        _ => [panel(PanelKind::Plain, rows)]
            .into_iter()
            .flatten()
            .collect(),
    }
}

/// One option label of a catalog select.
///
/// The shared catalog publishes the displayed English value of each option; the window's localization catalogue
/// translates that value, so a stable code such as `5m` or `10s` never reaches the page and the two settings that
/// share the `10s` code keep their own words. A value the catalogue has no branch for stays as its English source.
fn displayed_label(localized: &LocalizedText, displayed: &str) -> slint::SharedString {
    localized.invoke_option(displayed.into())
}

/// The high-volume limiter settings the Comfort page shows in its own panel.
const LIMIT_HIGH_VOLUME_IDS: [&str; 3] = [
    "limitHighVolume",
    "limitHighVolumeDbLimit",
    "limitHighVolumeRefreshRate",
];

/// The ambient-mode cycle settings the Controls page shows in its own panel.
const MODE_CYCLE_IDS: [&str; 3] = [
    "normalModeInCycle",
    "transparencyModeInCycle",
    "noiseCancelingModeInCycle",
];

/// The shared setting id's stable string, which is what a row id and the release window's translation key use.
fn setting_id_str(setting: SettingId) -> &'static str {
    setting.into()
}

/// The side of a family button layout.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Side {
    Left,
    Right,
}

/// The setting id of one family button.
fn family_setting_id(button: FamilyButton) -> SettingId {
    match button {
        FamilyButton::LeftSinglePress => SettingId::LeftSinglePress,
        FamilyButton::RightSinglePress => SettingId::RightSinglePress,
        FamilyButton::LeftDoublePress => SettingId::LeftDoublePress,
        FamilyButton::RightDoublePress => SettingId::RightDoublePress,
        FamilyButton::LeftTriplePress => SettingId::LeftTriplePress,
        FamilyButton::RightTriplePress => SettingId::RightTriplePress,
        FamilyButton::LeftLongPress => SettingId::LeftLongPress,
        FamilyButton::RightLongPress => SettingId::RightLongPress,
        FamilyButton::LeftSlideUp => SettingId::LeftSlideUp,
        FamilyButton::RightSlideUp => SettingId::RightSlideUp,
        FamilyButton::LeftSlideDown => SettingId::LeftSlideDown,
        FamilyButton::RightSlideDown => SettingId::RightSlideDown,
    }
}

/// The side a family button belongs to.
fn button_side(button: FamilyButton) -> Side {
    match button {
        FamilyButton::LeftSinglePress
        | FamilyButton::LeftDoublePress
        | FamilyButton::LeftTriplePress
        | FamilyButton::LeftLongPress
        | FamilyButton::LeftSlideUp
        | FamilyButton::LeftSlideDown => Side::Left,
        FamilyButton::RightSinglePress
        | FamilyButton::RightDoublePress
        | FamilyButton::RightTriplePress
        | FamilyButton::RightLongPress
        | FamilyButton::RightSlideUp
        | FamilyButton::RightSlideDown => Side::Right,
    }
}

/// The index of a confirmed prompt language in the measured order the select row shows.
fn case_language_index(language: CaseLanguage) -> i32 {
    match language {
        CaseLanguage::Japanese => 0,
        CaseLanguage::English => 1,
        CaseLanguage::Chinese => 2,
    }
}

/// The label of a row this binding builds itself: the window's localization catalogue by the shared setting id,
/// with the library's own label as the fallback.
fn row_label(localized: &LocalizedText, setting: SettingId) -> slint::SharedString {
    localized.invoke_setting_label(setting_id_str(setting).into(), setting.translate().into())
}

fn toggle_row(
    localized: &LocalizedText,
    setting: SettingId,
    checked: bool,
    enabled: bool,
    reason: &str,
) -> SettingRow {
    SettingRow {
        id: setting_id_str(setting).into(),
        kind: RowKind::Toggle,
        label: row_label(localized, setting),
        enabled,
        reason: reason.into(),
        checked,
        options: ModelRc::new(VecModel::default()),
        index: 0,
        minimum: 0,
        maximum: 0,
        step: 0,
        value: 0,
        text: slint::SharedString::default(),
    }
}

fn select_row(
    localized: &LocalizedText,
    setting: SettingId,
    options: Vec<slint::SharedString>,
    index: i32,
    enabled: bool,
    reason: &str,
) -> SettingRow {
    SettingRow {
        id: setting_id_str(setting).into(),
        kind: RowKind::Select,
        label: row_label(localized, setting),
        enabled,
        reason: reason.into(),
        checked: false,
        options: ModelRc::new(VecModel::from(options)),
        index,
        minimum: 0,
        maximum: 0,
        step: 0,
        value: 0,
        text: slint::SharedString::default(),
    }
}

fn list_row(
    localized: &LocalizedText,
    setting: SettingId,
    options: Vec<slint::SharedString>,
    enabled: bool,
    reason: &str,
) -> SettingRow {
    SettingRow {
        id: setting_id_str(setting).into(),
        kind: RowKind::List,
        label: row_label(localized, setting),
        enabled,
        reason: reason.into(),
        checked: false,
        options: ModelRc::new(VecModel::from(options)),
        index: 0,
        minimum: 0,
        maximum: 0,
        step: 0,
        value: 0,
        text: slint::SharedString::default(),
    }
}

fn action_row(
    localized: &LocalizedText,
    setting: SettingId,
    enabled: bool,
    reason: &str,
) -> SettingRow {
    SettingRow {
        id: setting_id_str(setting).into(),
        kind: RowKind::Action,
        label: row_label(localized, setting),
        enabled,
        reason: reason.into(),
        checked: false,
        options: ModelRc::new(VecModel::default()),
        index: 0,
        minimum: 0,
        maximum: 0,
        step: 0,
        value: 0,
        text: slint::SharedString::default(),
    }
}

fn info_row(localized: &LocalizedText, setting: SettingId, text: String) -> SettingRow {
    SettingRow {
        id: setting_id_str(setting).into(),
        kind: RowKind::Info,
        label: row_label(localized, setting),
        enabled: true,
        reason: slint::SharedString::default(),
        checked: false,
        options: ModelRc::new(VecModel::default()),
        index: 0,
        minimum: 0,
        maximum: 0,
        step: 0,
        value: 0,
        text: text.into(),
    }
}

/// The on/off settings the overview can show as quick toggles: the toggles the shared catalog reports for the
/// confirmed state, in the catalog's own order.
pub(super) fn available_quick_toggle_ids(
    confirmed: &DeviceState,
    readout: &Readout,
) -> Vec<SettingId> {
    let mut ids = Vec::new();
    for (_, settings) in catalog::categories(confirmed, readout) {
        for id in settings {
            let reported = catalog::setting(confirmed, readout, id);
            if matches!(reported, Some(LibrarySetting::Toggle { .. })) && !ids.contains(&id) {
                ids.push(id);
            }
        }
    }
    ids
}

/// The quick toggles of the overview: the chosen ones, and every available one with whether it is chosen, for the
/// chooser.
///
/// The shared client rule picks the shown ids (LDAC is the default when nothing was chosen), and the shared
/// catalog decides which toggles the confirmed state reports. A toggle keeps its current value while it cannot be
/// changed; the reason it cannot be changed is the shared availability wording, or the page's own blocked wording
/// while the session accepts no write at all.
pub(super) fn quick_toggles(
    localized: &LocalizedText,
    confirmed: &DeviceState,
    readout: &Readout,
    chosen: Option<&[String]>,
    write_ready: bool,
    blocked_text: &str,
) -> (Vec<QuickToggle>, Vec<QuickToggle>) {
    let available = available_quick_toggle_ids(confirmed, readout);
    let names: Vec<&str> = available.iter().map(|id| setting_id_str(*id)).collect();
    let ids = openscq30_lib::client::quick_toggles::quick_toggle_ids(chosen, &names);
    let mut quick_toggle = |id: SettingId| {
        quick_toggle_view(localized, confirmed, readout, id, write_ready, blocked_text)
    };
    let shown = ids
        .iter()
        .filter_map(|ids_name| {
            available
                .iter()
                .copied()
                .find(|id| setting_id_str(*id) == ids_name.as_str())
        })
        .filter_map(&mut quick_toggle)
        .collect();
    let all = available
        .iter()
        .filter_map(|id| {
            let name = setting_id_str(*id);
            quick_toggle(*id).map(|toggle| QuickToggle {
                on: ids.iter().any(|chosen| chosen == name),
                ..toggle
            })
        })
        .collect();
    (shown, all)
}

/// The on/off setting the confirmed state reports as a quick toggle, with the shared availability wording.
fn quick_toggle_view(
    localized: &LocalizedText,
    confirmed: &DeviceState,
    readout: &Readout,
    id: SettingId,
    write_ready: bool,
    blocked_text: &str,
) -> Option<QuickToggle> {
    let Some(LibrarySetting::Toggle { value }) = catalog::setting(confirmed, readout, id) else {
        return None;
    };
    let (enabled, reason) = if id == SettingId::Ldac {
        match ldac_availability(Some(confirmed)) {
            SettingAvailability::Available if write_ready => (true, String::new()),
            SettingAvailability::Available => (false, blocked_text.to_string()),
            SettingAvailability::ReadOnly { reason }
            | SettingAvailability::Unavailable { reason } => {
                (false, reason.translate().to_string())
            }
        }
    } else if write_ready {
        (true, String::new())
    } else {
        (false, blocked_text.to_string())
    };
    Some(QuickToggle {
        id: setting_id_str(id).into(),
        label: row_label(localized, id),
        on: value,
        enabled,
        reason: reason.into(),
    })
}

/// The shared client's availability of the LDAC flag, from the confirmed facts.
///
/// The modular core reports the same measured facts as the legacy setting map, so the read-only reason and its
/// wording come from the shared client rule instead of a window-local copy.
fn ldac_availability(confirmed: Option<&DeviceState>) -> SettingAvailability {
    let (reports_value, write_available) = confirmed.map_or((false, false), |state| {
        (
            state.model.capabilities().ldac_write && state.ldac_enabled().is_some(),
            state.ldac_write_available(),
        )
    });
    availability::ldac_availability(reports_value, write_available)
}

#[cfg(test)]
mod tests {
    use std::str::FromStr;
    use std::sync::{Arc, mpsc};

    use openscl4_models::{D1202_SERVICE_ID, D1202C_SERVICE_ID, ModelDriver};
    use openscl4_session::{ReconnectPolicy, SessionRunner};
    use openscl4_transport::{ConnectTarget, RedactedMac, TransportProvider};
    use openscl4_transport_mock::{
        VirtualA3005, VirtualA3027, VirtualA3030, VirtualA3031, VirtualA3033, VirtualA3035,
        VirtualA3040, VirtualA3062, VirtualA3330, VirtualA3388, VirtualA3876, VirtualA3909,
        VirtualA3926, VirtualA3930, VirtualA3931, VirtualA3933, VirtualA3935, VirtualA3936,
        VirtualA3939, VirtualA3944, VirtualA3945, VirtualA3947, VirtualA3948, VirtualA3949,
        VirtualA3951, VirtualA3952, VirtualA3953, VirtualA3955, VirtualA3957, VirtualA3959,
        VirtualA3968, VirtualD1101, VirtualD1202, VirtualD1202C, VirtualD1301,
    };

    use super::*;
    use crate::pilot::{Dispatch, build_runtime, lifecycle};
    use crate::test_window::hold_window;

    /// A window on the software platform, so the binding publishes without a display.
    fn headless_window() -> AppWindow {
        hold_window();
        use slint::platform::{
            Platform, PlatformError, WindowAdapter,
            software_renderer::{MinimalSoftwareWindow, RepaintBufferType},
        };
        struct Headless;
        impl Platform for Headless {
            fn create_window_adapter(
                &self,
            ) -> Result<std::rc::Rc<dyn WindowAdapter>, PlatformError> {
                Ok(MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer))
            }
        }
        slint::platform::set_platform(Box::new(Headless))
            .expect("this test thread's Slint context is free");
        AppWindow::new().expect("the release window opens in tests")
    }

    /// The D1301's ready view, from the virtual responder the device-settings pages replay.
    fn ready_d1301(
        runtime: &tokio::runtime::Runtime,
    ) -> (openscl4_session::SessionHandle, SessionView) {
        runtime.block_on(async {
            let handle =
                lifecycle::start_virtual_session(ModelDriver::D1301).expect("a D1301 responder");
            let mut views = handle.subscribe();
            loop {
                let current = views.borrow_and_update().clone();
                if matches!(current.connection, ConnectionState::Ready(_))
                    && current.last_confirmed.is_some()
                {
                    return (handle, Arc::unwrap_or_clone(current));
                }
                views
                    .changed()
                    .await
                    .expect("the virtual session stays open");
            }
        })
    }

    /// The measured virtual Liberty 4 Pro state from `core/data`, decoded by its own driver.
    fn a3954_state() -> DeviceState {
        let bytes = include_bytes!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../core/data/a3954-pilot-state.bin"
        ));
        let mut decoder = openscl4_protocol::FrameDecoder::default();
        decoder.push(bytes);
        let frame = decoder
            .next_frame()
            .expect("the fixture frame decodes")
            .expect("a complete frame");
        ModelDriver::A3954
            .decode_state(&frame.body)
            .expect("the measured state is valid for the A3954 driver")
    }

    /// The confirmed state of one virtual model's session, with the link closed after the snapshot.
    fn confirmed_state(
        runtime: &tokio::runtime::Runtime,
        provider: impl TransportProvider,
    ) -> DeviceState {
        runtime.block_on(async {
            let handle = SessionRunner::start_with_policy(
                provider,
                ConnectTarget {
                    mac: RedactedMac::from_octets([0; 6]),
                    service: None,
                },
                ReconnectPolicy::External,
            );
            let mut views = handle.subscribe();
            let state = loop {
                let current = views.borrow_and_update().clone();
                if matches!(current.connection, ConnectionState::Ready(_))
                    && let Some(state) = current.last_confirmed
                {
                    break state;
                }
                views
                    .changed()
                    .await
                    .expect("the virtual session stays open");
            };
            handle.close().await.expect("close the virtual link");
            state
        })
    }

    /// The group and setting ids one model's settings pages must publish after the batch-2 fill.
    type PageExpectations = Vec<(SettingGroup, Vec<&'static str>)>;

    /// The batch-2 single-battery families publish the shared settings pages the release window has: the Q11i's
    /// dual connections and auto power off, and the wearing detection of the A3033/A3027/A3030. The test reads the
    /// same catalog-to-page rule the pages are built from, so the ids it names are the rows those pages draw.
    #[test]
    fn the_single_state_families_publish_their_comfort_power_and_connection_pages() {
        let runtime = build_runtime().expect("the session runtime");
        let cases: Vec<(DeviceState, PageExpectations)> = vec![
            (
                confirmed_state(&runtime, VirtualA3005),
                vec![
                    (SettingGroup::Connections, vec!["dualConnections"]),
                    (SettingGroup::Power, vec!["autoPowerOff"]),
                ],
            ),
            (
                confirmed_state(&runtime, VirtualA3033),
                vec![(SettingGroup::Comfort, vec!["wearingDetection"])],
            ),
            (
                confirmed_state(&runtime, VirtualA3027),
                vec![(SettingGroup::Comfort, vec!["wearingDetection"])],
            ),
            (
                confirmed_state(&runtime, VirtualA3030),
                vec![(SettingGroup::Comfort, vec!["wearingDetection"])],
            ),
        ];
        for (state, expected) in cases {
            let model = state.model;
            let grouped = catalog_groups(&state, &Readout::default());
            let pages = page_groups(&state, &Readout::default());
            for (group, ids) in expected {
                let listed: Vec<&'static str> = grouped
                    .iter()
                    .find(|(known, _)| *known == group)
                    .map(|(_, settings)| {
                        settings
                            .iter()
                            .map(|id| {
                                let name: &'static str = (*id).into();
                                name
                            })
                            .collect()
                    })
                    .unwrap_or_default();
                for id in ids {
                    assert!(
                        listed.contains(&id),
                        "{model:?} publishes {id} on the {group:?} page: {listed:?}"
                    );
                }
                assert!(
                    pages.contains(&group),
                    "{model:?} offers the {group:?} page: {pages:?}"
                );
            }
        }
    }

    /// The wave-3 product rows that already existed in the catalog reach their
    /// release pages for the models that report them.
    #[test]
    fn the_wave_three_catalog_rows_reach_their_device_pages() {
        let runtime = build_runtime().expect("the session runtime");
        let cases: Vec<(DeviceState, Vec<(SettingGroup, &str)>)> = vec![
            // The A3062 registers its own Dolby Audio and side tone flags.
            (
                confirmed_state(&runtime, VirtualA3062),
                vec![
                    (SettingGroup::SoundEffects, "dolbyAudio"),
                    (SettingGroup::Comfort, "sideTone"),
                ],
            ),
            // The A3035 and A3947 report the auto play/pause flag their
            // registrations write.
            (
                confirmed_state(&runtime, VirtualA3035),
                vec![(SettingGroup::Comfort, "autoPlayPause")],
            ),
            (
                confirmed_state(&runtime, VirtualA3947),
                vec![(SettingGroup::Comfort, "autoPlayPause")],
            ),
            // The paired layouts report the measured touch-tone flag.
            (
                confirmed_state(&runtime, VirtualA3330),
                vec![(SettingGroup::Controls, "touchTone")],
            ),
            (
                confirmed_state(&runtime, VirtualA3388),
                vec![(SettingGroup::Controls, "touchTone")],
            ),
            // The D1202 family reports the spatial-audio controls and their mode.
            (
                confirmed_state_with_service(&runtime, VirtualD1202, Some(D1202_SERVICE_ID)),
                vec![
                    (SettingGroup::SoundEffects, "spatialAudio"),
                    (SettingGroup::SoundEffects, "spatialAudioMode"),
                ],
            ),
            (
                confirmed_state_with_service(&runtime, VirtualD1202C, Some(D1202C_SERVICE_ID)),
                vec![
                    (SettingGroup::SoundEffects, "spatialAudio"),
                    (SettingGroup::SoundEffects, "spatialAudioMode"),
                ],
            ),
        ];
        for (state, expected) in cases {
            let model = state.model;
            let grouped = catalog_groups(&state, &Readout::default());
            for (group, id) in expected {
                let listed: Vec<&'static str> = grouped
                    .iter()
                    .find(|(known, _)| *known == group)
                    .map(|(_, settings)| {
                        settings
                            .iter()
                            .map(|id| {
                                let name: &'static str = (*id).into();
                                name
                            })
                            .collect()
                    })
                    .unwrap_or_default();
                assert!(
                    listed.contains(&id),
                    "{model:?} publishes {id} on the {group:?} page: {listed:?}"
                );
            }
        }
    }

    /// The wave-3 read-only information lands on the About page.
    #[test]
    fn the_wave_three_information_rows_are_published_on_about() {
        let runtime = build_runtime().expect("the session runtime");
        let window = headless_window();
        let localized = window.global::<LocalizedText>();
        let cases: Vec<(DeviceState, Vec<&str>)> = vec![
            (
                confirmed_state(&runtime, VirtualA3035),
                vec!["adaptiveNoiseCanceling", "singlePress"],
            ),
            (confirmed_state(&runtime, VirtualA3040), vec!["singlePress"]),
            (
                confirmed_state(&runtime, VirtualA3062),
                vec!["adaptiveNoiseCanceling", "singlePress"],
            ),
            (
                confirmed_state_with_service(&runtime, VirtualD1202, Some(D1202_SERVICE_ID)),
                vec!["adaptiveNoiseCanceling"],
            ),
            (
                confirmed_state_with_service(&runtime, VirtualD1202C, Some(D1202C_SERVICE_ID)),
                vec!["adaptiveNoiseCanceling"],
            ),
            // The extended blocks report the read-only adaptive level and the
            // wind-detection flag their registrations expose.
            (
                confirmed_state(&runtime, VirtualA3947),
                vec!["adaptiveNoiseCanceling"],
            ),
            (
                confirmed_state(&runtime, VirtualA3955),
                vec!["adaptiveNoiseCanceling", "windNoiseDetected"],
            ),
            (
                confirmed_state(&runtime, VirtualA3959),
                vec!["adaptiveNoiseCanceling", "windNoiseDetected"],
            ),
            (
                confirmed_state(&runtime, VirtualA3952),
                vec!["adaptiveNoiseCanceling"],
            ),
            (
                confirmed_state(&runtime, VirtualA3936),
                vec!["adaptiveNoiseCanceling", "windNoiseDetected"],
            ),
            (
                confirmed_state(&runtime, VirtualA3968),
                vec!["adaptiveNoiseCanceling", "windNoiseDetected"],
            ),
            (
                confirmed_state(&runtime, VirtualA3957),
                vec!["windNoiseDetected"],
            ),
        ];
        for (state, expected) in cases {
            let model = state.model;
            let rows = information_rows(&state, &Readout::default(), &localized);
            let ids: Vec<String> = rows.iter().map(|row| row.id.to_string()).collect();
            for id in expected {
                assert!(
                    ids.iter().any(|known| known == id),
                    "{model:?} publishes the {id} information row: {ids:?}"
                );
            }
        }
    }

    /// The overview shows the shared client's default quick toggle from the confirmed state: LDAC, marked as the
    /// chosen one in the chooser's list of the device's on/off settings.
    #[test]
    fn the_default_quick_toggle_is_ldac_from_the_confirmed_state() {
        let window = headless_window();
        let localized = window.global::<LocalizedText>();
        let confirmed = a3954_state();
        let (shown, all) =
            quick_toggles(&localized, &confirmed, &Readout::default(), None, true, "");

        assert_eq!(
            vec!["ldac"],
            shown
                .iter()
                .map(|toggle| toggle.id.to_string())
                .collect::<Vec<_>>(),
            "the shared rule shows LDAC when nothing was chosen"
        );
        assert!(shown[0].on, "the confirmed value is shown");
        assert!(shown[0].enabled, "a confirmed session can change LDAC");
        assert_eq!("LDAC", shown[0].label.to_string());
        assert!(
            all.iter().any(|toggle| toggle.id == "ldac" && toggle.on),
            "the chooser marks the shown toggle: {:?}",
            all.iter()
                .map(|toggle| toggle.id.to_string())
                .collect::<Vec<_>>()
        );
        assert!(
            all.len() > 1,
            "the chooser lists every on/off setting the device reports"
        );
    }

    /// A quick toggle's label is the window's localized setting name, the same catalogue entry the settings rows
    /// use (#318), not the library's own translated label (#321). The maintained Russian catalogue names the
    /// setting; a setting the catalogue has no branch for keeps the model's label as its fallback.
    #[test]
    fn a_quick_toggle_label_comes_from_the_localized_setting_name() {
        let window = headless_window();
        // The window's language is process-wide; select Russian and restore the source afterwards.
        crate::model::languages::apply(Some("ru"));
        let localized = window.global::<LocalizedText>();
        let confirmed = a3954_state();
        let (_, all) = quick_toggles(&localized, &confirmed, &Readout::default(), None, true, "");

        for toggle in &all {
            let setting =
                SettingId::from_str(toggle.id.as_str()).expect("a quick toggle id is a setting id");
            assert_eq!(
                localized.invoke_setting_label(toggle.id.clone(), setting.translate().into()),
                toggle.label,
                "the quick toggle {} takes its label from the localization catalogue",
                toggle.id
            );
        }

        // The catalogue's Russian words reach the overview, not only the settings rows.
        let label = |id: &str| {
            all.iter()
                .find(|toggle| toggle.id == id)
                .map(|toggle| toggle.label.to_string())
        };
        assert_eq!(
            Some("Подключение к двум устройствам".to_string()),
            label("dualConnections"),
            "the localized setting name is the quick toggle's label"
        );
        assert_eq!(
            Some("Обнаружение наушника в ухе".to_string()),
            label("wearingDetection")
        );

        // Back to the source language for the other window tests.
        crate::model::languages::apply(Some("en"));
    }

    /// The chosen toggles keep the viewer's order, and the chooser drops ids the confirmed device does not report.
    #[test]
    fn the_chosen_quick_toggles_keep_their_order_and_drop_unknown_ids() {
        let window = headless_window();
        let localized = window.global::<LocalizedText>();
        let confirmed = a3954_state();
        let available = available_quick_toggle_ids(&confirmed, &Readout::default());
        assert!(
            available.len() >= 2,
            "the test device has several on/off settings"
        );
        let first = setting_id_str(available[0]).to_string();
        let second = setting_id_str(available[1]).to_string();
        let chosen = vec![
            second.clone(),
            "notARealQuickToggle".to_string(),
            first.clone(),
        ];

        let (shown, _) = quick_toggles(
            &localized,
            &confirmed,
            &Readout::default(),
            Some(&chosen),
            true,
            "",
        );

        assert_eq!(
            vec![second, first],
            shown
                .iter()
                .map(|toggle| toggle.id.to_string())
                .collect::<Vec<_>>(),
            "the chosen order is kept and the unknown id is left out"
        );
    }

    /// A quick toggle of one earbud keeps its confirmed value and says why it cannot be changed, in the shared
    /// client's own words.
    #[test]
    fn a_quick_toggle_with_one_earbud_keeps_its_value_and_says_why() {
        let window = headless_window();
        let localized = window.global::<LocalizedText>();
        let mut confirmed = a3954_state();
        confirmed.tws_connected = Some(false);
        let chosen = ["ldac".to_string()];
        let (shown, _) = quick_toggles(
            &localized,
            &confirmed,
            &Readout::default(),
            Some(&chosen),
            true,
            "",
        );

        let ldac = shown
            .iter()
            .find(|toggle| toggle.id == "ldac")
            .expect("LDAC is a quick toggle of the device");
        assert!(ldac.on, "the current value stays visible");
        assert!(!ldac.enabled, "one earbud makes LDAC read-only");
        assert_eq!(
            "Changing is available when both earbuds are connected",
            ldac.reason.to_string()
        );
    }

    /// A link that accepts no write disables the toggles without inventing a second reason: the window's own
    /// connection banner names the state.
    #[test]
    fn a_blocked_link_disables_the_quick_toggles() {
        let window = headless_window();
        let localized = window.global::<LocalizedText>();
        let confirmed = a3954_state();
        let (shown, _) =
            quick_toggles(&localized, &confirmed, &Readout::default(), None, false, "");
        assert!(
            shown.iter().all(|toggle| !toggle.enabled),
            "a session that accepts no write disables the toggles"
        );
        assert!(
            shown.iter().all(|toggle| toggle.reason.is_empty()),
            "the connection banner names the state instead of a second sentence"
        );
    }

    #[test]
    fn the_targeted_reports_are_started_once_per_connection_generation() {
        let runtime = build_runtime().expect("the session runtime");
        let (handle, view) = ready_d1301(&runtime);
        let window = headless_window();
        let (events, _received) = mpsc::channel();
        let dispatch: Dispatch = Arc::new(move |event| {
            let _ = events.send(event);
        });
        let session = crate::pilot::app_session::SessionRef::new();
        session.set(handle);
        let mut settings = SettingsBinding::new(
            session,
            runtime.handle().clone(),
            dispatch,
            crate::pilot::banner::BannerBinding::new(),
        );
        settings.attach(1);

        settings.apply_view(&window, &view, true);
        assert!(
            settings.readout_started,
            "the ready view starts the targeted reports"
        );
        assert_eq!(1, settings.readout_attempts, "the first attempt starts");
        assert!(
            settings.readout.alarms.is_none(),
            "the report arrives as its own event"
        );

        // The report of the started read is applied to the connection it belongs to.
        settings.apply_readout(ReadoutReport {
            generation: view.generation,
            reports: vec![TargetedReport::Alarms(Ok(Vec::new()))],
        });
        assert!(settings.readout.alarms.is_some());
        assert_eq!(
            1, settings.readout_attempts,
            "a successful report starts no retry"
        );

        // A later view of the same connection keeps the report: it does not reset the readout or restart (and
        // abort) the read already in flight.
        settings.apply_view(&window, &view, true);
        assert!(
            settings.readout.alarms.is_some(),
            "a later view of the same connection keeps the targeted report"
        );
        assert_eq!(1, settings.readout_attempts, "a view starts no second read");

        // A failed report starts the generation's one retry: a later view of the same connection would not restart
        // the read, so without it the pages would stay unavailable after one transient timeout.
        settings.apply_readout(ReadoutReport {
            generation: view.generation,
            reports: vec![TargetedReport::Alarms(Err("the read timed out".to_owned()))],
        });
        assert_eq!(
            2, settings.readout_attempts,
            "the failed report starts the one retry of the generation"
        );
        assert!(settings.readout.alarms.is_none());
        assert!(settings.readout.alarms_error.is_some());

        // The retry failed too: the declared limitation keeps the rows unavailable until the next connection instead
        // of retrying on every view.
        settings.apply_readout(ReadoutReport {
            generation: view.generation,
            reports: vec![TargetedReport::Alarms(
                Err("the retry timed out".to_owned()),
            )],
        });
        assert_eq!(
            READOUT_ATTEMPTS, settings.readout_attempts,
            "a second failure is the last attempt of the generation"
        );
        settings.apply_view(&window, &view, true);
        assert_eq!(
            READOUT_ATTEMPTS, settings.readout_attempts,
            "a later view of the same connection does not retry a report that failed twice"
        );

        // A new generation is a new connection: it clears the previous link's report and starts its own read.
        let mut next = view;
        next.generation += 1;
        next.revision += 1;
        settings.apply_view(&window, &next, true);
        assert!(
            settings.readout.alarms.is_none(),
            "a new connection starts from its own confirmed reports"
        );
        assert!(
            settings.readout_started,
            "the new generation starts its own targeted reports"
        );
        assert_eq!(
            1, settings.readout_attempts,
            "the new generation starts over with the first attempt"
        );
    }

    /// The batch-3 families publish the shared settings pages for the controls their confirmed state reports: the
    /// button block on the Controls page, the Vortex's touch tone and auto power off, the P20i family's gaming mode
    /// on Sound and effects, and the sleep earbuds' listening modes, sleep choice and prompt flags. The test reads
    /// the same catalog-to-page rule the pages are built from, so the ids it names are the rows those pages draw.
    #[test]
    fn the_remaining_families_publish_their_controls_sleep_and_effect_pages() {
        let runtime = build_runtime().expect("the session runtime");
        let button_block = [
            "leftSinglePress",
            "rightSinglePress",
            "leftDoublePress",
            "rightDoublePress",
            "leftLongPress",
            "rightLongPress",
        ];
        let cases: Vec<(DeviceState, PageExpectations)> = vec![
            (
                confirmed_state(&runtime, VirtualA3031),
                vec![
                    (SettingGroup::Controls, vec!["touchTone"]),
                    (SettingGroup::Power, vec!["autoPowerOff"]),
                ],
            ),
            (
                confirmed_state(&runtime, VirtualA3909),
                vec![(
                    SettingGroup::Controls,
                    vec![
                        "leftDoublePress",
                        "rightDoublePress",
                        "leftLongPress",
                        "rightLongPress",
                    ],
                )],
            ),
            (
                confirmed_state(&runtime, VirtualA3926),
                vec![(
                    SettingGroup::Controls,
                    button_block
                        .iter()
                        .copied()
                        .chain(["resetButtonsToDefault"])
                        .collect(),
                )],
            ),
            (
                confirmed_state(&runtime, VirtualA3930),
                vec![(
                    SettingGroup::Controls,
                    button_block
                        .iter()
                        .copied()
                        .chain(["resetButtonsToDefault"])
                        .collect(),
                )],
            ),
            (
                confirmed_state(&runtime, VirtualA3944),
                vec![(
                    SettingGroup::Controls,
                    button_block.iter().copied().chain(["touchTone"]).collect(),
                )],
            ),
            (
                confirmed_state(&runtime, VirtualA3949),
                vec![
                    (
                        SettingGroup::Controls,
                        button_block
                            .iter()
                            .copied()
                            .chain(["resetButtonsToDefault", "touchTone"])
                            .collect(),
                    ),
                    (SettingGroup::SoundEffects, vec!["gamingMode"]),
                ],
            ),
            (
                confirmed_state(&runtime, VirtualD1301),
                vec![
                    (
                        SettingGroup::Controls,
                        vec![
                            "buttonsEnabled",
                            "leftDoublePress",
                            "rightDoublePress",
                            "leftTriplePress",
                            "rightTriplePress",
                            "resetButtonsToDefault",
                        ],
                    ),
                    (
                        SettingGroup::Sleep,
                        vec![
                            "listeningMode",
                            "defaultListeningMode",
                            "incomingCallsDuringBluetoothMode",
                            "autoSwitchOnceAsleep",
                        ],
                    ),
                    (
                        SettingGroup::Power,
                        vec![
                            "lowBatteryPrompt",
                            "autoPowerOffPrompt",
                            "listeningModePrompt",
                            "noiseCancelingPrompt",
                        ],
                    ),
                ],
            ),
        ];
        for (state, expected) in cases {
            let model = state.model;
            let grouped = catalog_groups(&state, &Readout::default());
            let pages = page_groups(&state, &Readout::default());
            for (group, ids) in expected {
                let listed: Vec<&'static str> = grouped
                    .iter()
                    .find(|(known, _)| *known == group)
                    .map(|(_, settings)| {
                        settings
                            .iter()
                            .map(|id| {
                                let name: &'static str = (*id).into();
                                name
                            })
                            .collect()
                    })
                    .unwrap_or_default();
                for id in ids {
                    assert!(
                        listed.contains(&id),
                        "{model:?} publishes {id} on the {group:?} page: {listed:?}"
                    );
                }
                assert!(
                    pages.contains(&group),
                    "{model:?} offers the {group:?} page: {pages:?}"
                );
            }
        }
    }

    /// The batch-4 families publish the shared settings pages for the controls their confirmed state reports: the
    /// paired button block, the mode-cycle flags and double press of the Space Q45, the buttons and touch tone of the
    /// dual-state families, the gaming mode and wearing detection of the A3945, the high-volume limiter on Comfort,
    /// the LDAC toggle on Sound and effects, and the Case page's confirmed case battery. The test reads the same
    /// catalog-to-page rule the pages are built from, so the ids it names are the rows those pages draw.
    #[test]
    fn the_batch_four_families_publish_their_confirmed_settings_pages() {
        let runtime = build_runtime().expect("the session runtime");
        let paired_button_block = [
            "leftDoublePress",
            "rightDoublePress",
            "leftTriplePress",
            "rightTriplePress",
            "buttonsEnabled",
            "resetButtonsToDefault",
        ];
        let family_button_block = [
            "leftSinglePress",
            "rightSinglePress",
            "leftDoublePress",
            "rightDoublePress",
            "leftLongPress",
            "rightLongPress",
        ];
        let cases: Vec<(DeviceState, PageExpectations)> = vec![
            (
                confirmed_state(&runtime, VirtualA3388),
                vec![
                    (SettingGroup::Controls, paired_button_block.to_vec()),
                    (SettingGroup::Connections, vec!["dualConnections"]),
                    (SettingGroup::Power, vec!["lowBatteryPrompt"]),
                    (SettingGroup::Case, vec!["caseBatteryLevel"]),
                ],
            ),
            (
                confirmed_state(&runtime, VirtualA3948),
                vec![(
                    SettingGroup::Controls,
                    family_button_block
                        .iter()
                        .copied()
                        .chain(["touchTone", "resetButtonsToDefault"])
                        .collect(),
                )],
            ),
            (
                confirmed_state(&runtime, VirtualA3945),
                vec![
                    (
                        SettingGroup::Controls,
                        family_button_block
                            .iter()
                            .copied()
                            .chain(["touchTone", "resetButtonsToDefault"])
                            .collect(),
                    ),
                    (SettingGroup::SoundEffects, vec!["gamingMode"]),
                    (SettingGroup::Comfort, vec!["wearingDetection"]),
                    (SettingGroup::Case, vec!["caseBatteryLevel"]),
                ],
            ),
            (
                confirmed_state(&runtime, VirtualA3931),
                vec![
                    (
                        SettingGroup::Controls,
                        vec!["touchTone", "resetButtonsToDefault"],
                    ),
                    (SettingGroup::Power, vec!["autoPowerOff"]),
                ],
            ),
            (
                confirmed_state(&runtime, VirtualA3935),
                vec![
                    (
                        SettingGroup::Controls,
                        vec!["touchTone", "resetButtonsToDefault"],
                    ),
                    (SettingGroup::Power, vec!["autoPowerOff"]),
                ],
            ),
            (
                confirmed_state(&runtime, VirtualA3040),
                vec![
                    (
                        SettingGroup::Controls,
                        vec![
                            "doublePress",
                            "normalModeInCycle",
                            "transparencyModeInCycle",
                            "noiseCancelingModeInCycle",
                        ],
                    ),
                    (
                        SettingGroup::Comfort,
                        vec![
                            "limitHighVolume",
                            "limitHighVolumeDbLimit",
                            "limitHighVolumeRefreshRate",
                        ],
                    ),
                    (SettingGroup::Connections, vec!["dualConnections"]),
                    (
                        SettingGroup::Power,
                        vec!["autoPowerOff", "voicePrompt", "lowBatteryPrompt"],
                    ),
                    (SettingGroup::SoundEffects, vec!["ldac"]),
                ],
            ),
        ];
        for (state, expected) in cases {
            let model = state.model;
            let grouped = catalog_groups(&state, &Readout::default());
            let pages = page_groups(&state, &Readout::default());
            for (group, ids) in expected {
                let listed: Vec<&'static str> = grouped
                    .iter()
                    .find(|(known, _)| *known == group)
                    .map(|(_, settings)| {
                        settings
                            .iter()
                            .map(|id| {
                                let name: &'static str = (*id).into();
                                name
                            })
                            .collect()
                    })
                    .unwrap_or_default();
                for id in ids {
                    assert!(
                        listed.contains(&id),
                        "{model:?} publishes {id} on the {group:?} page: {listed:?}"
                    );
                }
                assert!(
                    pages.contains(&group),
                    "{model:?} offers the {group:?} page: {pages:?}"
                );
            }
        }
    }

    /// The batch-5 families publish the shared settings pages for the controls their confirmed state reports: the
    /// paired call-gesture block of the C30i, the eight-button block of the V20i and the C50i, the A3951's six-button
    /// block with its touch tone and reset, the Space One families' mode-cycle flags and high-volume limiter, the
    /// LDAC toggles and the prompt, wear and power-off rows. The test reads the same catalog-to-page rule the pages
    /// are built from, so the ids it names are the rows those pages draw.
    #[test]
    fn the_batch_five_families_publish_their_confirmed_settings_pages() {
        let runtime = build_runtime().expect("the session runtime");
        let eight_button_block = [
            "leftSinglePress",
            "rightSinglePress",
            "leftDoublePress",
            "rightDoublePress",
            "leftTriplePress",
            "rightTriplePress",
            "leftLongPress",
            "rightLongPress",
        ];
        let six_button_block = [
            "leftSinglePress",
            "rightSinglePress",
            "leftDoublePress",
            "rightDoublePress",
            "leftLongPress",
            "rightLongPress",
        ];
        let cases: Vec<(DeviceState, PageExpectations)> = vec![
            (
                confirmed_state(&runtime, VirtualA3330),
                vec![
                    (
                        SettingGroup::Controls,
                        vec![
                            "buttonsEnabled",
                            "leftDoublePress",
                            "rightDoublePress",
                            "leftTriplePress",
                            "rightTriplePress",
                            "leftLongPress",
                            "rightLongPress",
                            "leftDoublePressDuringCall",
                            "rightDoublePressDuringCall",
                            "leftLongPressDuringCall",
                            "rightLongPressDuringCall",
                            "resetButtonsToDefault",
                        ],
                    ),
                    (SettingGroup::Connections, vec!["dualConnections"]),
                    (SettingGroup::Power, vec!["lowBatteryPrompt"]),
                    (SettingGroup::Case, vec!["caseBatteryLevel"]),
                ],
            ),
            (
                confirmed_state(&runtime, VirtualA3876),
                vec![
                    (
                        SettingGroup::Controls,
                        eight_button_block
                            .iter()
                            .copied()
                            .chain(["resetButtonsToDefault"])
                            .collect(),
                    ),
                    (SettingGroup::Connections, vec!["dualConnections"]),
                    (SettingGroup::Power, vec!["autoPowerOff", "voicePrompt"]),
                    (SettingGroup::Comfort, vec!["volumeBalance"]),
                    (SettingGroup::SoundEffects, vec!["gamingMode"]),
                ],
            ),
            (
                confirmed_state(&runtime, VirtualD1101),
                vec![
                    (
                        SettingGroup::Controls,
                        eight_button_block
                            .iter()
                            .copied()
                            .chain(["buttonsEnabled"])
                            .collect(),
                    ),
                    (SettingGroup::Connections, vec!["dualConnections"]),
                    (
                        SettingGroup::Power,
                        vec!["lowBatteryPrompt", "autoPowerOff"],
                    ),
                    (SettingGroup::SoundEffects, vec!["ldac"]),
                ],
            ),
            (
                confirmed_state(&runtime, VirtualA3951),
                vec![
                    (
                        SettingGroup::Controls,
                        six_button_block
                            .iter()
                            .copied()
                            .chain(["touchTone", "resetButtonsToDefault"])
                            .collect(),
                    ),
                    (SettingGroup::Comfort, vec!["wearingDetection"]),
                    (SettingGroup::SoundEffects, vec!["ldac"]),
                ],
            ),
            (
                confirmed_state(&runtime, VirtualA3035),
                vec![
                    (
                        SettingGroup::Controls,
                        vec![
                            "doublePress",
                            "normalModeInCycle",
                            "transparencyModeInCycle",
                            "noiseCancelingModeInCycle",
                        ],
                    ),
                    (
                        SettingGroup::Comfort,
                        vec![
                            "limitHighVolume",
                            "limitHighVolumeDbLimit",
                            "limitHighVolumeRefreshRate",
                        ],
                    ),
                    (SettingGroup::Connections, vec!["dualConnections"]),
                    (
                        SettingGroup::Power,
                        vec!["autoPowerOff", "voicePrompt", "powerOnBatteryNotice"],
                    ),
                    (SettingGroup::SoundEffects, vec!["ldac"]),
                ],
            ),
            (
                confirmed_state(&runtime, VirtualA3062),
                vec![
                    (
                        SettingGroup::Controls,
                        vec![
                            "doublePress",
                            "normalModeInCycle",
                            "transparencyModeInCycle",
                            "noiseCancelingModeInCycle",
                        ],
                    ),
                    (
                        SettingGroup::Comfort,
                        vec![
                            "limitHighVolume",
                            "limitHighVolumeDbLimit",
                            "limitHighVolumeRefreshRate",
                        ],
                    ),
                    (SettingGroup::Connections, vec!["dualConnections"]),
                    (
                        SettingGroup::Power,
                        vec!["autoPowerOff", "voicePrompt", "lowBatteryPrompt"],
                    ),
                    (SettingGroup::SoundEffects, vec!["ldac"]),
                ],
            ),
        ];
        for (state, expected) in cases {
            let model = state.model;
            let grouped = catalog_groups(&state, &Readout::default());
            let pages = page_groups(&state, &Readout::default());
            for (group, ids) in expected {
                let listed: Vec<&'static str> = grouped
                    .iter()
                    .find(|(known, _)| *known == group)
                    .map(|(_, settings)| {
                        settings
                            .iter()
                            .map(|id| {
                                let name: &'static str = (*id).into();
                                name
                            })
                            .collect()
                    })
                    .unwrap_or_default();
                for id in ids {
                    assert!(
                        listed.contains(&id),
                        "{model:?} publishes {id} on the {group:?} page: {listed:?}"
                    );
                }
                assert!(
                    pages.contains(&group),
                    "{model:?} offers the {group:?} page: {pages:?}"
                );
            }
        }
    }

    /// The batch-6 families publish the shared settings pages for the controls their confirmed state reports: the
    /// Life Note 3/Life P3 DRC families' six-button block, mode cycle, touch tone and reset, the Liberty 4's six
    /// press-sensitive buttons, cycle, spatial audio, prompts, wear and power rows, the Space A40/Sport X20 dual
    /// six-byte block with multipoint and surround sound, and the P30i's eight-button block, cycle and its own sound
    /// effects. The Sound modes page's tile and sub-mode rows are the `app_modes` contract, so this test reads the
    /// same catalog-to-page rule the other pages are built from: the ids it names are the rows those pages draw.
    #[test]
    fn the_batch_six_families_publish_their_confirmed_settings_pages() {
        let runtime = build_runtime().expect("the session runtime");
        let six_button_block = [
            "leftSinglePress",
            "rightSinglePress",
            "leftDoublePress",
            "rightDoublePress",
            "leftLongPress",
            "rightLongPress",
        ];
        let eight_button_block = [
            "leftSinglePress",
            "rightSinglePress",
            "leftDoublePress",
            "rightDoublePress",
            "leftTriplePress",
            "rightTriplePress",
            "leftLongPress",
            "rightLongPress",
        ];
        let cycle_block = [
            "normalModeInCycle",
            "transparencyModeInCycle",
            "noiseCancelingModeInCycle",
        ];
        let dual_state_controls: Vec<&'static str> = ["resetButtonsToDefault", "touchTone"]
            .into_iter()
            .chain(cycle_block)
            .chain(six_button_block)
            .collect();
        let six_byte_controls: Vec<&'static str> = ["touchTone"]
            .into_iter()
            .chain(cycle_block)
            .chain(six_button_block)
            .collect();
        let p30_controls: Vec<&'static str> = ["resetButtonsToDefault", "touchTone"]
            .into_iter()
            .chain(cycle_block)
            .chain(eight_button_block)
            .collect();
        let cases: Vec<(DeviceState, PageExpectations)> = vec![
            (
                confirmed_state(&runtime, VirtualA3933),
                vec![
                    (SettingGroup::Controls, dual_state_controls.clone()),
                    (SettingGroup::SoundEffects, vec!["gamingMode"]),
                    (SettingGroup::Comfort, vec!["wearingDetection"]),
                    (SettingGroup::Case, vec!["caseBatteryLevel"]),
                ],
            ),
            (
                confirmed_state(&runtime, VirtualA3939),
                vec![
                    (SettingGroup::Controls, dual_state_controls),
                    (SettingGroup::SoundEffects, vec!["gamingMode"]),
                    (SettingGroup::Comfort, vec!["wearingDetection"]),
                    (SettingGroup::Case, vec!["caseBatteryLevel"]),
                ],
            ),
            (
                confirmed_state(&runtime, VirtualA3953),
                vec![
                    (
                        SettingGroup::Controls,
                        vec![
                            "resetButtonsToDefault",
                            "normalModeInCycle",
                            "transparencyModeInCycle",
                            "noiseCancelingModeInCycle",
                            "leftSinglePress",
                            "rightSinglePress",
                            "leftDoublePress",
                            "rightDoublePress",
                            "leftTriplePress",
                            "rightTriplePress",
                        ],
                    ),
                    (SettingGroup::Connections, vec!["dualConnections"]),
                    (
                        SettingGroup::Comfort,
                        vec!["wearingDetection", "wearingTone"],
                    ),
                    (
                        SettingGroup::Power,
                        vec!["lowBatteryPrompt", "autoPowerOff"],
                    ),
                    (
                        SettingGroup::Other,
                        vec!["ambientSoundPrompt", "pressSensitivity"],
                    ),
                    (
                        SettingGroup::SoundEffects,
                        vec![
                            "spatialAudio",
                            "spatialAudioMode",
                            "spatialAudioMusicMode",
                            "ldac",
                        ],
                    ),
                    (SettingGroup::Case, vec!["caseBatteryLevel"]),
                ],
            ),
            (
                confirmed_state(&runtime, VirtualA3968),
                vec![
                    (SettingGroup::Controls, six_byte_controls.clone()),
                    (SettingGroup::Connections, vec!["dualConnections"]),
                    (SettingGroup::Power, vec!["autoPowerOff"]),
                    (SettingGroup::SoundEffects, vec!["surroundSound"]),
                    (SettingGroup::Case, vec!["caseBatteryLevel"]),
                ],
            ),
            (
                confirmed_state(&runtime, VirtualA3959),
                vec![
                    (SettingGroup::Controls, p30_controls),
                    (SettingGroup::Connections, vec!["dualConnections"]),
                    (
                        SettingGroup::Power,
                        vec!["lowBatteryPrompt", "autoPowerOff"],
                    ),
                    (
                        SettingGroup::SoundEffects,
                        vec!["gamingMode", "surroundSound"],
                    ),
                ],
            ),
            (
                confirmed_state(&runtime, VirtualA3936),
                vec![
                    (SettingGroup::Controls, six_byte_controls),
                    (SettingGroup::Connections, vec!["dualConnections"]),
                    (SettingGroup::Power, vec!["autoPowerOff"]),
                    (SettingGroup::SoundEffects, vec!["gamingMode", "ldac"]),
                    (SettingGroup::Case, vec!["caseBatteryLevel"]),
                ],
            ),
        ];
        for (state, expected) in cases {
            let model = state.model;
            let grouped = catalog_groups(&state, &Readout::default());
            let pages = page_groups(&state, &Readout::default());
            for (group, ids) in expected {
                let listed: Vec<&'static str> = grouped
                    .iter()
                    .find(|(known, _)| *known == group)
                    .map(|(_, settings)| {
                        settings
                            .iter()
                            .map(|id| {
                                let name: &'static str = (*id).into();
                                name
                            })
                            .collect()
                    })
                    .unwrap_or_default();
                for id in ids {
                    assert!(
                        listed.contains(&id),
                        "{model:?} publishes {id} on the {group:?} page: {listed:?}"
                    );
                }
                assert!(
                    pages.contains(&group),
                    "{model:?} offers the {group:?} page: {pages:?}"
                );
            }
        }
    }

    /// The confirmed state of a virtual model's session with the connection metadata its family needs, with the link
    /// closed after the snapshot. The two D1202 family codes report one serial, so their public code comes from the
    /// metadata alone.
    fn confirmed_state_with_service(
        runtime: &tokio::runtime::Runtime,
        provider: impl TransportProvider,
        service: Option<[u8; 16]>,
    ) -> DeviceState {
        runtime.block_on(async {
            let handle = SessionRunner::start_with_policy(
                provider,
                ConnectTarget {
                    mac: RedactedMac::from_octets([0; 6]),
                    service,
                },
                ReconnectPolicy::External,
            );
            let mut views = handle.subscribe();
            let state = loop {
                let current = views.borrow_and_update().clone();
                if matches!(current.connection, ConnectionState::Ready(_))
                    && let Some(state) = current.last_confirmed
                {
                    break state;
                }
                views
                    .changed()
                    .await
                    .expect("the virtual session stays open");
            };
            handle.close().await.expect("close the virtual link");
            state
        })
    }

    /// The batch-seven families publish the shared settings pages for the controls their confirmed state reports: the
    /// Liberty 3 Pro's six-button block with its mode cycle, touch tone and reset, the Liberty 4 NC's eight-button
    /// block with the limiter, comfort and sound-effect rows, the P40i's mode cycle, limiter, multipoint and prompt
    /// rows, the Liberty 5's eight-button block with the limiter, multipoint, wear, tone, leak and notification rows,
    /// and the two D1202 family codes' eight-button block, limiter, multipoint, spatial audio and prompt rows. The
    /// Sound modes page's tile and sub-mode rows are the `app_modes` contract, so this test reads the same
    /// catalog-to-page rule the other pages are built from: the ids it names are the rows those pages draw.
    #[test]
    fn the_batch_seven_families_publish_their_confirmed_settings_pages() {
        let runtime = build_runtime().expect("the session runtime");
        let six_button_block = [
            "leftSinglePress",
            "rightSinglePress",
            "leftDoublePress",
            "rightDoublePress",
            "leftLongPress",
            "rightLongPress",
        ];
        let eight_button_block = [
            "leftSinglePress",
            "rightSinglePress",
            "leftDoublePress",
            "rightDoublePress",
            "leftTriplePress",
            "rightTriplePress",
            "leftLongPress",
            "rightLongPress",
        ];
        let cycle_block = [
            "normalModeInCycle",
            "transparencyModeInCycle",
            "noiseCancelingModeInCycle",
        ];
        let dual_state_controls = || -> Vec<&'static str> {
            ["resetButtonsToDefault", "touchTone"]
                .into_iter()
                .chain(cycle_block)
                .chain(six_button_block)
                .collect()
        };
        let liberty_four_nc_controls = || -> Vec<&'static str> {
            ["resetButtonsToDefault", "touchTone", "touchLock"]
                .into_iter()
                .chain(eight_button_block)
                .collect()
        };
        let peer_controls = || -> Vec<&'static str> {
            ["resetButtonsToDefault", "touchTone"]
                .into_iter()
                .chain(cycle_block)
                .chain(eight_button_block)
                .collect()
        };
        let d1202_controls = || -> Vec<&'static str> {
            ["resetButtonsToDefault", "touchTone"]
                .into_iter()
                .chain(eight_button_block)
                .collect()
        };
        let cases: Vec<(DeviceState, PageExpectations)> = vec![
            (
                confirmed_state_with_service(&runtime, VirtualA3952, None),
                vec![
                    (SettingGroup::Controls, dual_state_controls()),
                    (
                        SettingGroup::Comfort,
                        vec!["wearingDetection", "wearingTone"],
                    ),
                    (SettingGroup::SoundEffects, vec!["ldac"]),
                    (SettingGroup::Power, vec!["autoPowerOff"]),
                    (SettingGroup::Case, vec!["caseBatteryLevel"]),
                ],
            ),
            (
                confirmed_state_with_service(&runtime, VirtualA3947, None),
                vec![
                    (SettingGroup::Controls, liberty_four_nc_controls()),
                    (
                        SettingGroup::Comfort,
                        vec![
                            "limitHighVolume",
                            "limitHighVolumeDbLimit",
                            "limitHighVolumeRefreshRate",
                            "wearingTone",
                            "soundLeakCompensation",
                        ],
                    ),
                    (
                        SettingGroup::Power,
                        vec!["lowBatteryPrompt", "autoPowerOff"],
                    ),
                    (
                        SettingGroup::SoundEffects,
                        vec!["gamingMode", "surroundSound"],
                    ),
                    (SettingGroup::Case, vec!["caseBatteryLevel"]),
                ],
            ),
            (
                confirmed_state_with_service(&runtime, VirtualA3955, None),
                vec![
                    (SettingGroup::Controls, peer_controls()),
                    (SettingGroup::Connections, vec!["dualConnections"]),
                    (
                        SettingGroup::Comfort,
                        vec![
                            "limitHighVolume",
                            "limitHighVolumeDbLimit",
                            "limitHighVolumeRefreshRate",
                        ],
                    ),
                    (
                        SettingGroup::Power,
                        vec!["lowBatteryPrompt", "autoPowerOff"],
                    ),
                    (SettingGroup::Case, vec!["caseBatteryLevel"]),
                ],
            ),
            (
                confirmed_state_with_service(&runtime, VirtualA3957, None),
                vec![
                    (SettingGroup::Controls, peer_controls()),
                    (
                        SettingGroup::Comfort,
                        vec![
                            "limitHighVolume",
                            "limitHighVolumeDbLimit",
                            "limitHighVolumeRefreshRate",
                            "wearingDetection",
                            "wearingTone",
                            "soundLeakCompensation",
                        ],
                    ),
                    (
                        SettingGroup::Power,
                        vec!["lowBatteryPrompt", "autoPowerOff"],
                    ),
                    (SettingGroup::Connections, vec!["dualConnections"]),
                    (SettingGroup::SoundEffects, vec!["gamingMode", "ldac"]),
                    (SettingGroup::Case, vec!["caseBatteryLevel"]),
                ],
            ),
            (
                confirmed_state_with_service(&runtime, VirtualD1202, Some(D1202_SERVICE_ID)),
                vec![
                    (SettingGroup::Controls, d1202_controls()),
                    (
                        SettingGroup::Comfort,
                        vec![
                            "limitHighVolume",
                            "limitHighVolumeDbLimit",
                            "limitHighVolumeRefreshRate",
                        ],
                    ),
                    (
                        SettingGroup::Power,
                        vec!["lowBatteryPrompt", "autoPowerOff"],
                    ),
                    (SettingGroup::Connections, vec!["dualConnections"]),
                    (SettingGroup::SoundEffects, vec!["ldac", "spatialAudio"]),
                    (SettingGroup::Case, vec!["caseBatteryLevel"]),
                ],
            ),
            (
                confirmed_state_with_service(&runtime, VirtualD1202C, Some(D1202C_SERVICE_ID)),
                vec![
                    (SettingGroup::Controls, d1202_controls()),
                    (
                        SettingGroup::Comfort,
                        vec![
                            "limitHighVolume",
                            "limitHighVolumeDbLimit",
                            "limitHighVolumeRefreshRate",
                        ],
                    ),
                    (
                        SettingGroup::Power,
                        vec!["lowBatteryPrompt", "autoPowerOff"],
                    ),
                    (SettingGroup::Connections, vec!["dualConnections"]),
                    (SettingGroup::SoundEffects, vec!["ldac", "spatialAudio"]),
                    (SettingGroup::Case, vec!["caseBatteryLevel"]),
                ],
            ),
        ];
        for (state, expected) in cases {
            let model = state.model;
            let grouped = catalog_groups(&state, &Readout::default());
            let pages = page_groups(&state, &Readout::default());
            for (group, ids) in expected {
                let listed: Vec<&'static str> = grouped
                    .iter()
                    .find(|(known, _)| *known == group)
                    .map(|(_, settings)| {
                        settings
                            .iter()
                            .map(|id| {
                                let name: &'static str = (*id).into();
                                name
                            })
                            .collect()
                    })
                    .unwrap_or_default();
                for id in ids {
                    assert!(
                        listed.contains(&id),
                        "{model:?} publishes {id} on the {group:?} page: {listed:?}"
                    );
                }
                assert!(
                    pages.contains(&group),
                    "{model:?} offers the {group:?} page: {pages:?}"
                );
            }
        }
    }
}

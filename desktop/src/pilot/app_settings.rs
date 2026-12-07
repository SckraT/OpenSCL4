//! The AppWindow backend's device-settings pages: button gestures, LDAC, the charging case's features and prompt
//! language, multipoint and the remembered sources, and the About page's confirmed identity.
//!
//! The pages are the release window's own section pages, drawn from its existing `SettingsPanel`/`SettingRow` model,
//! so the pilot presents these settings in the existing interface instead of a second one. Row ids are the shared
//! setting ids the release window already translates, which is what gives a row its localized name and description;
//! the values, availability and typed results come from the core's `ModelDriver::capabilities()` and the confirmed
//! [`DeviceState`], never from a pilot-local table.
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

use openscl4_models::{CaseFeatures, CaseLanguage, DISABLED_ACTION, FamilyButton};
use openscl4_session::{
    A3954_BUTTONS, ConnectionState, DeviceState, DoublePressConfiguration, PeerId, SessionCommand,
    SessionView,
};
use openscq30_i18n::Translate;
use openscq30_lib::settings::SettingId;
use slint::{ComponentHandle, ModelRc, VecModel};

use crate::{
    AppState, AppWindow, ControlSide, Page, PanelKind, PilotText, RowKind, SettingRow,
    SettingsPanel,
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
}

impl SettingRequest {
    /// The banner names the setting the request changes.
    pub(super) fn label(self) -> String {
        let setting = match self {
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
        };
        setting.translate()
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
        }
    }

    /// The command this request sends, or `None` when the confirmed state cannot express it any more.
    fn command(self, confirmed: &DeviceState) -> Option<SessionCommand> {
        Some(match self {
            Self::Ldac(enabled) => SessionCommand::SetLdac(enabled),
            Self::CaseFeature(feature, enabled) => {
                let mut features = confirmed.case_features?;
                feature.apply(&mut features, enabled);
                SessionCommand::SetCaseFeatures(features)
            }
            Self::CaseLanguage(language) => SessionCommand::SetCaseLanguage(language),
            Self::Button {
                button,
                action,
                tws_connected,
            } => SessionCommand::SetFamilyButtonActionForTws {
                button,
                action,
                tws_connected,
            },
            Self::DoublePress(action) => SessionCommand::SetButtonDoublePress(
                action.and_then(openscl4_models::ButtonAction::decode),
            ),
            Self::ResetButtons => SessionCommand::ResetButtons,
            Self::DualConnections(enabled) => SessionCommand::SetDualConnections(enabled),
            // The remembered source is addressed by the binding's own ordinal table, so the command is built in
            // `submit` where that table is available.
            Self::ForgetSource(_) => return None,
        })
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
        if self.multipoint_confirmed_off(view) {
            self.sources.clear();
            self.peers_published = false;
            self.next_source = 0;
        } else {
            self.sync_sources(view.peers.as_deref());
        }
        self.publish(window);
    }

    /// Publishes the navigation and the confirmed values the pages share.
    pub(super) fn publish(&self, window: &AppWindow) {
        let state = window.global::<AppState>();
        state.set_sound_pages(ModelRc::new(VecModel::from(vec![Page::Equalizer])));
        state.set_device_pages(ModelRc::new(VecModel::from(self.device_pages())));
        state.set_has_sides(self.has_sides());
        state.set_case_battery(self.case_battery().into());
        state.set_has_ldac(self.ldac_available());
    }

    /// The device pages this backend fills, from the confirmed capabilities, in the sidebar's order.
    fn device_pages(&self) -> Vec<Page> {
        let Some(state) = self.confirmed else {
            return Vec::new();
        };
        let capabilities = state.model.capabilities();
        let mut pages = Vec::new();
        if capabilities.button_configuration_write || capabilities.button_double_press_write {
            pages.push(Page::Controls);
        }
        if capabilities.dual_connections_write && state.dual_connections_enabled().is_some() {
            pages.push(Page::Connections);
        }
        if capabilities.case_features_write && state.case_features.is_some() {
            pages.push(Page::Case);
        }
        if capabilities.ldac_write && state.ldac_enabled().is_some() {
            pages.push(Page::Effects);
        }
        pages.push(Page::About);
        pages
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
            Page::Connections => self.connection_panels(window),
            Page::Case => self.case_panels(window),
            Page::Effects => self.effect_panels(),
            Page::About => self.about_panels(),
            _ => Vec::new(),
        }
    }

    /// The confirmed charging-case battery as the Case page's card shows it.
    fn case_battery(&self) -> String {
        self.confirmed
            .and_then(|state| state.battery.case)
            .map_or_else(String::new, |percent| format!("{percent}%"))
    }

    /// Whether the confirmed state reports the LDAC value.
    fn ldac_available(&self) -> bool {
        self.confirmed.is_some_and(|state| {
            state.model.capabilities().ldac_write && state.ldac_enabled().is_some()
        })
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
                    .map(|action| texts.invoke_action_name(i32::from(*action)))
                    .collect();
                let setting = family_setting_id(button);
                rows.push(select_row(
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
                texts.invoke_action_name(7),
                texts.invoke_action_name(i32::from(DISABLED_ACTION)),
            ];
            rows.push(select_row(
                SettingId::DoublePress,
                labels,
                i32::from(disabled),
                writable,
                self.blocked_text(),
            ));
        }
        if rows.is_empty() {
            return Vec::new();
        }
        let mut panels = vec![SettingsPanel {
            kind: PanelKind::Presses,
            rows: ModelRc::new(VecModel::from(rows)),
        }];
        if confirmed.model.capabilities().button_reset {
            panels.push(SettingsPanel {
                kind: PanelKind::Plain,
                rows: ModelRc::new(VecModel::from(vec![action_row(
                    SettingId::ResetButtonsToDefault,
                    writable,
                    self.blocked_text(),
                )])),
            });
        }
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
        let mut rows = Vec::new();
        if let Some(enabled) = confirmed.dual_connections_enabled() {
            rows.push(toggle_row(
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

    /// The charging-case features and the prompt language of the Case page.
    fn case_panels(&self, window: &AppWindow) -> Vec<SettingsPanel> {
        let Some(confirmed) = self.confirmed else {
            return Vec::new();
        };
        let Some(features) = confirmed.case_features else {
            return Vec::new();
        };
        let capabilities = confirmed.model.capabilities();
        let writable = self.write_ready();
        let texts = window.global::<PilotText>();
        let mut rows = vec![
            toggle_row(
                SettingId::Atmospheric,
                features.atmospheric,
                writable && capabilities.case_features_write,
                self.blocked_text(),
            ),
            toggle_row(
                SettingId::RemoteCamera,
                features.remote_camera,
                writable && capabilities.case_features_write,
                self.blocked_text(),
            ),
            toggle_row(
                SettingId::FindDevice,
                features.find_device,
                writable && capabilities.case_features_write,
                self.blocked_text(),
            ),
            toggle_row(
                SettingId::SpatialAudio,
                features.case_spatial_audio,
                writable && capabilities.case_features_write,
                self.blocked_text(),
            ),
        ];
        if let Some(language) = confirmed.case_language {
            let options: Vec<slint::SharedString> = (0..3)
                .map(|index| texts.invoke_case_language_name(index))
                .collect();
            rows.push(select_row(
                SettingId::CaseLanguage,
                options,
                case_language_index(language),
                writable && capabilities.case_language_write,
                self.blocked_text(),
            ));
        }
        vec![SettingsPanel {
            kind: PanelKind::CaseScreen,
            rows: ModelRc::new(VecModel::from(rows)),
        }]
    }

    /// LDAC on the Sound and effects page, with the shared availability reason and its wording when the confirmed
    /// state reports the flag but cannot change it (one earbud connected).
    fn effect_panels(&self) -> Vec<SettingsPanel> {
        let Some(confirmed) = self.confirmed else {
            return Vec::new();
        };
        let capabilities = confirmed.model.capabilities();
        let reports_value = capabilities.ldac_write && confirmed.ldac_enabled().is_some();
        let availability = openscq30_lib::client::availability::ldac_availability(
            reports_value,
            confirmed.ldac_write_available(),
        );
        let writable = self.write_ready();
        let (value, enabled, reason) = match availability {
            openscq30_lib::client::availability::SettingAvailability::Available => {
                let Some(ldac) = confirmed.ldac_enabled() else {
                    return Vec::new();
                };
                (ldac, writable, self.blocked_text().to_string())
            }
            openscq30_lib::client::availability::SettingAvailability::ReadOnly { reason } => (
                confirmed.ldac_enabled().unwrap_or(false),
                false,
                if writable {
                    reason.translate()
                } else {
                    self.blocked_text().to_string()
                },
            ),
            openscq30_lib::client::availability::SettingAvailability::Unavailable { .. } => {
                return Vec::new();
            }
        };
        vec![SettingsPanel {
            kind: PanelKind::Plain,
            rows: ModelRc::new(VecModel::from(vec![toggle_row(
                SettingId::Ldac,
                value,
                enabled,
                &reason,
            )])),
        }]
    }

    /// The confirmed firmware of the About page, as an information row.
    fn about_panels(&self) -> Vec<SettingsPanel> {
        let Some(confirmed) = self.confirmed else {
            return Vec::new();
        };
        let rows = vec![info_row(
            SettingId::FirmwareVersion,
            super::app_wiring::firmware_text(&confirmed),
        )];
        vec![SettingsPanel {
            kind: PanelKind::Info,
            rows: ModelRc::new(VecModel::from(rows)),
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

    /// The wording under a disabled row: why the page cannot submit right now.
    fn blocked_text(&self) -> &'static str {
        match self.blocked {
            None => "",
            Some(Blocked::NoSession) => "no session",
            Some(Blocked::ProfileUnconfirmed) => "the device did not confirm this profile",
            Some(Blocked::ReadOnly) => "this device is read-only",
            Some(Blocked::Recovering) => "the connection is being restored",
            Some(Blocked::Disconnected) => "the device is disconnected",
            Some(Blocked::NotReady) => "the device has not synchronized yet",
        }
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

    /// Publishes the typed end of one settings command.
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
        match tone_of_end(&report.end) {
            None => self.banner.succeed(window, token),
            Some(tone) => self.banner.fail(window, token, tone),
        }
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
    pub(super) fn set_button(&mut self, window: &AppWindow, id: &str, index: usize) {
        let Some(confirmed) = self.confirmed else {
            return;
        };
        let setting: &'static str = SettingId::DoublePress.into();
        if id == setting {
            let action = if index == 0 { Some(7) } else { None };
            return self.submit(window, SettingRequest::DoublePress(action), None);
        }
        let Some(button) = A3954_BUTTONS.into_iter().find(|button| {
            let button: &'static str = family_setting_id(*button).into();
            button == id
        }) else {
            return;
        };
        let Some(tws_connected) = confirmed.tws_connected else {
            return;
        };
        let Some(actions) = confirmed.model.family_button_actions(button) else {
            return;
        };
        let mut options: Vec<u8> = actions.to_vec();
        options.push(DISABLED_ACTION);
        let Some(action) = options.get(index).copied() else {
            return;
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
            SessionCommand::ForgetPeer { id }
        } else {
            let Some(command) = request.command(&confirmed) else {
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
        let waiting = match commands::submit(
            &handle,
            generation,
            command,
            &self.runtime,
            &self.dispatch,
            move |finished| Event::SettingsFinished {
                epoch,
                report: settings::Report {
                    area: request.area(),
                    generation: finished.generation,
                    revision: finished.revision,
                    end: finished.end,
                },
            },
        ) {
            Ok(waiting) => waiting,
            Err(error) => {
                self.banner
                    .fail(window, token, banner::tone_of_dispatch_error(&error));
                return;
            }
        };
        self.busy = true;
        self.pending = Some(token);
        self.waiting = Some(waiting);
    }
}

/// The shared setting id's stable string, which is what a row id and the release window's translation key use.
fn setting_id_str(setting: SettingId) -> &'static str {
    setting.into()
}
/// The banner tone of a settings command's typed end.
fn tone_of_end(end: &End) -> Option<FailureTone> {
    match end {
        End::Outcome(outcome) => banner::tone_of_outcome(&Ok(outcome.as_ref().clone())),
        End::Command(error) => banner::tone_of_outcome(&Err(error.clone())),
    }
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

fn toggle_row(setting: SettingId, checked: bool, enabled: bool, reason: &str) -> SettingRow {
    SettingRow {
        id: setting_id_str(setting).into(),
        kind: RowKind::Toggle,
        label: setting.translate().into(),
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
    setting: SettingId,
    options: Vec<slint::SharedString>,
    index: i32,
    enabled: bool,
    reason: &str,
) -> SettingRow {
    SettingRow {
        id: setting_id_str(setting).into(),
        kind: RowKind::Select,
        label: setting.translate().into(),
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
    setting: SettingId,
    options: Vec<slint::SharedString>,
    enabled: bool,
    reason: &str,
) -> SettingRow {
    SettingRow {
        id: setting_id_str(setting).into(),
        kind: RowKind::List,
        label: setting.translate().into(),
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

fn action_row(setting: SettingId, enabled: bool, reason: &str) -> SettingRow {
    SettingRow {
        id: setting_id_str(setting).into(),
        kind: RowKind::Action,
        label: setting.translate().into(),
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

fn info_row(setting: SettingId, text: String) -> SettingRow {
    SettingRow {
        id: setting_id_str(setting).into(),
        kind: RowKind::Info,
        label: setting.translate().into(),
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

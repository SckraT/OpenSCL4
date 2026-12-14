//! Typed settings requests of the AppWindow device-settings pages and their translation into session commands.

use openscl4_models::{CaseFeatures, CaseLanguage, FamilyButton, PostSleepAudio};
use openscl4_session::{DeviceState, SessionCommand};
use openscq30_lib::client::catalog::{self, Command as CatalogCommand, Readout};
use openscq30_lib::settings::{Setting as LibrarySetting, SettingId, Value as SettingValue};

use super::super::settings;
use super::pages::family_setting_id;

/// A typed settings request the window's Retry repeats. It is `Copy`, so the banner keeps it by value and no
/// handle, address or name is stored with it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::pilot) enum SettingRequest {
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
pub(in crate::pilot) enum RowEdit {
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
    pub(in crate::pilot) fn subject(self) -> &'static str {
        self.setting().into()
    }

    /// Which part of the settings pages the request belongs to, so a result names its area.
    pub(super) fn area(self) -> settings::Area {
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
    pub(super) fn command(
        self,
        confirmed: &DeviceState,
        readout: &Readout,
    ) -> Option<SettingCommand> {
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
pub(super) enum SettingCommand {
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
pub(in crate::pilot) enum CaseFeature {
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

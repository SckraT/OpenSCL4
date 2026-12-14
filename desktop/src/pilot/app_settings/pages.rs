//! Shared-catalog page grouping, row builders and quick toggles for the AppWindow device-settings pages.

use openscl4_models::{CaseLanguage, FamilyButton};
use openscl4_session::DeviceState;
use openscq30_i18n::Translate;
use openscq30_lib::client::availability::{self, SettingAvailability};
use openscq30_lib::client::catalog::{self, Readout};
use openscq30_lib::client::groups::{SettingGroup, setting_group};
use openscq30_lib::settings::{Setting as LibrarySetting, SettingId};
use slint::{Model, ModelRc, VecModel};

use crate::{LocalizedText, Page, PanelKind, QuickToggle, RowKind, SettingRow, SettingsPanel};

/// The groups the shared catalog exposes for one confirmed state and readout, with the ids in the device order.
///
/// The catalog lists a setting only while the confirmed state reports it and the session exposes a command for it,
/// and it gives the legacy setting id and category. The grouping rule is the one both clients share, so a setting
/// lands on the same page here as in the release window.
pub(in crate::pilot) fn catalog_groups(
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
pub(in crate::pilot) fn information_rows(
    confirmed: &DeviceState,
    readout: &Readout,
    localized: &LocalizedText,
) -> Vec<SettingRow> {
    let mut rows = vec![info_row(
        localized,
        SettingId::FirmwareVersion,
        super::super::app_wiring::firmware_text(confirmed),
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
pub(in crate::pilot) fn page_groups(
    confirmed: &DeviceState,
    readout: &Readout,
) -> Vec<SettingGroup> {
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
pub(super) fn setting_group_of(page: Page) -> Option<SettingGroup> {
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
pub(super) fn side_matches(id: &str, side: crate::ControlSide) -> bool {
    if id.starts_with("left") {
        return side != crate::ControlSide::Right;
    }
    if id.starts_with("right") {
        return side != crate::ControlSide::Left;
    }
    true
}

/// The ids of the rows a page already built, so the catalog rows do not show them a second time.
pub(super) fn panel_row_ids(panels: &[SettingsPanel]) -> Vec<String> {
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
pub(super) fn split_catalog_panels(page: Page, rows: Vec<SettingRow>) -> Vec<SettingsPanel> {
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
pub(super) fn displayed_label(localized: &LocalizedText, displayed: &str) -> slint::SharedString {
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
pub(super) fn setting_id_str(setting: SettingId) -> &'static str {
    setting.into()
}

/// The side of a family button layout.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Side {
    Left,
    Right,
}

/// The setting id of one family button.
pub(super) fn family_setting_id(button: FamilyButton) -> SettingId {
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
pub(super) fn button_side(button: FamilyButton) -> Side {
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
pub(super) fn case_language_index(language: CaseLanguage) -> i32 {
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

pub(super) fn toggle_row(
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

pub(super) fn select_row(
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

pub(super) fn list_row(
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

pub(super) fn action_row(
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
pub(in crate::pilot) fn available_quick_toggle_ids(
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
pub(in crate::pilot) fn quick_toggles(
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
pub(super) fn ldac_availability(confirmed: Option<&DeviceState>) -> SettingAvailability {
    let (reports_value, write_available) = confirmed.map_or((false, false), |state| {
        (
            state.model.capabilities().ldac_write && state.ldac_enabled().is_some(),
            state.ldac_write_available(),
        )
    });
    availability::ldac_availability(reports_value, write_available)
}

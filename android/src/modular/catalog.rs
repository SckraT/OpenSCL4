//! The shared settings catalog of one confirmed device state, as it crosses UniFFI.
//!
//! The entries are the shared `openscq30_lib::client::catalog` rows for the
//! confirmed state plus the Android-only ACK-only actions the shared catalog
//! exposes through its separate `action_rows` function: the stable legacy
//! [`SettingId`], the category the catalog places the setting in, the shared
//! [`Setting`] value with its type, range, options and labels, and the
//! availability the shared rule derives from the same [`SettingMap`]. The
//! adapter keeps no capability or availability rule of its own.
//!
//! The value crosses as the existing JSON custom type of the legacy catalog,
//! so a `Toggle`'s `false`, an `I32Range`'s `0`, an `OptionalSelect`'s absent
//! selection and a missing catalog row stay four distinct shapes. Information,
//! actions and controls keep their shared [`Setting`] variant; the boundary
//! `kind` names which of the three a screen should expect without flattening
//! the value into one generic shape.
//!
//! The confirmed state and the read-out of the same connection (local profiles
//! and the targeted D1301 timer/alarm report) are read here. A report that was
//! not read successfully has no value: its rows are absent instead of guessed.

use openscl4_models::DeviceState;
use openscq30_lib::{
    client::{
        SettingMap,
        availability::setting_availability,
        catalog::{self, Readout},
    },
    settings::Setting,
};

use crate::{client::ClientSettingAvailability, serializable};

/// How a screen presents one catalog entry.
#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum ModularSettingKind {
    /// A setting with a readable value; its shared `Setting` carries the value,
    /// range or options and the shared availability rules decide whether a
    /// write is admitted in the confirmed state.
    Control,
    /// A read-only value reported by the device ([`Setting::Information`]).
    Information,
    /// A write-only operation, choice or input ([`Setting::Action`],
    /// [`Setting::ActionSelect`], [`Setting::ImportString`]); it carries no
    /// readable value.
    Action,
}

/// One row of the shared settings catalog on one confirmed revision.
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct ModularCatalogEntry {
    /// Stable setting identifier shared with the legacy catalog, for example
    /// `ambientSoundMode` or `ldac`.
    pub setting_id: serializable::SettingId,
    /// Category the shared catalog puts the setting in, in display order.
    pub category: serializable::CategoryId,
    /// Whether this row is a control, read-only information or an action.
    pub kind: ModularSettingKind,
    /// The shared catalog value: type, confirmed value, range/options and
    /// localized labels. `None` never stands for `false` or `0`; absence of the
    /// setting is the absence of its catalog row.
    pub setting: serializable::Setting,
    /// The shared availability rule for this setting in this confirmed state.
    ///
    /// It is the same `setting_availability` result the legacy client derives
    /// for the setting id; [`Self::kind`] is what tells a control from
    /// read-only information or an action, so information is never presented
    /// as a writable control on the strength of this field.
    pub availability: ClientSettingAvailability,
}

/// Reads the shared catalog for one confirmed state and its targeted report.
///
/// The rows follow `catalog::categories` order. Availability is decided by
/// `availability::setting_availability` over the same map, so the one-earbud
/// rule and the LDAC rule are the shared ones and not a client copy.
pub(super) fn catalog_from_state(
    state: &DeviceState,
    readout: &Readout,
) -> Vec<ModularCatalogEntry> {
    let mut settings: SettingMap = SettingMap::new();
    let mut rows = Vec::new();
    let mut action_rows = catalog::action_rows(state);
    for (category, setting_ids) in catalog::categories(state, readout) {
        for setting_id in setting_ids {
            let Some(setting) = catalog::setting(state, readout, setting_id) else {
                continue;
            };
            settings.insert(setting_id, setting.clone());
            rows.push((category, setting_id, setting));
        }
        let (in_category, remaining): (Vec<_>, Vec<_>) = action_rows
            .into_iter()
            .partition(|(action_category, ..)| *action_category == category);
        action_rows = remaining;
        for (_, setting_id, setting) in in_category {
            settings.insert(setting_id, setting.clone());
            rows.push((category, setting_id, setting));
        }
    }
    // The owner decision of 17 December 2026 admits the A3955 immersive
    // experience only on Android: an ACK-only action whose current value is
    // unknown. The shared catalog keeps it out of `categories`/`setting`, so
    // CLI and Desktop do not offer it.
    for (category, setting_id, setting) in action_rows {
        settings.insert(setting_id, setting.clone());
        rows.push((category, setting_id, setting));
    }
    rows.into_iter()
        .map(|(category, setting_id, setting)| {
            let availability = setting_availability(&settings, &setting_id.to_string());
            ModularCatalogEntry {
                setting_id: serializable::SettingId(setting_id),
                category: serializable::CategoryId(category),
                kind: setting_kind(&setting),
                setting: serializable::Setting(setting),
                availability: availability.into(),
            }
        })
        .collect()
}

/// The boundary presentation kind of one shared catalog entry.
pub(super) fn setting_kind(setting: &Setting) -> ModularSettingKind {
    match setting {
        Setting::Information { .. } => ModularSettingKind::Information,
        Setting::Action | Setting::ActionSelect { .. } | Setting::ImportString { .. } => {
            ModularSettingKind::Action
        }
        _ => ModularSettingKind::Control,
    }
}

//! Turns what the app knows into what the window shows.

use macaddr::MacAddr6;
use openscq30_i18n::Translate;
use openscq30_lib::{DeviceModel, settings::SettingId, storage::PairedDevice};
use strum::VariantArray;

use crate::{
    DeviceCard, DeviceUnavailable, ModelOption, Page, art,
    controller::DeviceSnapshot,
    model::{
        device_art::{self, DeviceArt, DeviceKind, EarbudsColor},
        devices::split_brand,
        groups::{SettingGroup, group_settings_by},
    },
};

/// "SoundcoreA3954" as "A3954".
pub fn model_code(model: DeviceModel) -> String {
    let name: &'static str = model.into();
    name.trim_start_matches("Soundcore").to_string()
}

/// The model's name without the brand: "Liberty 4 Pro".
pub fn model_name(model: DeviceModel) -> String {
    let full = model.translate();
    split_brand(&full).1.to_string()
}

pub fn model_art(model: DeviceModel) -> Option<DeviceArt> {
    device_art::device_art(model.into())
}

pub fn art_image(model: DeviceModel, color: EarbudsColor) -> slint::Image {
    model_art(model).map_or_else(
        || art::image(DeviceArt::Headphones, color),
        |art| art::image(art, color),
    )
}

pub fn is_speaker(model: DeviceModel) -> bool {
    model_art(model).is_some_and(|art| art.kind() == DeviceKind::Speaker)
}

pub fn device_cards(
    paired: &[PairedDevice],
    current: Option<MacAddr6>,
    color: EarbudsColor,
) -> Vec<DeviceCard> {
    paired
        .iter()
        .map(|device| DeviceCard {
            mac: device.mac_address.to_string().into(),
            name: model_name(device.model).into(),
            code: model_code(device.model).into(),
            // the release controller does not read a firmware string into the saved-device card
            firmware: "".into(),
            art: art_image(device.model, color),
            current: Some(device.mac_address) == current,
            demo: device.is_demo,
            // every release-window card is a saved record of the app's catalog
            forgettable: true,
            // the release controller offers every saved model it can open; the card has no blocked reason
            unavailable: DeviceUnavailable::None,
            unavailable_saved: "".into(),
            unavailable_detected: "".into(),
        })
        .collect()
}

/// The models one can add, filtered by a name or code and by kind (0 all, then earbuds, over-ear, open-ear,
/// speakers), in the library's order.
pub fn model_options(query: &str, kind: i32, color: EarbudsColor) -> Vec<ModelOption> {
    let query = query.trim().to_lowercase();
    let wanted = match kind {
        1 => Some(DeviceKind::Earbuds),
        2 => Some(DeviceKind::OverEar),
        3 => Some(DeviceKind::OpenEar),
        4 => Some(DeviceKind::Speaker),
        _ => None,
    };
    DeviceModel::VARIANTS
        .iter()
        .copied()
        .filter(|model| *model != DeviceModel::SoundcoreDevelopment)
        .filter(|model| wanted.is_none() || model_art(*model).map(DeviceArt::kind) == wanted)
        .map(|model| (model, model_name(model), model_code(model)))
        .filter(|(_, name, code)| {
            query.is_empty()
                || name.to_lowercase().contains(&query)
                || code.to_lowercase().contains(&query)
        })
        .map(|(model, name, code)| ModelOption {
            code: code.into(),
            name: name.into(),
            art: art_image(model, color),
        })
        .collect()
}

pub fn find_model(code: &str) -> Option<DeviceModel> {
    DeviceModel::VARIANTS
        .iter()
        .copied()
        .find(|model| model_code(*model) == code)
}

pub fn page_of(group: SettingGroup) -> Page {
    match group {
        SettingGroup::SoundModes => Page::SoundModes,
        SettingGroup::Equalizer => Page::Equalizer,
        SettingGroup::SoundEffects => Page::Effects,
        SettingGroup::Controls => Page::Controls,
        SettingGroup::Comfort => Page::Comfort,
        SettingGroup::Power => Page::Power,
        SettingGroup::Connections => Page::Connections,
        SettingGroup::Case => Page::Case,
        SettingGroup::Sleep => Page::Sleep,
        SettingGroup::Lights => Page::Lights,
        SettingGroup::Alarms => Page::Alarms,
        SettingGroup::About => Page::About,
        SettingGroup::Other => Page::Other,
    }
}

/// The device's settings by group, each with the category it was found in.
pub fn groups(snapshot: &DeviceSnapshot) -> Vec<(SettingGroup, Vec<SettingId>)> {
    // categories are named by Display, as "deviceInformation"
    let settings: Vec<(SettingId, String)> = snapshot
        .categories
        .iter()
        .flat_map(|(category, ids)| {
            let category = category.to_string();
            ids.iter().map(move |id| (*id, category.clone()))
        })
        .collect();
    let borrowed: Vec<(SettingId, &str)> = settings
        .iter()
        .map(|(id, category)| (*id, category.as_str()))
        .collect();
    group_settings_by(&borrowed, |id| id.into())
}

/// The setting groups whose pages the sidebar lists under SOUND; Quick presets closes the section.
pub const SOUND_GROUPS: [SettingGroup; 3] = [
    SettingGroup::SoundModes,
    SettingGroup::Equalizer,
    SettingGroup::SoundEffects,
];

/// The SOUND section's pages: the sound groups the backend fills, in the shared order, and Quick presets.
///
/// The section's membership and order are one rule for the release window and the modular `--desktop-pilot`
/// backend, so the same device presents the same navigation through either entry (#358).
pub fn sound_section(present: &[SettingGroup]) -> Vec<Page> {
    let mut pages: Vec<Page> = SOUND_GROUPS
        .iter()
        .filter(|group| present.contains(group))
        .map(|group| page_of(*group))
        .collect();
    pages.push(Page::Presets);
    pages
}

/// The DEVICE section's pages: every group the backend fills that is not a sound group, in the shared order.
pub fn device_section(present: &[SettingGroup]) -> Vec<Page> {
    SettingGroup::ALL
        .iter()
        .filter(|group| !SOUND_GROUPS.contains(group) && present.contains(group))
        .map(|group| page_of(*group))
        .collect()
}

/// The device's pages under "Sound" and under "Device" in the sidebar.
pub fn pages(snapshot: &DeviceSnapshot, one_earbud_only: bool) -> (Vec<Page>, Vec<Page>) {
    let mut present: Vec<SettingGroup> = groups(snapshot)
        .into_iter()
        .map(|(group, _)| group)
        .collect();
    // with one earbud the equalizer offers nothing, but its page says why and still imports and exports profiles
    let has_equalizer_category = snapshot
        .categories
        .iter()
        .any(|(category, _)| category.to_string() == "equalizer");
    if one_earbud_only && has_equalizer_category && !present.contains(&SettingGroup::Equalizer) {
        present.push(SettingGroup::Equalizer);
    }
    (sound_section(&present), device_section(&present))
}

#[cfg(test)]
mod tests {
    use openscq30_lib::settings::{CategoryId, SettingId};

    use super::*;

    fn snapshot(categories: Vec<(CategoryId, Vec<SettingId>)>) -> DeviceSnapshot {
        DeviceSnapshot {
            mac_address: MacAddr6::nil(),
            model: DeviceModel::SoundcoreA3954,
            is_demo: false,
            categories,
            settings: Default::default(),
            presets: Vec::new(),
            last_applied_preset: None,
        }
    }

    /// The release window's section rule, pinned here so the shared sidebar cannot move a page between SOUND and
    /// DEVICE unnoticed (#358): Sound and effects and Quick presets are sound pages, and the remaining groups keep
    /// their shared order under DEVICE.
    #[test]
    fn the_sidebar_lists_the_sound_and_device_sections_in_the_shared_order() {
        let snapshot = snapshot(vec![
            (CategoryId::SoundModes, vec![SettingId::AmbientSoundMode]),
            (CategoryId::Equalizer, vec![SettingId::VolumeAdjustments]),
            (CategoryId::Miscellaneous, vec![SettingId::Ldac]),
            (
                CategoryId::ButtonConfiguration,
                vec![SettingId::LeftSinglePress],
            ),
            (
                CategoryId::DeviceInformation,
                vec![SettingId::FirmwareVersion],
            ),
        ]);

        assert_eq!(
            (
                vec![
                    Page::SoundModes,
                    Page::Equalizer,
                    Page::Effects,
                    Page::Presets
                ],
                vec![Page::Controls, Page::About],
            ),
            pages(&snapshot, false)
        );
    }

    /// One earbud removes the equalizer's settings, but its page stays under SOUND because it explains the
    /// restriction and still imports and exports profiles; the order does not change.
    #[test]
    fn the_one_earbud_equalizer_page_stays_in_sound_after_the_sound_groups() {
        let snapshot = snapshot(vec![(CategoryId::Equalizer, Vec::new())]);

        assert_eq!(
            (vec![Page::Equalizer, Page::Presets], Vec::new()),
            pages(&snapshot, true)
        );
        assert_eq!(
            (vec![Page::Presets], Vec::new()),
            pages(&snapshot, false),
            "without one earbud the empty category offers no equalizer page"
        );
    }
}

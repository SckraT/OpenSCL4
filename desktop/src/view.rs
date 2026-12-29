//! Turns what the app knows into what the window shows.

use openscq30_i18n::Translate;
use openscq30_lib::DeviceModel;
use strum::VariantArray;

use crate::{
    ModelOption, Page, art,
    model::{
        device_art::{self, DeviceArt, DeviceKind, EarbudsColor},
        devices::split_brand,
        groups::SettingGroup,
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

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn the_sidebar_lists_the_sound_and_device_sections_in_the_shared_order() {
        use SettingGroup::*;
        let shown = [About, Controls, SoundEffects, Equalizer, SoundModes];
        assert_eq!(
            sound_section(&shown),
            [
                Page::SoundModes,
                Page::Equalizer,
                Page::Effects,
                Page::Presets
            ]
        );
        assert_eq!(device_section(&shown), [Page::Controls, Page::About]);
    }
    #[test]
    fn the_equalizer_page_stays_in_sound_without_other_sound_groups() {
        assert_eq!(
            sound_section(&[SettingGroup::Equalizer]),
            [Page::Equalizer, Page::Presets]
        );
    }
}

//! Turns what the app knows into what the window shows.

use openscl4_i18n::Translate;
use openscl4_lib::DeviceModel;
use slint::ComponentHandle;
use strum::VariantArray;

use crate::{
    AppState, AppWindow, ModelOption, Page, art,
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

/// Stable setting destination, also used to group stored preset fields.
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

/// The SOUND section's targets in the shared order, before combining any menu items.
pub fn sound_section(present: &[SettingGroup]) -> Vec<Page> {
    let mut pages: Vec<Page> = SOUND_GROUPS
        .iter()
        .filter(|group| present.contains(group))
        .map(|group| page_of(*group))
        .collect();
    pages.push(Page::Presets);
    pages
}

/// The DEVICE section's targets in the shared order, before combining any menu items.
pub fn device_section(present: &[SettingGroup]) -> Vec<Page> {
    SettingGroup::ALL
        .iter()
        .filter(|group| !SOUND_GROUPS.contains(group) && present.contains(group))
        .map(|group| page_of(*group))
        .collect()
}

/// Activate each pair with its screen (#682 and #683). Until then every target has its own page.
pub const SECTIONS: Sections = Sections {
    sound: false,
    comfort: false,
};

#[derive(Clone, Copy)]
pub struct Sections {
    sound: bool,
    comfort: bool,
}

impl Sections {
    /// The first target identifies a combined menu item. An Overview shortcut retains its own target.
    pub fn page(self, target: Page) -> Page {
        match target {
            Page::Effects if self.sound => Page::SoundModes,
            Page::Power if self.comfort => Page::Comfort,
            _ => target,
        }
    }

    pub fn menu(self, targets: &[Page]) -> Vec<Page> {
        let mut pages = Vec::with_capacity(targets.len());
        for &target in targets {
            let page = self.page(target);
            if !pages.contains(&page) {
                // Sound precedes Equalizer even on a model with effects alone.
                if page == Page::SoundModes {
                    pages.insert(0, page);
                } else {
                    pages.push(page);
                }
            }
        }
        pages
    }

    /// A menu click opens the first offered block. A direct link opens the requested block
    /// when present. A stale target must never leave the window on an empty page.
    pub fn resolve(self, requested: Page, targets: &[Page]) -> Page {
        if matches!(
            requested,
            Page::Overview | Page::Devices | Page::Settings | Page::Diagnostics
        ) || targets.contains(&requested)
        {
            return requested;
        }
        targets
            .iter()
            .copied()
            .find(|&target| self.page(target) == self.page(requested))
            .unwrap_or(Page::Overview)
    }

    pub fn select(self, window: &AppWindow, requested: Page, targets: &[Page]) {
        let state = window.global::<AppState>();
        let target = self.resolve(requested, targets);
        let page = self.page(target);
        if state.get_page() != page || state.get_page_target() != target {
            state.set_page_target(target);
            state.set_page(page);
            window.invoke_reveal_page_target();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn combined_sections_keep_each_supported_destination_and_have_one_menu_item() {
        use Page::*;
        for (sections, first, second) in [
            (
                Sections {
                    sound: true,
                    comfort: false,
                },
                SoundModes,
                Effects,
            ),
            (
                Sections {
                    sound: false,
                    comfort: true,
                },
                Comfort,
                Power,
            ),
        ] {
            for targets in [vec![], vec![first], vec![second], vec![first, second]] {
                let expected = if targets.is_empty() {
                    vec![]
                } else {
                    vec![first]
                };
                assert_eq!(sections.menu(&targets), expected);
                for requested in [first, second] {
                    let target = sections.resolve(requested, &targets);
                    if targets.contains(&requested) {
                        assert_eq!(target, requested);
                    } else {
                        assert_eq!(target, targets.first().copied().unwrap_or(Overview));
                    }
                    assert_eq!(
                        sections.page(target),
                        if targets.is_empty() { Overview } else { first }
                    );
                }
            }
        }
    }

    #[test]
    fn merging_one_pair_keeps_the_other_items_in_place() {
        use Page::*;
        let sound = [SoundModes, Equalizer, Effects, Presets];
        let device = [Controls, Comfort, Power, About];
        let audio = Sections {
            sound: true,
            comfort: false,
        };
        assert_eq!(audio.menu(&sound), [SoundModes, Equalizer, Presets]);
        assert_eq!(
            audio.menu(&[Equalizer, Effects, Presets]),
            [SoundModes, Equalizer, Presets]
        );
        assert_eq!(audio.menu(&device), device);
        let listening = Sections {
            sound: false,
            comfort: true,
        };
        assert_eq!(listening.menu(&sound), sound);
        assert_eq!(listening.menu(&device), [Controls, Comfort, About]);
    }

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

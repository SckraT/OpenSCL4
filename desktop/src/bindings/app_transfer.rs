//! The AppWindow backend's profile import and export, and the quick-preset editor's data.
//!
//! The existing Equalizer page already draws the import and export panels and the existing Quick presets page already
//! draws the editor of which fields a preset applies; this module supplies what those panels show without a window, so
//! its rules are testable on their own:
//!
//! - the file format stays the client's compatible 1.x profile exchange: a JSON array of
//!   `{"name": string, "volumeAdjustments": [dB, …]}`. The gains are decibels as floating point in the file and tenths
//!   of a decibel in the [`openscl4_profiles`] store, so a profile written by the release client imports into the
//!   versioned store, exports back to the same text and re-imports to the same record;
//! - an import is previewed with the shared client rule before anything is written: a bad band count or a gain
//!   outside the model's measured range blocks the file, and a file that is not a profiles file, is too large or
//!   cannot be read is a typed note instead of a store change;
//! - the editor lists every stored field of a preset, including the 1.x settings the client cannot write, so the user
//!   sees what a preset holds; whether a field is enabled is part of the stored record, and application only writes
//!   the supported enabled fields (that projection lives in [`super::profiles`]).
//!
//! The platform side (the file dialog and the clipboard) is a [`Setup`] of function seams: the production window
//! opens the release window's own dialogs on a blocking thread, while the headless tests pass closures over a
//! temporary directory and an in-memory clipboard.

use std::{
    path::{Path, PathBuf},
    sync::Arc,
};

use openscl4_i18n::Translate;
use openscl4_lib::{
    client::{
        equalizer::{
            ImportStatus, TransferProfile, device_values, parse_profiles, preview_import,
            profile_write_name, profiles_json,
        },
        saved_presets::{stored_mode, stored_mode_name},
        sound_mode::ambient_mode_label,
    },
    settings::{Equalizer, SettingId},
};
use openscl4_profiles::{PresetValue, QuickPreset};

use crate::{ImportItem, PresetFieldRow, PresetGroup, TransferNote};

/// The file name the release client uses for its profile export; the desktop save dialog suggests it.
pub(super) const EXPORT_FILE_NAME: &str = "openscl4-equalizer-profiles.json";

/// The largest profile file the window reads, as the release window's import limit.
pub(super) const MAX_IMPORT_BYTES: u64 = 1024 * 1024;

/// The catalog's name of a setting, so a stored field and a preset card use the same words.
pub(super) fn field_label(setting_id: &str) -> String {
    setting_id
        .parse::<SettingId>()
        .map_or_else(|_| setting_id.to_owned(), |setting| setting.translate())
}

/// The library category of a stored setting whose id does not name its own group.
///
/// The editor has no device snapshot to read a category from, so the equalizer fields that only the equalizer page
/// offers are placed by the category the release client finds them in.
fn category_of(id: &str) -> Option<&'static str> {
    matches!(
        id,
        "volumeAdjustments" | "presetEqualizerProfile" | "customEqualizerProfile"
    )
    .then_some("equalizer")
}

pub(super) type ClipboardWriter = Arc<dyn Fn(&str) -> bool + Send + Sync>;

pub(super) fn copy(window: &crate::AppWindow, writer: &ClipboardWriter, text: &str) {
    if writer(text) {
        super::app_preferences::toast(window, crate::ToastKind::Copied);
    } else {
        tracing::warn!("could not write to the clipboard");
    }
}

/// The platform parts of the transfer panels: the file dialogs and the clipboard.
///
/// A seam rather than direct calls, because the panels' state machine and the store round-trip are tested headlessly:
/// the production setup opens the platform dialogs and the tests return fixed paths and an in-memory clipboard.
pub(super) struct Setup {
    /// Asks where to read a profiles file from; `None` means the open dialog was cancelled.
    pub(super) open: Arc<dyn Fn() -> Option<PathBuf> + Send + Sync>,
    /// Asks where to write the exported profiles; `None` means the save dialog was cancelled.
    pub(super) save: Arc<dyn Fn() -> Option<PathBuf> + Send + Sync>,
    /// The clipboard's text, if it holds any.
    pub(super) clipboard_text: Arc<dyn Fn() -> Option<String> + Send + Sync>,
    /// Replaces the clipboard's text.
    pub(super) set_clipboard_text: ClipboardWriter,
}

impl Setup {
    /// The production setup: the platform's open and save dialogs and its clipboard.
    ///
    /// A debug build lets the UI Automation scenario name the import and export paths through
    /// `OPENSCL4_TEST_PROFILE_IMPORT_PATH` and `OPENSCL4_TEST_PROFILE_EXPORT_PATH` instead of a dialog it
    /// cannot drive; a release build always asks the user.
    pub(super) fn platform() -> Self {
        Self {
            open: Arc::new(|| {
                #[cfg(debug_assertions)]
                if let Some(path) = std::env::var_os("OPENSCL4_TEST_PROFILE_IMPORT_PATH") {
                    return Some(PathBuf::from(path));
                }
                rfd::FileDialog::new()
                    .add_filter("JSON", &["json"])
                    .add_filter("*", &["*"])
                    .pick_file()
            }),
            save: Arc::new(|| {
                #[cfg(debug_assertions)]
                if let Some(path) = std::env::var_os("OPENSCL4_TEST_PROFILE_EXPORT_PATH") {
                    return Some(PathBuf::from(path));
                }
                rfd::FileDialog::new()
                    .set_file_name(EXPORT_FILE_NAME)
                    .add_filter("JSON", &["json"])
                    .save_file()
            }),
            clipboard_text: Arc::new(|| {
                let mut clipboard = arboard::Clipboard::new().ok()?;
                clipboard.get_text().ok()
            }),
            set_clipboard_text: Arc::new(|text| {
                arboard::Clipboard::new()
                    .and_then(|mut clipboard| clipboard.set_text(text.to_owned()))
                    .is_ok()
            }),
        }
    }
}

/// The typed end of one asynchronous transfer action, so its result reaches the window from the blocking thread.
pub(super) enum Report {
    /// A profiles file (or the clipboard) was read for the import preview.
    ImportText(Result<String, TransferNote>),
    /// The export wrote its file; the count is how many profiles it carried.
    Exported(Result<(PathBuf, usize), TransferNote>),
}

/// Reads a profiles file with the release window's size limit and typed notes.
pub(super) fn read_profiles_file(path: &Path) -> Result<String, TransferNote> {
    let size = std::fs::metadata(path)
        .map_err(|_| TransferNote::ReadFailed)?
        .len();
    if size > MAX_IMPORT_BYTES {
        return Err(TransferNote::TooLarge);
    }
    std::fs::read_to_string(path).map_err(|error| {
        tracing::warn!("could not read the profiles file: {error}");
        TransferNote::ReadFailed
    })
}

/// Writes profiles in the client's own file format.
pub(super) fn write_profiles_file(
    path: &Path,
    profiles: &[TransferProfile],
) -> Result<(), TransferNote> {
    std::fs::write(path, profiles_json(profiles)).map_err(|error| {
        tracing::warn!("could not write the profiles file: {error}");
        TransferNote::FileSaveFailed
    })
}

/// What importing `text` would do with each profile, as the import dialog shows it.
pub(super) struct ImportPreview {
    /// The parsed profiles, kept so confirming the import does not parse the same text again.
    pub(super) profiles: Vec<TransferProfile>,
    /// The dialog's rows.
    pub(super) items: Vec<ImportItem>,
    /// Whether at least one profile cannot be used with this device, which blocks the whole file.
    pub(super) blocked: bool,
}

/// Parses and previews a profiles file for `equalizer`, the model's measured curve.
///
/// `None` when the text is not a profiles file or holds no profile; the window then shows its "not an equalizer
/// profiles file" note. The preview itself is the shared client rule, so a preview and the store's import agree on
/// which files the device can take.
pub(super) fn import_preview(
    text: &str,
    equalizer: Option<&Equalizer>,
    saved_names: &[String],
) -> Option<ImportPreview> {
    let profiles = parse_profiles(text)?;
    let names: Vec<&str> = saved_names.iter().map(String::as_str).collect();
    let statuses = preview_import(&profiles, &names, equalizer);
    if statuses.is_empty() {
        return None;
    }
    let blocked = statuses.iter().any(|status| !status.is_valid());
    let items = profiles
        .iter()
        .zip(statuses)
        .map(|(profile, status)| {
            Some(ImportItem {
                name: profile_write_name(&profile.name, names.iter().copied())?.into(),
                curve: match equalizer {
                    Some(equalizer) if status.is_valid() => crate::equalizer::mini_curve(
                        &device_values(profile, equalizer.fraction_digits),
                        equalizer,
                    )
                    .into(),
                    _ => Default::default(),
                },
                status: match status {
                    ImportStatus::New => 0,
                    ImportStatus::Replaces => 1,
                    ImportStatus::WrongBandCount => 2,
                    ImportStatus::OutOfRange => 3,
                },
                bands: i32::try_from(profile.volume_adjustments.len()).unwrap_or_default(),
            })
        })
        .collect::<Option<Vec<_>>>()?;
    Some(ImportPreview {
        profiles,
        items,
        blocked,
    })
}

/// The profiles chosen for export, in the store's name order, as the client's own file format carries them.
///
/// The gains are the device's measured visible bands: a stored 1.x curve keeps its leading bands for the export, and
/// the file therefore imports back as the same visible profile.
pub(super) fn exported_profiles(
    profiles: impl IntoIterator<Item = (String, Vec<i16>)>,
    equalizer: &Equalizer,
) -> Vec<TransferProfile> {
    let bands = equalizer.band_hz.len();
    profiles
        .into_iter()
        .map(|(name, gains)| TransferProfile {
            name,
            volume_adjustments: openscl4_lib::client::equalizer::decibels(
                &gains[..gains.len().min(bands)],
                equalizer.fraction_digits,
            ),
        })
        .collect()
}

/// Check names as a recipient with an empty library would, without
/// changing the stored spelling or imposing this device's curve limits.
pub(super) fn can_export(profiles: &[TransferProfile]) -> bool {
    !preview_import(profiles, &[], None).is_empty()
}

/// The full JSON text the window copies to the clipboard.
pub(super) fn export_text(profiles: &[TransferProfile]) -> String {
    profiles_json(profiles)
}

/// The editor keeps the shared group order and original targets even when a sidebar item covers two groups.
///
/// A field's value is shown the way the card already names things: the shared catalog translates the setting, and the
/// stored 1.x mode names are the ones the release window shows for the same field. A custom curve is drawn instead of
/// being written out, exactly as the release editor does.
pub(super) fn editor_groups(
    preset: &QuickPreset,
    target: &crate::PresetTarget,
    equalizer: Option<&Equalizer>,
    on: &str,
    off: &str,
) -> Vec<PresetGroup> {
    let fields = unique_fields(preset);
    openscl4_lib::client::groups::SettingGroup::ALL
        .iter()
        .filter_map(|group| {
            let rows: Vec<PresetFieldRow> = fields
                .iter()
                .copied()
                .filter(|field| group_of(field.setting_id.as_str()) == *group)
                .map(|field| PresetFieldRow {
                    target: target.clone(),
                    id: field.setting_id.clone().into(),
                    label: field_label(&field.setting_id).into(),
                    value: value_text(field, on, off).into(),
                    enabled: field.is_enabled,
                    curve: editor_curve(field, equalizer),
                })
                .collect();
            if rows.is_empty() {
                return None;
            }
            Some(PresetGroup {
                page: crate::view::page_of(*group),
                fields: slint::ModelRc::new(slint::VecModel::from(rows)),
            })
        })
        .collect()
}

/// The page a stored field belongs to; a setting this build does not know stays visible on the "Other" page.
fn group_of(setting_id: &str) -> openscl4_lib::client::groups::SettingGroup {
    let Ok(id) = setting_id.parse::<SettingId>() else {
        return openscl4_lib::client::groups::SettingGroup::Other;
    };
    let id: &'static str = id.into();
    openscl4_lib::client::groups::setting_group(id, category_of(id))
}

/// One field per stored setting, in the preset's own order.///
/// The client's stored presets can repeat a setting across old categories; the editor shows one row per setting and
/// the value the release rule would apply: the last enabled occurrence, else the last one.
fn unique_fields(preset: &QuickPreset) -> Vec<&openscl4_profiles::QuickPresetField> {
    let mut order: Vec<&str> = Vec::new();
    for field in &preset.fields {
        if !order.contains(&field.setting_id.as_str()) {
            order.push(field.setting_id.as_str());
        }
    }
    order
        .into_iter()
        .filter_map(|id| {
            let fields: Vec<&openscl4_profiles::QuickPresetField> = preset
                .fields
                .iter()
                .filter(|field| field.setting_id == id)
                .collect();
            let field = fields
                .iter()
                .rev()
                .find(|field| field.is_enabled)
                .copied()
                .or_else(|| fields.last().copied())?;
            Some(field)
        })
        .collect()
}

/// The text of a stored field's value, as the editor's second line shows it.
fn value_text(field: &openscl4_profiles::QuickPresetField, on: &str, off: &str) -> String {
    match (&field.setting_id[..], &field.value) {
        // A custom curve is drawn below the label instead of being named.
        ("volumeAdjustments", _) => String::new(),
        (_, PresetValue::Bool(value)) => {
            if *value {
                on.to_owned()
            } else {
                off.to_owned()
            }
        }
        (_, PresetValue::U16(value)) => value.to_string(),
        (_, PresetValue::OptionalU16(value)) => {
            value.map(|value| value.to_string()).unwrap_or_default()
        }
        (_, PresetValue::I32(value)) => value.to_string(),
        (_, PresetValue::F32(value)) => {
            if value.fract() == 0.0 {
                format!("{}", *value as i64)
            } else {
                let text = format!("{value}");
                text.trim_end_matches('0').trim_end_matches('.').to_owned()
            }
        }
        (_, PresetValue::String(value)) => localized_value(&field.setting_id, value),
        (_, PresetValue::OptionalString(value)) => value
            .as_deref()
            .map(|value| localized_value(&field.setting_id, value))
            .unwrap_or_default(),
        (_, PresetValue::StringVec(values)) => values.join(", "),
        (_, PresetValue::U16Vec(values)) => values
            .iter()
            .map(u16::to_string)
            .collect::<Vec<_>>()
            .join(", "),
        // The command variants are not readable state: the editor shows no value for them.
        (_, PresetValue::I16Vec(_))
        | (_, PresetValue::ModifiableSelectCommand(_))
        | (_, PresetValue::MultiSelectWithRemoveCommand(_)) => String::new(),
    }
}

/// A stored mode name in the window's language; any other stored string is shown as stored.
fn localized_value(setting_id: &str, value: &str) -> String {
    if setting_id == "ambientSoundMode"
        && let Some(name) = stored_mode(value).and_then(stored_mode_name)
    {
        return ambient_mode_label(name).unwrap_or_else(|| value.to_owned());
    }
    value.to_owned()
}

/// The path of a preset field's custom curve, when the field carries one.
fn editor_curve(
    field: &openscl4_profiles::QuickPresetField,
    equalizer: Option<&Equalizer>,
) -> slint::SharedString {
    match (field.setting_id.as_str(), &field.value, equalizer) {
        ("volumeAdjustments", PresetValue::I16Vec(gains), Some(equalizer)) => {
            crate::equalizer::mini_curve(gains, equalizer).into()
        }
        _ => slint::SharedString::default(),
    }
}

#[cfg(test)]
mod tests {
    use slint::Model;

    use super::*;

    /// The A3954's measured visible curve: eight bands, tenths of a decibel from -12.0 to +13.4 dB.
    fn a3954_equalizer() -> Equalizer {
        crate::equalizer::core_equalizer(openscl4_models::ModelDriver::A3954)
            .expect("the Liberty 4 Pro has a measured visible curve")
    }

    fn field(
        setting_id: SettingId,
        value: PresetValue,
        is_enabled: bool,
    ) -> openscl4_profiles::QuickPresetField {
        let setting_id: &'static str = setting_id.into();
        openscl4_profiles::QuickPresetField {
            setting_id: setting_id.to_owned(),
            value,
            is_enabled,
        }
    }

    fn preset(fields: Vec<openscl4_profiles::QuickPresetField>) -> QuickPreset {
        QuickPreset {
            key: openscl4_profiles::ProfileKey {
                model: "A3954".to_owned(),
                name: "Работа".to_owned(),
            },
            fields,
        }
    }

    fn profile(name: &str, gains: &[f64]) -> TransferProfile {
        TransferProfile {
            name: name.to_owned(),
            volume_adjustments: gains.to_vec(),
        }
    }

    const FLAT: [f64; 8] = [0.0; 8];

    #[test]
    fn the_client_format_written_by_the_window_reads_back_the_same() {
        let profiles = vec![
            profile("В дороге", &[-12.0, 0.0, 13.4, 0.0, 0.0, 0.0, 0.0, 0.0]),
            profile("Тихий", &FLAT),
        ];
        let json = export_text(&profiles);
        let reference = include_str!("../../../lib/tests/fixtures/profile_exchange.json").trim();
        assert_eq!(
            reference, json,
            "the same document the Android bridge exports"
        );
        assert_eq!(Some(profiles.clone()), parse_profiles(reference));
        assert_eq!(Some(profiles.clone()), parse_profiles(&json));
        assert!(
            json.contains("volumeAdjustments"),
            "the export keeps the 1.x field spelling: {json}"
        );
    }

    #[test]
    fn a_profiles_file_is_previewed_with_the_shared_client_rule() {
        let equalizer = a3954_equalizer();
        let preview = import_preview(
            &export_text(&[
                profile("Новый", &FLAT),
                profile("Сохранённый", &FLAT),
                profile("Короткий", &[1.0, 2.0]),
                profile("Громкий", &[20.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0]),
            ]),
            Some(&equalizer),
            &["Сохранённый".to_owned()],
        )
        .expect("a profiles file is previewed");

        let statuses: Vec<i32> = preview.items.iter().map(|item| item.status).collect();
        assert_eq!(
            vec![0, 1, 2, 3],
            statuses,
            "new, replaces, wrong bands, out of range"
        );
        assert!(
            preview.blocked,
            "a file with a profile this device cannot take blocks the import"
        );
        let counts: Vec<i32> = preview.items.iter().map(|item| item.bands).collect();
        assert_eq!(vec![8, 8, 2, 8], counts);
        assert!(
            preview.items[2].curve.is_empty() && preview.items[3].curve.is_empty(),
            "an unusable profile is not drawn"
        );
        assert!(
            !preview.items[0].curve.is_empty(),
            "a usable profile is drawn on the measured curve"
        );
    }

    #[test]
    fn text_that_is_not_a_profiles_file_is_not_previewed() {
        let equalizer = a3954_equalizer();
        assert!(import_preview("hello", Some(&equalizer), &[]).is_none());
        assert!(import_preview(r#"{"name": "not a list"}"#, Some(&equalizer), &[]).is_none());
        assert!(import_preview("[]", Some(&equalizer), &[]).is_none());
        assert!(import_preview(r#"[{"name": "no values"}]"#, Some(&equalizer), &[]).is_none());
    }

    #[test]
    fn an_import_of_the_ported_gains_writes_the_store_values_and_exports_them_again() {
        let equalizer = a3954_equalizer();
        let text = export_text(&[profile(
            "В дороге",
            &[-12.0, 0.0, 13.4, 0.0, 0.0, 0.0, 0.0, 0.0],
        )]);
        let preview = import_preview(&text, Some(&equalizer), &[]).expect("a usable file");
        assert!(!preview.blocked);
        let gains = openscl4_lib::client::equalizer::device_values(
            &preview.profiles[0],
            equalizer.fraction_digits,
        );
        assert_eq!(vec![-120, 0, 134, 0, 0, 0, 0, 0], gains);
        // Exporting the stored gains writes the same decibels, so a re-import sees the same profile.
        let exported = exported_profiles([("В дороге".to_owned(), gains)], &equalizer);
        assert_eq!(preview.profiles[0], exported[0]);
    }

    #[test]
    fn an_export_keeps_only_the_measured_visible_bands() {
        let equalizer = a3954_equalizer();
        // A migrated 1.x profile stores the legacy ten bands; the file carries the eight the device measures.
        let exported = exported_profiles(
            [(
                "Старый".to_owned(),
                vec![-120, 0, 134, 0, 0, 0, 0, 0, 60, -30],
            )],
            &equalizer,
        );
        assert_eq!(8, exported[0].volume_adjustments.len());
        assert_eq!(
            profile("Старый", &[-12.0, 0.0, 13.4, 0.0, 0.0, 0.0, 0.0, 0.0]),
            exported[0]
        );
    }

    #[test]
    fn a_profiles_file_reads_with_its_size_limit_and_typed_notes() {
        let directory = tempfile::tempdir().expect("temporary directory");
        for filename in [
            EXPORT_FILE_NAME,
            "openscq30-equalizer-profiles.json",
            "profiles.backup",
        ] {
            let path = directory.path().join(filename);
            std::fs::write(&path, export_text(&[profile("Мой", &FLAT)]))
                .expect("the test writes the file");
            let text = read_profiles_file(&path).expect("a profiles file is read");
            let preview = import_preview(&text, Some(&a3954_equalizer()), &[])
                .expect("a valid document is accepted regardless of its name");
            assert!(!preview.blocked);
        }
        assert_eq!(
            TransferNote::ReadFailed,
            read_profiles_file(&directory.path().join("missing.json"))
                .expect_err("a missing file is a typed note")
        );

        let large = directory.path().join("large.json");
        std::fs::write(
            &large,
            vec![b' '; usize::try_from(MAX_IMPORT_BYTES + 1).expect("fits")],
        )
        .expect("the test writes the large file");
        assert_eq!(
            TransferNote::TooLarge,
            read_profiles_file(&large).expect_err("a file past the limit is refused")
        );
    }

    #[test]
    fn a_written_export_reads_back_with_the_same_profiles() {
        let directory = tempfile::tempdir().expect("temporary directory");
        let path = directory.path().join("export.json");
        let profiles = [profile("Мой", &FLAT)];
        write_profiles_file(&path, &profiles).expect("the export writes");
        let text = std::fs::read_to_string(&path).expect("the test reads the export");
        assert_eq!(Some(profiles.to_vec()), parse_profiles(&text));
    }

    #[test]
    fn the_editor_lists_every_stored_field_with_its_enabled_flag() {
        let preset = preset(vec![
            field(
                SettingId::AmbientSoundMode,
                PresetValue::String("NoiseCanceling".to_owned()),
                true,
            ),
            field(SettingId::ManualNoiseCanceling, PresetValue::I32(3), true),
            field(
                SettingId::VolumeAdjustments,
                PresetValue::I16Vec(vec![60, -30]),
                true,
            ),
            field(SettingId::Ldac, PresetValue::Bool(true), false),
        ]);
        let groups = editor_groups(
            &preset,
            &crate::PresetTarget::default(),
            Some(&a3954_equalizer()),
            "on",
            "off",
        );
        let rows: Vec<PresetFieldRow> = groups
            .iter()
            .flat_map(|group| group.fields.iter())
            .collect();
        let ids: Vec<String> = rows.iter().map(|row| row.id.to_string()).collect();
        assert!(
            ids.contains(&"ambientSoundMode".to_owned())
                && ids.contains(&"manualNoiseCanceling".to_owned())
                && ids.contains(&"volumeAdjustments".to_owned())
                && ids.contains(&"ldac".to_owned()),
            "every stored field is editable: {ids:?}"
        );
        let ambient = rows
            .iter()
            .find(|row| row.id == "ambientSoundMode")
            .expect("the mode row");
        assert!(ambient.enabled);
        assert_eq!(
            ambient_mode_label("NoiseCanceling").expect("the shared catalog names the mode"),
            ambient.value.as_str(),
            "the stored 1.x mode name is shown in the window's language"
        );
        assert!(!ambient.label.is_empty(), "the setting is named");
        let ldac = rows
            .iter()
            .find(|row| row.id == "ldac")
            .expect("the LDAC row");
        assert!(!ldac.enabled, "a disabled field stays disabled");
        assert_eq!(
            "on",
            ldac.value.as_str(),
            "a boolean value uses the window's words"
        );
        let curve = rows
            .iter()
            .find(|row| row.id == "volumeAdjustments")
            .expect("the curve row");
        assert!(!curve.curve.is_empty(), "the custom curve is drawn");
        assert_eq!(
            "",
            curve.value.as_str(),
            "the curve is not also written out"
        );
    }

    #[test]
    fn a_field_this_build_does_not_know_stays_visible_on_the_other_page() {
        let preset = preset(vec![
            openscl4_profiles::QuickPresetField {
                setting_id: "someFutureSetting".to_owned(),
                value: PresetValue::Bool(true),
                is_enabled: true,
            },
            field(
                SettingId::VolumeAdjustments,
                PresetValue::I16Vec(vec![60]),
                true,
            ),
        ]);
        let groups = editor_groups(
            &preset,
            &crate::PresetTarget::default(),
            Some(&a3954_equalizer()),
            "on",
            "off",
        );
        let other: Vec<PresetFieldRow> = groups
            .iter()
            .filter(|group| group.page == crate::Page::Other)
            .flat_map(|group| group.fields.iter())
            .collect();
        assert_eq!(1, other.len(), "the unknown stored field is still editable");
        assert_eq!("someFutureSetting", other[0].id.as_str());
        assert_eq!("someFutureSetting", other[0].label.as_str());
        assert_eq!("on", other[0].value.as_str());
    }

    #[test]
    fn the_editor_keeps_each_original_section_and_its_stored_field() {
        use crate::Page;
        let preset = preset(vec![
            field(SettingId::LowBatteryPrompt, PresetValue::Bool(true), true),
            field(SettingId::WearingDetection, PresetValue::Bool(true), true),
            field(SettingId::Ldac, PresetValue::Bool(false), true),
            field(SettingId::ManualTransparency, PresetValue::I32(2), false),
        ]);
        let groups = editor_groups(&preset, &crate::PresetTarget::default(), None, "on", "off");
        let fields: Vec<_> = groups
            .iter()
            .map(|group| {
                assert_eq!(group.fields.row_count(), 1);
                (group.page, group.fields.row_data(0).unwrap().id.to_string())
            })
            .collect();
        assert_eq!(
            fields,
            [
                (Page::SoundModes, "manualTransparency".to_owned()),
                (Page::Effects, "ldac".to_owned()),
                (Page::Comfort, "wearingDetection".to_owned()),
                (Page::Power, "lowBatteryPrompt".to_owned()),
            ]
        );
    }

    #[test]
    fn the_editor_keeps_the_preset_order_within_a_page() {
        let preset = preset(vec![
            field(
                SettingId::VolumeAdjustments,
                PresetValue::I16Vec(vec![60]),
                true,
            ),
            field(
                SettingId::AmbientSoundMode,
                PresetValue::String("Normal".to_owned()),
                true,
            ),
            field(SettingId::ManualTransparency, PresetValue::I32(2), false),
        ]);
        let groups = editor_groups(
            &preset,
            &crate::PresetTarget::default(),
            Some(&a3954_equalizer()),
            "on",
            "off",
        );
        // The two mode fields share the sound-mode page in their stored order; the curve is on the equalizer page.
        let sound_modes: Vec<String> = groups
            .iter()
            .filter(|group| group.page == crate::Page::SoundModes)
            .flat_map(|group| group.fields.iter().map(|row| row.id.to_string()))
            .collect();
        assert_eq!(vec!["ambientSoundMode", "manualTransparency"], sound_modes);
        let equalizer: Vec<String> = groups
            .iter()
            .filter(|group| group.page == crate::Page::Equalizer)
            .flat_map(|group| group.fields.iter().map(|row| row.id.to_string()))
            .collect();
        assert_eq!(vec!["volumeAdjustments"], equalizer);
    }
}

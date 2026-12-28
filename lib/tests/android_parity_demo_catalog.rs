//! Checks the committed Android parity legacy-demo fixture against the live
//! legacy demo drivers at the current revision.
//!
//! The fixture `docs/model-parity-android-legacy-demo.json` keeps the sanitised
//! setting facts (type, range, options, demo control values, hidden/disabled
//! ids) for all 40 public codes.  Regenerate it after an intentional legacy
//! driver change with:
//!
//! `ANDROID_PARITY_WRITE_FIXTURE=1 cargo test --locked -p openscq30-lib --features legacy-protocol --test android_parity_demo_catalog`

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use macaddr::MacAddr6;
    use openscq30_lib::{
        DeviceModel,
        client::{
            SettingMap,
            controls::{SettingControl, setting_control},
        },
        settings::Setting,
        storage::OpenSCQ30Database,
    };
    use serde_json::{Map, Value, json};
    use strum::IntoEnumIterator;

    const FIXTURE_PATH: &str = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../docs/model-parity-android-legacy-demo.json"
    );
    const SOURCE_REVISION: &str = "6ffbed9c3f25a13d8ee49e5377dcf43092dd2192";

    fn setting_fact(setting: &Setting) -> Value {
        match setting {
            Setting::Toggle { value } => json!({"type": "toggle", "value": value}),
            Setting::I32Range { setting, .. } => json!({
                "type": "i32Range",
                "start": setting.range.start(),
                "end": setting.range.end(),
                "step": setting.step,
            }),
            Setting::Select { setting, value } => json!({
                "type": "select",
                "options": &setting.options,
                "value": value,
            }),
            Setting::OptionalSelect { setting, .. } => json!({
                "type": "optionalSelect",
                "options": &setting.options,
            }),
            Setting::ModifiableSelect { setting, .. } => json!({
                "type": "modifiableSelect",
                "optionCount": setting.options.len(),
            }),
            Setting::MultiSelect { setting, .. } => json!({
                "type": "multiSelect",
                "optionCount": setting.options.len(),
            }),
            Setting::MultiSelectWithRemove { setting, .. } => json!({
                "type": "multiSelectWithRemove",
                "optionCount": setting.options.len(),
            }),
            Setting::Equalizer { setting, .. } => json!({
                "type": "equalizer",
                "bandHz": &setting.band_hz,
                "min": setting.min,
                "max": setting.max,
                "fractionDigits": setting.fraction_digits,
            }),
            Setting::PresetEqualizerProfileSelect {
                equalizer, presets, ..
            } => json!({
                "type": "presetEqualizerProfileSelect",
                "bandHz": &equalizer.band_hz,
                "min": equalizer.min,
                "max": equalizer.max,
                "presetCount": presets.len(),
            }),
            Setting::Information { .. } => json!({"type": "information"}),
            Setting::ImportString { .. } => json!({"type": "importString"}),
            Setting::HueColorPicker { .. } => json!({"type": "hueColorPicker"}),
            Setting::Action => json!({"type": "action"}),
            Setting::ActionSelect { setting } => json!({
                "type": "actionSelect",
                "options": &setting.options,
            }),
            Setting::TimeOfDay { .. } => json!({"type": "timeOfDay"}),
        }
    }

    async fn build_fixture() -> Value {
        let database = Arc::new(OpenSCQ30Database::new_in_memory().await.unwrap());
        let mut models = Map::new();
        for model in DeviceModel::iter() {
            if matches!(model, DeviceModel::SoundcoreDevelopment) {
                continue;
            }
            let code = model.to_string().trim_start_matches("Soundcore").to_owned();
            let registry = model.demo_device_registry(database.clone()).await.unwrap();
            let device = registry.connect(MacAddr6::nil()).await.unwrap();
            let mut setting_map = SettingMap::new();
            let mut ordered = Vec::new();
            for category in device.categories() {
                for id in device.settings_in_category(&category) {
                    if let Some(setting) = device.setting(&id) {
                        let name = id.to_string();
                        setting_map.insert(id, setting.clone());
                        ordered.push((name, setting));
                    }
                }
            }
            let mut hidden = Vec::new();
            let mut disabled = Vec::new();
            for (name, _setting) in &ordered {
                match setting_control(&setting_map, name) {
                    SettingControl::Hidden => hidden.push(name.clone()),
                    SettingControl::Disabled => disabled.push(name.clone()),
                    SettingControl::Enabled => {}
                }
            }
            let settings = ordered
                .iter()
                .map(|(name, setting)| {
                    let mut fact = setting_fact(setting);
                    fact["id"] = json!(name);
                    fact
                })
                .collect::<Vec<_>>();
            models.insert(
                code,
                json!({
                    "settings": settings,
                    "hidden": hidden,
                    "disabled": disabled,
                }),
            );
        }
        json!({
            "sourceRevision": SOURCE_REVISION,
            "models": models,
        })
    }

    #[tokio::test]
    async fn the_committed_demo_catalog_matches_the_live_legacy_demo_drivers() {
        let actual = build_fixture().await;
        if std::env::var("ANDROID_PARITY_WRITE_FIXTURE").is_ok() {
            std::fs::write(
                FIXTURE_PATH,
                format!("{}\n", serde_json::to_string_pretty(&actual).unwrap()),
            )
            .unwrap();
        }
        let committed: Value =
            serde_json::from_str(&std::fs::read_to_string(FIXTURE_PATH).unwrap()).unwrap();
        assert_eq!(committed, actual);
    }
}

//! Russian option labels of the shared setting catalog.
//!
//! This test lives in its own test binary because the Fluent locale is
//! process-global; setting Russian here cannot race the English catalog tests.

use std::str::FromStr;

use i18n_embed::unic_langid::LanguageIdentifier;
use openscl4_lib::client::catalog::{self, Readout, setting as catalog_setting};
use openscl4_lib::settings::{Setting, SettingId};
use openscl4_models::{DeviceState, ModelDriver};
use openscl4_protocol::FrameDecoder;

fn measured_state(model: ModelDriver, bytes: &[u8]) -> DeviceState {
    let mut decoder = FrameDecoder::default();
    decoder.push(bytes);
    let frame = decoder
        .next_frame()
        .expect("the fixture frame decodes")
        .expect("a complete frame");
    model
        .decode_state(&frame.body)
        .expect("the fixture is valid for its driver")
}

fn a3949_state() -> DeviceState {
    measured_state(
        ModelDriver::A3949,
        include_bytes!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../core/data/a3949-state.bin"
        )),
    )
}

fn a3954_state() -> DeviceState {
    measured_state(
        ModelDriver::A3954,
        include_bytes!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../core/data/a3954-state.bin"
        )),
    )
}

fn a3955_state() -> DeviceState {
    measured_state(
        ModelDriver::A3955,
        include_bytes!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../core/data/a3955-state.bin"
        )),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wind_detection_uses_the_same_russian_label_on_open_and_refresh() {
        openscl4_lib::i18n::init(&[LanguageIdentifier::from_str("ru").expect("a valid locale")]);
        let id = SettingId::WindNoiseDetected;
        let setting = catalog_setting(&a3954_state(), &Readout::default(), id)
            .expect("the A3954 reports wind detection");
        let Setting::Information {
            value,
            translated_value,
        } = &setting
        else {
            panic!("wind detection is read-only");
        };
        assert_eq!(value, "false");
        assert_eq!(translated_value, "Нет");
        assert_eq!(catalog::localize_catalog_value(id, setting), "Нет");

        for (value, label) in [("true", "Да"), ("false", "Нет"), ("unknown", "Unavailable")] {
            let cached = Setting::Information {
                value: value.to_owned(),
                translated_value: "Unavailable".to_owned(),
            };
            assert_eq!(catalog::localize_catalog_value(id, cached), label);
        }
    }

    #[test]
    fn russian_locale_localizes_gesture_and_ordinary_option_labels() {
        openscl4_lib::i18n::init(&[LanguageIdentifier::from_str("ru").expect("a valid locale")]);
        let readout = Readout::default();

        let state = a3949_state();
        let Some(Setting::OptionalSelect { setting, value }) =
            catalog_setting(&state, &readout, SettingId::LeftSinglePress)
        else {
            panic!("the A3949 reports left single press");
        };
        let label = |code: &str| {
            let index = setting
                .options
                .iter()
                .position(|option| option == code)
                .unwrap_or_else(|| panic!("{code} is an option"));
            setting.localized_options[index].as_str()
        };
        assert_eq!(label("VolumeUp"), "Увеличить громкость");
        assert_eq!(label("PreviousSong"), "Предыдущий трек");
        assert_eq!(label("NextSong"), "Следующий трек");
        assert_eq!(label("PlayPause"), "Воспроизведение / пауза");
        assert!(
            value.is_none()
                || value
                    .as_deref()
                    .is_some_and(|code| setting.options.iter().any(|option| option == code)),
            "the selected value remains the stable option code, not a translated label"
        );

        let state = a3954_state();
        let Some(Setting::Select {
            setting: ambient, ..
        }) = catalog_setting(&state, &readout, SettingId::AmbientSoundMode)
        else {
            panic!("the A3954 reports ambient sound mode");
        };
        for (code, expected) in [
            ("Normal", "Обычный"),
            ("NoiseCanceling", "Шумоподавление"),
            ("Transparency", "Прозрачность"),
        ] {
            let index = ambient
                .options
                .iter()
                .position(|option| option == code)
                .unwrap_or_else(|| panic!("{code} is an option"));
            assert_eq!(ambient.localized_options[index], expected);
        }

        let Some(Setting::Select {
            setting: auto_power_off,
            ..
        }) = catalog_setting(&state, &readout, SettingId::AutoPowerOff)
        else {
            panic!("the A3954 reports auto power off");
        };
        assert!(
            auto_power_off
                .localized_options
                .iter()
                .any(|label| label == "30 минут"),
            "minute tables use the shared Fluent plural form: {:?}",
            auto_power_off.localized_options
        );

        let Some(Setting::Select {
            setting: refresh_rate,
            ..
        }) = catalog_setting(&state, &readout, SettingId::LimitHighVolumeRefreshRate)
        else {
            panic!("the A3954 reports the limiter refresh rate");
        };
        assert_eq!(
            refresh_rate.localized_options,
            ["При каждом измерении", "Каждые 10 секунд", "Каждую минуту"]
        );
    }

    #[test]
    fn russian_locale_localizes_the_ack_only_action_choices() {
        openscl4_lib::i18n::init(&[LanguageIdentifier::from_str("ru").expect("a valid locale")]);
        let rows = catalog::action_rows(&a3955_state());
        let setting = rows
            .into_iter()
            .find_map(|(_, setting_id, setting)| {
                (setting_id == SettingId::ImmersiveExperience).then_some(setting)
            })
            .expect("the A3955 publishes its write-only immersive action");
        let Setting::ActionSelect { setting } = setting else {
            panic!("the immersive action is an ActionSelect");
        };
        assert_eq!(
            setting
                .options
                .iter()
                .map(AsRef::as_ref)
                .collect::<Vec<_>>(),
            ["Disabled", "GamingMode", "MovieMode"]
        );
        assert_eq!(
            setting.localized_options,
            ["Выключено", "Игровой режим", "Режим кино"],
            "the shared Fluent catalog localizes the action choices without a Kotlin table"
        );
    }
}

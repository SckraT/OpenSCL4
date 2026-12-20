//! The shared catalog's A3909 equalizer scale and its localized factory preset names.
//!
//! This is its own test binary because it selects the Russian locale in the
//! process-wide Fluent loader: the rest of the crate's tests run in other
//! processes and keep the default language.

#[cfg(test)]
mod tests {
    use i18n_embed::unic_langid::LanguageIdentifier;
    use openscl4_models::{DeviceState, ModelDriver};
    use openscl4_protocol::FrameDecoder;
    use openscq30_lib::client::catalog::{self, Readout};
    use openscq30_lib::client::equalizer::factory_preset_label;
    use openscq30_lib::settings::{Setting, SettingId, Value};

    fn a3909_state() -> DeviceState {
        let bytes = include_bytes!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../core/data/a3909-state.bin"
        ));
        let mut decoder = FrameDecoder::default();
        decoder.push(bytes);
        let frame = decoder
            .next_frame()
            .expect("the A3909 fixture frame decodes")
            .expect("a complete frame");
        ModelDriver::A3909
            .decode_state(&frame.body)
            .expect("the A3909 fixture is valid for its driver")
    }

    fn a3909_setting(state: &DeviceState, setting_id: SettingId) -> Setting {
        catalog::setting(state, &Readout::default(), setting_id)
            .expect("the A3909 catalog reports it")
    }

    #[test]
    fn a3909_publishes_whole_decibel_scale_values_and_localized_factory_preset_names() {
        let state = a3909_state();

        let Setting::Equalizer {
            setting,
            read_only,
            value,
        } = a3909_setting(&state, SettingId::VolumeAdjustments)
        else {
            panic!("volumeAdjustments is an equalizer");
        };
        assert_eq!(
            setting.band_hz.len(),
            8,
            "the A3909 exposes its eight visible bands"
        );
        assert_eq!(
            (setting.fraction_digits, setting.min, setting.max),
            (0, -12, 12),
            "the catalog publishes the whole-decibel -12..12 scale the core accepts"
        );
        assert!(!read_only);
        assert_eq!(
            value,
            vec![0; 8],
            "the flat captured custom curve stays whole decibels"
        );
        let equalizer = Setting::Equalizer {
            setting,
            read_only,
            value,
        };
        for valid in [
            [-12, 12, 0, 0, 0, 0, 0, 0],
            [4, 1, 2, 2, 4, 4, 4, 2],
            [0; 8],
        ] {
            assert!(
                catalog::value_is_valid(&equalizer, &Value::I16Vec(valid.to_vec())),
                "{valid:?} is a whole-decibel curve inside -12..12"
            );
        }
        for invalid in [
            // These were 3.1 dB and 13.4 dB under the former tenths scale. The
            // published scale is whole decibels, so the validator refuses them
            // before the command can reach the model's step check.
            [31, 0, 0, 0, 0, 0, 0, 0],
            [134, 0, 0, 0, 0, 0, 0, 0],
            [13, 0, 0, 0, 0, 0, 0, 0],
            [-13, 0, 0, 0, 0, 0, 0, 0],
        ] {
            assert!(
                !catalog::value_is_valid(&equalizer, &Value::I16Vec(invalid.to_vec())),
                "{invalid:?} is outside the whole-decibel -12..12 scale and must be rejected"
            );
        }
        assert!(!catalog::value_is_valid(
            &equalizer,
            &Value::I16Vec(vec![0; 7])
        ));

        let Setting::PresetEqualizerProfileSelect {
            equalizer: preset_equalizer,
            select,
            presets,
            ..
        } = a3909_setting(&state, SettingId::PresetEqualizerProfile)
        else {
            panic!("presetEqualizerProfile is a preset select");
        };
        assert_eq!(
            (
                preset_equalizer.fraction_digits,
                preset_equalizer.min,
                preset_equalizer.max
            ),
            (0, -12, 12),
            "the preset row shares the equalizer's whole-decibel scale"
        );
        assert_eq!(select.options.len(), 22);
        assert_eq!(presets.len(), 22);
        assert_eq!(
            presets[1],
            vec![4, 1, 2, 2, 4, 4, 4, 2],
            "the Acoustic preset is published in whole decibels, not tenths"
        );

        // Default language: the stable codes stay untouched while the displayed
        // labels come from the shared label table instead of repeating the ids.
        assert_eq!(select.options[0], "SoundcoreSignature");
        assert_eq!(select.localized_options[0], "Soundcore Signature");
        assert_eq!(select.options[2], "BassBooster");
        assert_eq!(select.localized_options[2], "Bass Booster");
        for (option, label) in select.options.iter().zip(&select.localized_options) {
            assert_eq!(
                factory_preset_label(option).as_deref(),
                Some(label.as_str()),
                "{option} has the shared localized label"
            );
        }

        openscq30_lib::i18n::init(&["ru"
            .parse::<LanguageIdentifier>()
            .expect("Russian is a valid language identifier")]);
        let Setting::PresetEqualizerProfileSelect {
            select, presets, ..
        } = a3909_setting(&state, SettingId::PresetEqualizerProfile)
        else {
            panic!("presetEqualizerProfile is still a preset select");
        };
        assert_eq!(
            select.options[0], "SoundcoreSignature",
            "the option code stays stable across languages"
        );
        assert_eq!(
            select.localized_options[0], "Фирменное звучание Soundcore",
            "the Russian preset label is shown instead of the raw id"
        );
        assert_eq!(select.localized_options[2], "Усиление басов");
        assert!(
            select
                .localized_options
                .iter()
                .all(|label| label != "SoundcoreSignature" && !label.contains('_')),
            "no displayed chip repeats the raw SoundcoreSignature id"
        );
        for (option, label) in select.options.iter().zip(&select.localized_options) {
            assert_eq!(
                factory_preset_label(option).as_deref(),
                Some(label.as_str()),
                "{option} keeps the Russian label the shared table returns"
            );
        }
        assert_eq!(presets.len(), 22);
    }
}

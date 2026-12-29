//! Validation of the typed values a modular client submits to the shared catalog.
//!
//! The catalog publishes the type, range and options of every setting; these
//! tests pin the checks a client applies before it translates the value into a
//! command, without building a device state.

#[cfg(test)]
mod tests {
    use std::borrow::Cow;

    use openscq30_lib::client::catalog::value_is_valid;
    use openscq30_lib::settings::{
        Equalizer, ModifiableSelectCommand, MultiSelectWithRemoveCommand, Range, Select, Setting,
        Value,
    };

    fn select(options: &[&'static str]) -> Select {
        Select {
            options: options
                .iter()
                .map(|option| Cow::Borrowed(*option))
                .collect(),
            localized_options: options.iter().map(|option| (*option).to_owned()).collect(),
        }
    }

    fn toggle(value: bool) -> Setting {
        Setting::Toggle { value }
    }

    fn range(start: i32, end: i32, step: i32, value: i32) -> Setting {
        Setting::I32Range {
            setting: Range {
                range: start..=end,
                step,
            },
            value,
        }
    }

    fn optional_select(value: Option<&'static str>) -> Setting {
        Setting::OptionalSelect {
            setting: select(&["First", "Second"]),
            value: value.map(Cow::Borrowed),
        }
    }

    fn preset_select(value: Option<&'static str>) -> Setting {
        Setting::PresetEqualizerProfileSelect {
            equalizer: Equalizer {
                band_hz: Cow::Owned(vec![100, 1_000]),
                fraction_digits: 1,
                min: -60,
                max: 60,
            },
            select: select(&["Bass", "Balanced"]),
            presets: vec![vec![10, -10], vec![0, 0]],
            value: value.map(Cow::Borrowed),
        }
    }

    fn equalizer(read_only: bool) -> Setting {
        Setting::Equalizer {
            setting: Equalizer {
                band_hz: Cow::Owned(vec![100, 1_000, 10_000]),
                fraction_digits: 1,
                min: -60,
                max: 60,
            },
            read_only,
            value: vec![0, 0, 0],
        }
    }

    fn string_vec(values: &[&'static str]) -> Value {
        Value::StringVec(values.iter().map(|value| Cow::Borrowed(*value)).collect())
    }

    #[test]
    fn a_toggle_accepts_only_a_boolean_and_false_is_a_value() {
        assert!(value_is_valid(&toggle(false), &Value::Bool(false)));
        assert!(value_is_valid(&toggle(true), &Value::Bool(true)));
        assert!(!value_is_valid(&toggle(false), &Value::I32(0)));
        assert!(!value_is_valid(
            &toggle(false),
            &Value::String("false".into())
        ));
    }

    #[test]
    fn a_range_checks_bounds_and_step_and_zero_is_a_value() {
        let setting = range(5, 25, 5, 10);
        assert!(!value_is_valid(&setting, &Value::I32(0)));
        assert!(value_is_valid(&setting, &Value::I32(5)));
        assert!(value_is_valid(&setting, &Value::I32(25)));
        assert!(!value_is_valid(&setting, &Value::I32(4)));
        assert!(!value_is_valid(&setting, &Value::I32(26)));
        assert!(!value_is_valid(&setting, &Value::I32(12)));
        assert!(!value_is_valid(&setting, &Value::Bool(false)));

        // Zero is a valid value of a range that contains it and stays distinct from `false`.
        let zero_range = range(0, 4, 1, 0);
        assert!(value_is_valid(&zero_range, &Value::I32(0)));
        assert!(!value_is_valid(&zero_range, &Value::Bool(false)));
    }

    #[test]
    fn a_select_accepts_only_one_of_the_reported_options() {
        let setting = Setting::Select {
            setting: select(&["Normal", "NoiseCanceling"]),
            value: Cow::Borrowed("Normal"),
        };
        assert!(value_is_valid(&setting, &Value::String("Normal".into())));
        assert!(value_is_valid(
            &setting,
            &Value::String("NoiseCanceling".into())
        ));
        assert!(!value_is_valid(&setting, &Value::String("Unknown".into())));
        assert!(!value_is_valid(&setting, &Value::String("normal".into())));
        assert!(!value_is_valid(&setting, &Value::OptionalString(None)));
    }

    #[test]
    fn an_optional_select_keeps_none_and_unknown_values_apart() {
        let setting = optional_select(None);
        assert!(value_is_valid(&setting, &Value::OptionalString(None)));
        assert!(value_is_valid(
            &setting,
            &Value::OptionalString(Some("Second".into()))
        ));
        // The legacy screen submits plain strings for optional selects.
        assert!(value_is_valid(&setting, &Value::String("Second".into())));
        assert!(!value_is_valid(
            &setting,
            &Value::OptionalString(Some("Unknown".into()))
        ));
        assert!(!value_is_valid(&setting, &Value::String("Unknown".into())));
        assert!(!value_is_valid(&setting, &Value::Bool(false)));
    }

    #[test]
    fn a_preset_select_uses_the_same_option_rule() {
        let setting = preset_select(Some("Bass"));
        assert!(value_is_valid(&setting, &Value::String("Balanced".into())));
        assert!(value_is_valid(
            &setting,
            &Value::OptionalString(Some("Bass".into()))
        ));
        assert!(!value_is_valid(&setting, &Value::String("Unknown".into())));
    }

    #[test]
    fn a_multi_select_validates_every_value() {
        let setting = Setting::MultiSelect {
            setting: select(&["Normal", "Transparency", "NoiseCanceling"]),
            values: vec![Cow::Borrowed("Normal")],
        };
        assert!(value_is_valid(
            &setting,
            &string_vec(&["Normal", "NoiseCanceling"])
        ));
        assert!(value_is_valid(&setting, &string_vec(&[])));
        assert!(!value_is_valid(
            &setting,
            &string_vec(&["Normal", "Unknown"])
        ));
        assert!(!value_is_valid(&setting, &Value::String("Normal".into())));
    }

    #[test]
    fn modifiable_and_removable_selects_accept_their_typed_commands() {
        let modifiable = Setting::ModifiableSelect {
            setting: select(&["One", "Two"]),
            value: None,
        };
        assert!(value_is_valid(&modifiable, &Value::String("One".into())));
        assert!(value_is_valid(
            &modifiable,
            &Value::ModifiableSelectCommand(ModifiableSelectCommand::Add("Three".into()))
        ));
        assert!(value_is_valid(
            &modifiable,
            &Value::ModifiableSelectCommand(ModifiableSelectCommand::Remove("One".into()))
        ));
        assert!(!value_is_valid(&modifiable, &Value::String("Three".into())));

        let with_remove = Setting::MultiSelectWithRemove {
            setting: select(&["One", "Two"]),
            values: vec![],
        };
        assert!(value_is_valid(&with_remove, &string_vec(&["One", "Two"])));
        assert!(value_is_valid(
            &with_remove,
            &Value::MultiSelectWithRemoveCommand(MultiSelectWithRemoveCommand::Remove(
                "One".into()
            ))
        ));
        // The CLI parser's plain option value is a `String` for this setting.
        assert!(value_is_valid(&with_remove, &Value::String("One".into())));
        assert!(!value_is_valid(
            &with_remove,
            &string_vec(&["One", "Three"])
        ));
    }

    #[test]
    fn an_equalizer_checks_the_band_count_and_every_gain_bound() {
        let setting = equalizer(false);
        assert!(value_is_valid(&setting, &Value::I16Vec(vec![-60, 0, 60])));
        assert!(!value_is_valid(&setting, &Value::I16Vec(vec![-61, 0, 60])));
        assert!(!value_is_valid(&setting, &Value::I16Vec(vec![-60, 0, 61])));
        assert!(!value_is_valid(&setting, &Value::I16Vec(vec![0, 0])));
        assert!(!value_is_valid(&setting, &Value::I16Vec(vec![0, 0, 0, 0])));
        assert!(!value_is_valid(&setting, &Value::String("0,0,0".into())));
        // The A3949 curve is visible read-only and accepts no value at all.
        assert!(!value_is_valid(
            &equalizer(true),
            &Value::I16Vec(vec![-60, 0, 60])
        ));
    }

    #[test]
    fn hue_import_time_information_and_action_have_distinct_value_rules() {
        assert!(value_is_valid(
            &Setting::HueColorPicker { hue: 120.0 },
            &Value::F32(300.0)
        ));
        assert!(!value_is_valid(
            &Setting::HueColorPicker { hue: 120.0 },
            &Value::I32(120)
        ));

        let import = Setting::ImportString {
            confirmation_message: None,
        };
        assert!(value_is_valid(&import, &Value::String("{}".into())));
        assert!(!value_is_valid(&import, &Value::Bool(false)));
        assert!(!value_is_valid(&import, &Value::OptionalString(None)));

        let time = Setting::TimeOfDay {
            minutes_after_midnight: 600,
        };
        assert!(value_is_valid(&time, &Value::I32(0)));
        assert!(value_is_valid(&time, &Value::I32(1439)));
        assert!(!value_is_valid(&time, &Value::I32(1440)));
        assert!(!value_is_valid(&time, &Value::I32(-1)));
        assert!(!value_is_valid(&time, &Value::Bool(false)));

        let information = Setting::Information {
            value: "04.29".into(),
            translated_value: "04.29".into(),
        };
        assert!(!value_is_valid(
            &information,
            &Value::String("04.29".into())
        ));
        assert!(!value_is_valid(&information, &Value::Bool(false)));

        assert!(value_is_valid(&Setting::Action, &Value::Bool(true)));
        assert!(value_is_valid(&Setting::Action, &Value::Bool(false)));
        assert!(!value_is_valid(&Setting::Action, &Value::I32(0)));
    }

    #[test]
    fn an_action_select_accepts_only_its_choices_and_has_no_selected_value() {
        let setting = Setting::ActionSelect {
            setting: select(&["Disabled", "GamingMode", "MovieMode"]),
        };
        for choice in ["Disabled", "GamingMode", "MovieMode"] {
            assert!(
                value_is_valid(&setting, &Value::String(choice.into())),
                "{choice} is an offered action"
            );
        }
        for invalid in [
            Value::String("Adaptive".into()),
            Value::String(String::new().into()),
            Value::OptionalString(Some("GamingMode".into())),
            Value::OptionalString(None),
            Value::Bool(false),
            Value::Bool(true),
            Value::I32(0),
            Value::I32(1),
        ] {
            assert!(
                !value_is_valid(&setting, &invalid),
                "an action choice is a plain option name, not {invalid:?}"
            );
        }
        assert!(
            !value_is_valid(
                &Setting::ActionSelect {
                    setting: select(&[]),
                },
                &Value::String("Disabled".into())
            ),
            "an action with no reported choices accepts nothing"
        );
        assert!(
            matches!(
                setting.mode(),
                openscq30_lib::settings::SettingMode::WriteOnly
            ),
            "an action select has no readable current value"
        );
        assert_eq!(
            Value::from(setting),
            Value::OptionalString(None),
            "the placeholder for an unreadable action is absence, never an option"
        );
    }
}

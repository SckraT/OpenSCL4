//! Localized labels for the option codes the shared setting catalog publishes.
//!
//! The catalog keeps stable option codes and an English display label in
//! `localized_options` as the fallback contract. When the library locale is
//! not English, the display label is resolved from the library's Fluent
//! catalog here, so every client of the shared catalog shows the same words
//! without copying a translation table into Kotlin or another client.

use crate::client::equalizer::factory_preset_label;
use crate::i18n::{LANGUAGE_LOADER, fl};
use crate::settings::{Setting, SettingId, Value, localize_value};

use super::alarms::localized_alarm_repeat;
use super::{
    A3116_AUTO_POWER_OFF_DURATIONS, A3116_AUTO_POWER_OFF_LABELS, EASY_CHAT_WAIT_LABELS,
    EASY_CHAT_WAIT_OPTIONS, FIVE_TO_SIXTY_MINUTES, FIVE_TO_SIXTY_MINUTES_LABELS,
    HALF_HOUR_INCREMENTS, HALF_HOUR_INCREMENTS_LABELS, LIMIT_HIGH_VOLUME_REFRESH_LABELS,
    LIMIT_HIGH_VOLUME_REFRESH_OPTIONS, TEN_TO_SIXTY_MINUTES, TEN_TO_SIXTY_MINUTES_LABELS,
    displayed_option,
};

/// Formats a catalog value in the current locale, even when the catalog was captured in another language.
/// Values without a known translation keep the original catalog's formatting.
pub fn localize_catalog_value(id: SettingId, setting: Setting) -> String {
    if let Setting::Information {
        value,
        translated_value,
    } = setting
    {
        return current_information_label(id, &value).unwrap_or(translated_value);
    }

    if let Setting::MultiSelect { values, .. } = &setting
        && let Some(label) = localized_alarm_repeat(id, values)
    {
        return label;
    }

    let value = match &setting {
        Setting::PresetEqualizerProfileSelect {
            select,
            value: Some(value),
            ..
        } if select.options.contains(value) => {
            return factory_preset_label(value).unwrap_or_else(|| value.to_string());
        }
        Setting::Select { setting, value }
        | Setting::OptionalSelect {
            setting,
            value: Some(value),
        } => {
            if setting.options.contains(value)
                && let Some(label) = current_option_label(id, value)
            {
                return label;
            }
            Value::String(value.clone())
        }
        Setting::ModifiableSelect { value, .. } => Value::OptionalString(value.clone()),
        Setting::OptionalSelect { value: None, .. } | Setting::ActionSelect { .. } => {
            Value::OptionalString(None)
        }
        _ => return localize_value(None, &setting.into()),
    };
    localize_value(Some(&setting), &value)
}

fn current_option_label(id: SettingId, code: &str) -> Option<String> {
    let special_label = match (id, code) {
        (SettingId::CaseLanguage, "English") => return Some(fl!("case-language-english")),
        (SettingId::CaseLanguage, "Japanese") => return Some(fl!("case-language-japanese")),
        (SettingId::CaseLanguage, "Chinese") => return Some(fl!("case-language-chinese")),
        (SettingId::SpatialAudioMode, "Podcast") => return Some(fl!("podcast")),
        (_, "Lights") => return Some(fl!("lights")),
        (SettingId::EasyChatWaitTime, _) => {
            table_label(code, &EASY_CHAT_WAIT_OPTIONS, &EASY_CHAT_WAIT_LABELS)
        }
        (SettingId::LimitHighVolumeRefreshRate, _) => table_label(
            code,
            &LIMIT_HIGH_VOLUME_REFRESH_OPTIONS,
            &LIMIT_HIGH_VOLUME_REFRESH_LABELS,
        ),
        (SettingId::AutoPowerOff, "disabled") => Some("Disabled"),
        (SettingId::AutoPowerOff, _) => [
            (
                &A3116_AUTO_POWER_OFF_DURATIONS,
                &A3116_AUTO_POWER_OFF_LABELS,
            ),
            (&FIVE_TO_SIXTY_MINUTES, &FIVE_TO_SIXTY_MINUTES_LABELS),
            (&TEN_TO_SIXTY_MINUTES, &TEN_TO_SIXTY_MINUTES_LABELS),
            (&HALF_HOUR_INCREMENTS, &HALF_HOUR_INCREMENTS_LABELS),
        ]
        .into_iter()
        .find_map(|(codes, labels)| table_label(code, codes, labels)),
        _ => None,
    };
    let label = match special_label {
        Some(label) => label,
        None => displayed_option(code),
    };
    (label != code || message_key(label).is_some()).then(|| localized_option_label(label))
}

fn table_label<'a>(code: &str, codes: &[&str], labels: &[&'a str]) -> Option<&'a str> {
    codes
        .iter()
        .zip(labels)
        .find_map(|(&option, &label)| (option == code).then_some(label))
}

pub(super) fn wind_detection_label(detected: bool) -> String {
    if detected { fl!("yes") } else { fl!("no") }
}

fn current_information_label(id: SettingId, value: &str) -> Option<String> {
    use SettingId as Id;

    Some(match (id, value) {
        (Id::WindNoiseDetected, value) => wind_detection_label(value.parse().ok()?),
        (Id::SinglePress, "AmbientSoundMode") => fl!("ambient-sound-mode"),
        (Id::AdaptiveNoiseCanceling, "Weak" | "Moderate" | "Strong") => {
            localized_option_label(value)
        }
        (Id::AdaptiveNoiseCanceling, "LowNoise") => fl!("low-noise"),
        (Id::AdaptiveNoiseCanceling, "MediumNoise") => fl!("medium-noise"),
        (Id::AdaptiveNoiseCanceling, "HighNoise") => fl!("high-noise"),
        (Id::IsCharging | Id::IsChargingLeft | Id::IsChargingRight, "Charging") => fl!("charging"),
        (Id::IsCharging | Id::IsChargingLeft | Id::IsChargingRight, "NotCharging") => {
            fl!("not-charging")
        }
        (Id::TwsStatus, "Connected") => fl!("connected"),
        (Id::TwsStatus, "Disconnected") => fl!("disconnected"),
        (Id::HostDevice, "Left") => fl!("left"),
        (Id::HostDevice, "Right") => fl!("right"),
        _ => return None,
    })
}

fn is_english() -> bool {
    let languages = LANGUAGE_LOADER.current_languages();
    languages.is_empty() || languages.iter().all(|language| language.language == "en")
}

fn message_key(label: &str) -> Option<&'static str> {
    Some(match label {
        // Button actions and call buttons.
        "VolumeUp" | "Volume up" => "volume-up",
        "VolumeDown" | "Volume down" => "volume-down",
        "PreviousSong" | "Previous song" => "previous-song",
        "NextSong" | "Next song" => "next-song",
        "AmbientSoundMode" | "Ambient sound mode" => "ambient-sound-mode",
        "VoiceAssistant" | "Voice assistant" => "voice-assistant",
        "PlayPause" | "Play/pause" => "play-pause",
        "BassUp" | "Bass up" => "bass-up",
        "BassOff" | "Bass off" => "bass-off",
        "NoiseCanceling" | "Noise canceling" => "noise-canceling",
        "GamingMode" | "Gaming mode" => "gaming-mode",
        "ChangeMode" | "Change mode" => "change-mode",
        "DeclineCall" | "Decline call" => "decline-call",
        "AnswerCall" | "Answer call" => "answer-call",
        // Sound modes, sub-modes and scenes.
        "Normal" => "normal",
        "Transparency" => "transparency",
        "Custom" => "custom",
        "Adaptive" => "adaptive",
        "Manual" => "manual",
        "Transportation" => "transportation",
        "Transport" => "transport",
        "Outdoor" => "outdoor",
        "Indoor" => "indoor",
        "TalkMode" | "Talk Mode" => "talk-mode",
        "MultiScene" | "Multi-Scene" => "multi-scene",
        "FullyTransparent" | "Fully Transparent" => "fully-transparent",
        "VocalMode" | "Vocal Mode" => "vocal-mode",
        "Weak" => "weak",
        "Moderate" => "moderate",
        "Strong" => "strong",
        "AirplaneMode" | "Airplane Mode" => "airplane-mode",
        "ManualUpdate" | "Manual Update" => "manual-update",
        "AutomaticUpdate" | "Automatic Update" => "automatic-update",
        "Plane" => "plane",
        "Train" => "train",
        "Bus" => "bus",
        "Car" => "car",
        // Spatial audio.
        "Music" => "music",
        "Movie" => "movie",
        "Gaming" => "gaming",
        "MovieMode" | "Movie mode" => "movie-mode",
        "Fixed" => "fixed",
        "HeadTracking" | "Head tracking" => "head-tracking",
        // Lights.
        "LightOn" | "Steady light" => "light-on",
        "Breathing" => "breathing",
        "Flash" => "flash",
        "MusicFollows" | "Follows the music" => "music-follows",
        // Sleep audio and local playback.
        "Local" | "Stored on the earbuds" => "local",
        "KeepAudio" | "Keep playing" => "keep-audio",
        "PauseAudio" | "Pause the audio" => "pause-audio",
        "PlayLocalAudio" | "Play the audio stored on the earbuds" => "play-local-audio",
        // Alarm repeat days and wake-up tunes.
        "Sunday" => "sunday",
        "Monday" => "monday",
        "Tuesday" => "tuesday",
        "Wednesday" => "wednesday",
        "Thursday" => "thursday",
        "Friday" => "friday",
        "Saturday" => "saturday",
        "Nature" => "nature",
        "Glow" => "glow",
        "Rhythm" => "rhythm",
        "Bloom" => "bloom",
        "Disabled" => "disabled",
        "Enabled" => "enabled",
        // High-volume limiter refresh labels share no protocol code.
        "Every reading" => "every-reading",
        "Every 10 seconds" => "every-10-seconds",
        "Every minute" => "every-minute",
        _ => return None,
    })
}

/// Returns the localized display label for one option label in the current
/// library language. English keeps the catalog's display contract unchanged;
/// an unknown or untranslated label stays as published.
pub(super) fn localized_option_label(label: &str) -> String {
    if is_english() {
        return label.to_owned();
    }
    if let Some(minutes) = label
        .strip_suffix(" minutes")
        .and_then(|value| value.parse::<i64>().ok())
    {
        return fl!("x-minutes", minutes = minutes).replace(['\u{2068}', '\u{2069}'], "");
    }
    if let Some(seconds) = label
        .strip_suffix(" seconds")
        .and_then(|value| value.parse::<i64>().ok())
    {
        return fl!("x-seconds", seconds = seconds).replace(['\u{2068}', '\u{2069}'], "");
    }
    message_key(label).map_or_else(|| label.to_owned(), |key| LANGUAGE_LOADER.get(key))
}

#[cfg(test)]
mod tests {
    use crate::client::catalog::localize_catalog_value;
    use crate::settings::{Select, Setting, SettingId};

    #[test]
    fn current_catalog_labels_distinguish_the_same_code_for_different_settings() {
        let cases = [
            (SettingId::EasyChatWaitTime, "10 seconds"),
            (SettingId::LimitHighVolumeRefreshRate, "Every 10 seconds"),
        ];
        for (id, label) in cases {
            let setting = Setting::Select {
                setting: Select {
                    options: vec!["10s".into()],
                    localized_options: vec!["Saved label".to_owned()],
                },
                value: "10s".into(),
            };
            assert_eq!(localize_catalog_value(id, setting), label);
        }
    }
}

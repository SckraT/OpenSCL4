//! Localized labels for the option codes the shared setting catalog publishes.
//!
//! The catalog keeps stable option codes and an English display label in
//! `localized_options` as the fallback contract. When the library locale is
//! not English, the display label is resolved from the library's Fluent
//! catalog here, so every client of the shared catalog shows the same words
//! without copying a translation table into Kotlin or another client.

use crate::i18n::{LANGUAGE_LOADER, fl};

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

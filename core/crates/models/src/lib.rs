//! Model drivers for the device pilot.

#![forbid(unsafe_code)]

use openscl4_protocol::ChecksumKind;

mod a3004;
mod a3005;
mod a3027;
mod a3028;
mod a3031;
mod a3033;
mod a3035;
mod a3040;
mod a3062;
mod a3116;
mod a3909;
mod a3926;
mod a3930;
mod a3931;
mod a3933;
mod a3936;
mod a3944;
mod a3944_family;
mod a3945;
mod a3947;
mod a3948;
mod a3949;
mod a3951;
mod a3952;
mod a3953;
mod a3954_constants;
mod a3955;
mod a3957;
mod a3959;
mod a3968;
mod capabilities;
mod commands;
mod d1202;
pub mod d1301;
mod decode_helpers;
mod device_state;
mod device_state_sound;
mod drc;
mod driver;
mod driver_features;
mod dual;
mod dual_connections;
mod dual_with_peers;
mod equalizer_button_values;
mod equalizer_with_drc;
mod family_button_values;
mod hear_id;
mod model_error;
mod presets;
pub mod registry;
mod separate_identity;
mod settings_values;
mod sound_values;
mod value_types;

/// The legacy `custom_preset_id` of the modules whose equalizer state carries a user-defined curve.
///
/// The legacy registrations prefix a user-defined curve with one marker, `0xfefe`, in front of the ten band gains.
/// The A3116 is the only registration with its own marker ([`A3116_CUSTOM_PRESET_ID`]). The desktop page, the CLI
/// setting contract and the A3909 driver read this one value instead of each spelling the literal.
pub const LEGACY_CUSTOM_PRESET_ID: u16 = 0xfefe;

pub use a3004::{A3004_EQUALIZER_BANDS, A3004_EQUALIZER_PRESET, A3004_SOUND_MODE_FIELDS};
pub use a3005::{
    A3005_AUTO_POWER_OFF, A3005_DUAL_CONNECTIONS, A3005_EQUALIZER_BANDS, A3005_EQUALIZER_PRESET,
};
pub use a3027::A3027_WEARING_DETECTION;
pub use a3028::{
    A3028_AUTO_POWER_OFF, A3028_EQUALIZER_BANDS, A3028_EQUALIZER_COMMAND, A3028_EQUALIZER_PRESET,
    A3028_SOUND_MODE_FIELDS, AUTO_POWER_OFF_DURATION_COUNT,
};
pub use a3031::{
    A3031_AUTO_POWER_OFF, A3031_BUTTONS, A3031_EQUALIZER_CHANNEL_1, A3031_EQUALIZER_CHANNEL_2,
    A3031_EQUALIZER_PRESET, A3031_HOST_DEVICE, A3031_SIDE_TONE, A3031_SOUND_MODE_FIELDS,
    A3031_TOUCH_TONE, A3031_TWS_CONNECTED, A3031_TWS_STATUS,
};
pub use a3033::{A3033_EQUALIZER_BANDS, A3033_EQUALIZER_PRESET, A3033_WEARING_DETECTION};
pub use a3035::{
    A3035_AUTO_PLAY_PAUSE, A3035_AUTO_POWER_OFF, A3035_BATTERY_ALERT, A3035_BUTTON_CONFIGURATION,
    A3035_DUAL_CONNECTIONS, A3035_EQUALIZER_BANDS, A3035_EQUALIZER_PRESET, A3035_LDAC,
    A3035_LIMIT_HIGH_VOLUME, A3035_SOUND_MODE_CYCLE, A3035_SOUND_MODE_FIELDS, A3035_VOICE_PROMPT,
};
pub use a3040::{
    A3040_AUTO_POWER_OFF, A3040_BUTTON_CONFIGURATION, A3040_DUAL_CONNECTIONS,
    A3040_EQUALIZER_BANDS, A3040_EQUALIZER_PRESET, A3040_LDAC, A3040_LIMIT_HIGH_VOLUME,
    A3040_LOW_BATTERY_PROMPT, A3040_SOUND_MODE_CYCLE, A3040_SOUND_MODE_FIELDS, A3040_VOICE_PROMPT,
};
pub use a3062::{
    A3062_AUTO_POWER_OFF, A3062_BUTTON_CONFIGURATION, A3062_DOLBY_AUDIO, A3062_DUAL_CONNECTIONS,
    A3062_EQUALIZER_BANDS, A3062_EQUALIZER_PRESET, A3062_LDAC, A3062_LIMIT_HIGH_VOLUME,
    A3062_LOW_BATTERY_PROMPT, A3062_SIDE_TONE, A3062_SOUND_MODE_CYCLE, A3062_SOUND_MODE_FIELDS,
    A3062_VOICE_PROMPT, PARSED_LENGTH, button_configuration_write,
    limit_high_volume_refresh_rate_write, limit_high_volume_write, sound_mode_cycle_write,
};
pub use a3116::{
    A3116_AUTO_POWER_OFF_COMMAND, A3116_AUTO_POWER_OFF_FIELD, A3116_EQUALIZER_BANDS,
    A3116_EQUALIZER_BANDS_COMMAND, A3116_EQUALIZER_PRESET, A3116_EQUALIZER_PRESET_COMMAND,
    A3116_POWER_OFF_COMMAND, A3116_VOICE_PROMPT_COMMAND, A3116_VOICE_PROMPT_READ_COMMAND,
    A3116_VOLUME_COMMAND, A3116_VOLUME_FIELD, CUSTOM_PRESET_ID as A3116_CUSTOM_PRESET_ID,
    PRESETS as A3116_PRESETS, VOLUME_MAX,
};
pub use a3909::{A3909_EQUALIZER_COMMAND, preset_setting as a3909_preset_setting};
pub use a3931::{
    AUTO_POWER_OFF as A3931_AUTO_POWER_OFF, BUTTON_CONFIGURATION as A3931_BUTTON_CONFIGURATION,
    EQUALIZER_BAND_COUNT as A3931_EQUALIZER_BAND_COUNT,
    EQUALIZER_CHANNEL_1 as A3931_EQUALIZER_CHANNEL_1,
    EQUALIZER_CHANNEL_2 as A3931_EQUALIZER_CHANNEL_2, EQUALIZER_COMMAND as A3931_EQUALIZER_COMMAND,
    EQUALIZER_PRESET as A3931_EQUALIZER_PRESET, SOUND_MODE_FIELDS as A3931_SOUND_MODE_FIELDS,
    STATE_LENGTH as A3931_STATE_LENGTH, TOUCH_TONE as A3931_TOUCH_TONE,
};
pub use a3933::{
    AMBIENT_SOUND_MODE_CYCLE as A3933_AMBIENT_SOUND_MODE_CYCLE,
    BUTTON_CONFIGURATION as A3933_BUTTON_CONFIGURATION,
    CASE_BATTERY_LEVEL as A3933_CASE_BATTERY_LEVEL,
    EQUALIZER_BAND_COUNT as A3933_EQUALIZER_BAND_COUNT,
    EQUALIZER_CHANNEL_1 as A3933_EQUALIZER_CHANNEL_1,
    EQUALIZER_CHANNEL_2 as A3933_EQUALIZER_CHANNEL_2, EQUALIZER_COMMAND as A3933_EQUALIZER_COMMAND,
    EQUALIZER_PRESET as A3933_EQUALIZER_PRESET, FIRMWARE as A3933_FIRMWARE,
    GAMING_MODE as A3933_GAMING_MODE, SERIAL as A3933_SERIAL,
    SOUND_MODE_FIELDS as A3933_SOUND_MODE_FIELDS, STATE_LENGTH as A3933_STATE_LENGTH,
    STATE_LENGTH_WITHOUT_EXTRA_FIELDS as A3933_STATE_LENGTH_WITHOUT_EXTRA_FIELDS,
    TOUCH_TONE as A3933_TOUCH_TONE, WEARING_DETECTION as A3933_WEARING_DETECTION,
};
pub use a3936::{
    A3936_AMBIENT_SOUND_MODE_CYCLE, A3936_AUTO_POWER_OFF, A3936_BUTTONS, A3936_CASE_BATTERY,
    A3936_DUAL_CONNECTIONS, A3936_GAMING_MODE, A3936_LDAC, A3936_SOUND_MODE_FIELDS,
    A3936_TOUCH_TONE,
};
pub use a3944::{
    A3944_BUTTON_COUNT, A3944_BUTTONS, A3944_EQUALIZER_BANDS, A3944_EQUALIZER_PRESET,
    A3944_TOUCH_TONE,
};
pub use a3945::{
    A3945_BUTTONS, A3945_EQUALIZER_LEFT_BANDS, A3945_EQUALIZER_PRESET, A3945_EQUALIZER_RIGHT_BANDS,
    A3945_GAMING_MODE, A3945_TOUCH_TONE, A3945_WEARING_DETECTION,
};
pub use a3947::{
    A3947_AUTO_PLAY_PAUSE, A3947_AUTO_POWER_OFF, A3947_BUTTONS, A3947_EQUALIZER_BANDS,
    A3947_EQUALIZER_PRESET, A3947_GAMING_MODE, A3947_GAMING_MODE_COMMAND, A3947_LIMIT_HIGH_VOLUME,
    A3947_LOW_BATTERY_PROMPT, A3947_SOUND_LEAK_COMPENSATION, A3947_SOUND_LEAK_COMPENSATION_COMMAND,
    A3947_SOUND_MODE_FIELDS, A3947_SURROUND_SOUND, A3947_TOUCH_LOCK, A3947_TOUCH_LOCK_COMMAND,
    A3947_TOUCH_TONE, A3947_WEARING_TONE,
};
pub use a3948::{A3948_BUTTONS, A3948_EQUALIZER_BANDS, A3948_EQUALIZER_PRESET, A3948_TOUCH_TONE};
pub use a3949::{
    A3949_EQUALIZER_BANDS, A3949_EQUALIZER_PRESET, A3949_EQUALIZER_WRITE_BANDS,
    A3949_EQUALIZER_WRITE_DRC, A3949_EQUALIZER_WRITE_PRESET, A3949_GAMING_MODE, A3949_TOUCH_TONE,
    BUTTON_COMMAND as A3949_BUTTON_COMMAND, BUTTONS as A3949_BUTTONS,
    DISABLED_ACTION as A3949_DISABLED_ACTION, EQUALIZER_COMMAND as A3949_EQUALIZER_COMMAND,
    PRESETS as A3949_PRESETS, RESET_BUTTONS_COMMAND as A3949_RESET_BUTTONS_COMMAND,
    TOUCH_TONE_COMMAND as A3949_TOUCH_TONE_COMMAND,
};
pub use a3951::{
    A3951SoundModes, AMBIENT_NOISE_CANCELING_MODES as A3951_AMBIENT_NOISE_CANCELING_MODES,
    AMBIENT_TRANSPARENCY_MODES as A3951_AMBIENT_TRANSPARENCY_MODES,
    NOISE_CANCELING_MODES as A3951_NOISE_CANCELING_MODES, SIDE_TONE as A3951_SIDE_TONE,
    TOUCH_TONE as A3951_TOUCH_TONE, TRANSPARENCY_MODES as A3951_TRANSPARENCY_MODES,
    WEARING_DETECTION as A3951_WEARING_DETECTION,
};
pub use a3952::{
    A3952_AGE_RANGE, A3952_AMBIENT_SOUND_MODE_CYCLE, A3952_AUTO_POWER_OFF, A3952_BUTTONS,
    A3952_CASE_BATTERY, A3952_LDAC, A3952_SOUND_MODE_FIELDS, A3952_TOUCH_TONE,
    A3952_WEARING_DETECTION, A3952_WEARING_TONE,
};
pub use a3953::{
    A3953_AMBIENT_SOUND_MODE_CYCLE, A3953_AMBIENT_SOUND_PROMPT, A3953_AUTO_POWER_OFF,
    A3953_DUAL_CONNECTIONS, A3953_EQUALIZER_BANDS, A3953_EQUALIZER_PRESET,
    A3953_EQUALIZER_RIGHT_BANDS, A3953_LDAC, A3953_LOW_BATTERY_PROMPT, A3953_PRESS_SENSITIVITY,
    A3953_SOUND_MODE_FIELDS, A3953_SPATIAL_AUDIO, A3953_WEARING_DETECTION, A3953_WEARING_TONE,
    SPATIAL_AUDIO_COMMAND,
};
pub use a3954_constants::{
    A3954_AIR_PRESSURE, A3954_AMBIENT_SOUND_MODE_CYCLE, A3954_AUTO_POWER_OFF, A3954_BUTTON_ACTIONS,
    A3954_BUTTON_COUNT, A3954_BUTTONS, A3954_BUTTONS_MAIN, A3954_BUTTONS_SLIDE,
    A3954_CASE_FEATURES, A3954_CASE_LANGUAGE, A3954_DUAL_CONNECTIONS, A3954_EASY_CHAT_ENABLED,
    A3954_EASY_CHAT_WAIT_TIME, A3954_EQUALIZER_BANDS, A3954_EQUALIZER_BANDS_SECOND,
    A3954_EQUALIZER_PRESET, A3954_EQUALIZER_WRITE_BANDS, A3954_EQUALIZER_WRITE_HEAR_ID_ENABLED,
    A3954_EQUALIZER_WRITE_PRESET, A3954_HEAR_ID_ENABLED, A3954_LDAC, A3954_LIMIT_HIGH_VOLUME,
    A3954_LOW_BATTERY_PROMPT, A3954_SLIDE_DOWN_ACTIONS, A3954_SLIDE_UP_ACTIONS,
    A3954_SOUND_LEAK_COMPENSATION, A3954_SOUND_MODE, A3954_SPATIAL_AUDIO, A3954_WEARING_DETECTION,
    CASE_FEATURES_COMMAND, CASE_LANGUAGE_COMMAND, EASY_CHAT_COMMAND,
    SOUND_LEAK_COMPENSATION_COMMAND,
};

use a3954_constants::{
    A3954_BATTERY_SCALE, A3954_CASE_BATTERY, A3954_CASE_BATTERY_SCALE, A3954_CASE_FIRMWARE,
    A3954_EQUALIZER_WRITE_LENGTH, A3954_HEAR_ID_CUSTOM, A3954_HEAR_ID_GENRE, A3954_HEAR_ID_TIME,
    A3954_HEAR_ID_TYPE, A3954_HEAR_ID_TYPE_CUSTOM, A3954_HEAR_ID_VOLUME, A3954_STATE_LENGTH,
    A3954_TWS_CONNECTED,
};

pub use a3955::{
    A3955_AMBIENT_SOUND_MODE_CYCLE, A3955_ANC_PERSONALIZED_TO_EAR_CANAL, A3955_AUTO_POWER_OFF,
    A3955_BUTTONS, A3955_DUAL_CONNECTIONS, A3955_EQUALIZER_BANDS, A3955_EQUALIZER_PRESET,
    A3955_LIMIT_HIGH_VOLUME, A3955_LOW_BATTERY_PROMPT, A3955_SOUND_MODE_FIELDS, A3955_TOUCH_TONE,
    IMMERSIVE_EXPERIENCE_COMMAND,
};
pub use a3957::{
    A3957_AMBIENT_SOUND_MODE_CYCLE, A3957_AUTO_POWER_OFF, A3957_DUAL_CONNECTIONS,
    A3957_EQUALIZER_BANDS, A3957_EQUALIZER_PRESET, A3957_EQUALIZER_RIGHT_BANDS, A3957_GAMING_MODE,
    A3957_LDAC, A3957_LIMIT_HIGH_VOLUME, A3957_LOW_BATTERY_PROMPT, A3957_SOUND_LEAK_COMPENSATION,
    A3957_SOUND_MODE_FIELDS, A3957_TOUCH_TONE, A3957_WEARING_DETECTION, A3957_WEARING_TONE,
};
pub use a3959::{
    A3959_AMBIENT_SOUND_MODE_CYCLE, A3959_AUTO_POWER_OFF, A3959_BUTTONS, A3959_DUAL_CONNECTIONS,
    A3959_EQUALIZER_BANDS, A3959_EQUALIZER_PRESET, A3959_GAMING_MODE, A3959_LOW_BATTERY_PROMPT,
    A3959_SOUND_MODE_FIELDS, A3959_SURROUND_SOUND, A3959_TOUCH_TONE, A3959MultiScene,
    A3959NoiseCancelingMode, A3959SoundModeSetting, A3959SoundModes,
};
pub use a3968::{
    A3968_AMBIENT_SOUND_MODE_CYCLE, A3968_AUTO_POWER_OFF, A3968_BUTTONS, A3968_CASE_BATTERY,
    A3968_DUAL_CONNECTIONS, A3968_SOUND_MODE_FIELDS, A3968_SURROUND_SOUND, A3968_TOUCH_TONE,
};

pub use capabilities::Capabilities;
pub use commands::{
    A3062_LOW_BATTERY_PROMPT_COMMAND, A3957_GAMING_MODE_COMMAND,
    A3957_SOUND_LEAK_COMPENSATION_COMMAND, AMBIENT_SOUND_PROMPT_COMMAND,
    ANC_PERSONALIZED_TO_EAR_CANAL_COMMAND, AUTO_PLAY_PAUSE_COMMAND, AUTO_POWER_OFF_COMMAND,
    BATTERY_PROMPT_COMMAND, BUTTON_COMMAND, BUTTON_CONFIGURATION_COMMAND, BUTTON_COUNT,
    BUTTON_ENABLED_COMMAND, BUTTON_RESET_COMMAND, BUTTONS_ENABLED_COMMAND,
    COLORFUL_LIGHTS_AUTO_OFF_COMMAND, COLORFUL_LIGHTS_BRIGHTNESS_COMMAND,
    COLORFUL_LIGHTS_COLOR_COMMAND, COLORFUL_LIGHTS_ENABLED_COMMAND, COLORFUL_LIGHTS_MODE_COMMAND,
    DISABLED_ACTION, DOLBY_AUDIO_COMMAND, DUAL_CONNECTIONS_COMMAND,
    DUAL_CONNECTIONS_CONNECT_COMMAND, DUAL_CONNECTIONS_DISCONNECT_COMMAND,
    DUAL_CONNECTIONS_FORGET_COMMAND, DUAL_CONNECTIONS_PEERS_COMMAND, EQUALIZER_COMMAND,
    EQUALIZER_WITH_DRC_COMMAND, EQUALIZER_WITHOUT_HEAR_ID_COMMAND, GAMING_MODE_COMMAND,
    IDENTITY_COMMAND, LDAC_COMMAND, LDAC_STATE_COMMAND, LIMIT_HIGH_VOLUME_COMMAND,
    LIMIT_HIGH_VOLUME_REFRESH_RATE_COMMAND, LOW_BATTERY_PROMPT_COMMAND, PRESS_SENSITIVITY_COMMAND,
    SIDE_TONE_COMMAND, SOUND_MODE_COMMAND, SOUND_MODE_CYCLE_COMMAND, STATE_COMMAND,
    SURROUND_SOUND_COMMAND, TOUCH_TONE_COMMAND, VOICE_PROMPT_COMMAND, VOICE_PROMPT_FLAG_COMMAND,
    VOLUME_BALANCE_COMMAND, WEARING_DETECTION_COMMAND, WEARING_TONE_COMMAND,
};

use commands::{
    A3909_BUTTON_ACTIONS, COMMON_BUTTON_ACTIONS, COMMON_BUTTON_ACTIONS_WITHOUT_SOUND_MODES,
    D1202_SINGLE_BUTTON_ACTIONS,
};
pub use d1202::{
    AUTO_POWER_OFF as D1202_AUTO_POWER_OFF, BUTTON_ORDER as D1202_BUTTONS,
    BUTTONS as D1202_BUTTONS_OFFSETS, D1202_SERVICE_ID, D1202C_SERVICE_ID,
    DUAL_CONNECTIONS as D1202_DUAL_CONNECTIONS, EQUALIZER_BANDS as D1202_EQUALIZER_BANDS,
    EQUALIZER_COMMAND as D1202_EQUALIZER_COMMAND, EQUALIZER_PRESET as D1202_EQUALIZER_PRESET,
    EQUALIZER_RIGHT_BANDS as D1202_EQUALIZER_RIGHT_BANDS, LDAC as D1202_LDAC,
    LIMIT_HIGH_VOLUME as D1202_LIMIT_HIGH_VOLUME, LOW_BATTERY_PROMPT as D1202_LOW_BATTERY_PROMPT,
    MODEL_NUMBER as D1202_MODEL_NUMBER, SOUND_MODE_FIELDS as D1202_SOUND_MODE_FIELDS,
    SPATIAL_AUDIO as D1202_SPATIAL_AUDIO, STATE_LENGTH as D1202_STATE_LENGTH,
    TOUCH_TONE as D1202_TOUCH_TONE,
};
pub use d1301::{
    Alarm, AlarmRepeat, AlarmWakeUpTune, AutoStopTimer, AutoStopTimerSetting, ListeningMode,
    PostSleepAudio, SleepAudio, SleepControlWrite,
};
use decode_helpers::{
    RedactedSerial, a3953_buttons, a3954_auto_power_off, a3954_buttons, a3954_equalizer_channels,
    a3954_equalizer_write_body, a3954_limit_high_volume, a3954_spatial_audio,
    a3954_spatial_audio_disable_body, a3954_spatial_audio_enable_command,
    a3954_state_serial_is_recognized, a3957_buttons, battery_charging, battery_percent,
    decode_extended_sound_modes, host_device, optional_bool,
};
pub use device_state::DeviceState;
use device_state::{apply_drc, band_byte, band_gain};
pub use driver::ModelDriver;
pub use dual_connections::{
    DualConnectionsPage, DualConnectionsPeer, DualConnectionsPeers, PeerCommandBody, PeerId,
    SourceControlIdentity, decode_dual_connections_page, source_control_identities,
};
pub use dual_with_peers::{
    A3330_CALL_BUTTON_ACTIONS, ButtonEntry, ButtonLayout, CALL_BUTTON_CONFIGURATION_COMMAND,
    ColorfulLightsOffsets, PairedLayout, button_entries, button_table_action_supported,
    call_button_entries, call_button_table_action_supported, call_button_table_entry_supported,
    layout as paired_layout,
};
pub use equalizer_button_values::{
    Button, ButtonConfiguration, ButtonExpectation, ButtonStatus, ButtonWrite, EQUALIZER_BANDS,
    EQUALIZER_MAX_GAIN, EQUALIZER_MIN_GAIN, EqualizerRightChannel, EqualizerSetting, Gesture,
    StereoEqualizer,
};
pub use family_button_values::{
    AmbientSoundModeCycleState, AmbientSoundModeCycleWrite, ButtonWriteFrame, DualButton,
    DualButtonConfiguration, DualButtonStatus, DualButtonWrite, FAMILY_BUTTON_COUNT, FamilyButton,
    FamilyButtonConfiguration, FamilyButtonExpectation, FamilyButtonStatus, FamilyButtonWrite,
};
use hear_id::{hear_id_block, mapped_hear_id_type};
pub use model_error::ModelError;
pub use presets::{FactoryPreset, LEGACY_PRESET_NAMES, factory_presets};
pub use separate_identity::{
    A3909_BUTTONS, A3926_BUTTONS, A3930_A3951_BUTTONS, AGE_RANGE, BATTERY, CUSTOM_HEAR_ID,
    EQUALIZER_BAND_COUNT, EQUALIZER_BANDS as SEPARATE_IDENTITY_EQUALIZER_BANDS, EQUALIZER_PRESET,
    GENDER, HEAR_ID_CUSTOM, HEAR_ID_GENRE, HEAR_ID_TIME, HEAR_ID_TYPE, HEAR_ID_VOLUME,
    IDENTITY_LENGTH, SOUND_MODES, TWS_STATUS, decode_identity_firmware, decode_ldac_state,
};
pub use settings_values::{
    AmbientSoundModeCycle, AutoPowerOff, AutoPowerOffSetting, AutoPowerOffWrite, ButtonAction,
    DoublePressConfiguration, FirmwareVersion, LimitHighVolume, SettingsSnapshot,
    VolumeLimitRefreshRate,
};
use settings_values::{
    ambient_sound_mode_controls, ambient_sound_mode_write_body, auto_power_off_fields,
    canonical_band_bytes, clamp_custom_noise_canceling, decode_flag, drc_band_bytes,
    limit_high_volume_fields,
};
pub use sound_values::{
    AmbientNoiseCancelingMode, BatteryLevels, ExtendedSoundModeSetting, ExtendedSoundModes,
    ExtendedSubmodeControls, ImmersiveExperience, MultiSceneNoiseCanceling, NoiseCancelingMode,
    SoundMode, SoundModeSetting, SoundModeWrite, SpatialAudioCommand, SpatialAudioMode,
    SpatialAudioMusicMode, SpatialAudioState, SpatialAudioWrite, TransparencyMode,
    TransportationMode,
};
use value_types::{A3954SoundModeControls, PairedButtonTable, SoundModeControls, button_index};
pub use value_types::{
    AirPressure, BUTTON_GESTURES, CaseFeatures, CaseLanguage, ColorfulLights, ColorfulLightsMode,
    ColorfulLightsSetting, ColorfulLightsWrite, EasyChat, EasyChatSetting, EasyChatWaitTime,
    EqualizerWrite, HostDevice, IdentityFirmware, ManagedSoundModeField, ManagedSoundModeWrite,
    PairedButtonConfiguration, PairedButtonExpectation, PairedButtonStatus, PairedButtonWrite,
    PairedState, RgbColor, TwsStatus, VolumeBalanceWrite,
};

/// One wire request: the command and the body to transmit.
pub type WireRequest = ([u8; 2], Vec<u8>);

/// The wire requests of one model write, in transmission order.
pub type WireRequests = Vec<WireRequest>;

#[cfg(test)]
mod tests {
    use super::*;

    use crate::decode_helpers::a3954_button_actions;

    #[test]
    fn identifies_a3954_with_either_known_identity_layout() {
        for body in [
            b"04.2904.29A3954DEMO0000000".as_slice(),
            b"04.3004.303954TEST0000000002.58".as_slice(),
        ] {
            assert_eq!(ModelDriver::identify(body), Ok(ModelDriver::A3954));
        }
    }

    #[test]
    fn rejects_unknown_models_and_partial_identities() {
        assert_eq!(
            ModelDriver::identify(b"04.3004.303988TEST0000000002.58"),
            Err(ModelError::UnknownModel),
        );
        assert_eq!(
            ModelDriver::identify(b"04.3004.303954TEST0000000002.5"),
            Err(ModelError::InvalidIdentity),
        );
    }

    #[test]
    fn registry_selects_the_a3062_driver_from_a_numeric_prefix() {
        let driver =
            ModelDriver::identify(b"04.3904.393062TEST00000000").expect("registered A3062 prefix");
        assert_eq!(driver, ModelDriver::A3062);
        assert!(!driver.capabilities().positioned_sound_mode_write);
        assert!(driver.capabilities().ambient_sound_mode_write);
        assert!(driver.capabilities().equalizer_write);
        assert_eq!(registry::by_code("A3062"), Some(driver));
    }

    #[test]
    fn registry_selects_the_liberty_drivers_from_their_states() {
        for (driver, fixture) in [
            (
                ModelDriver::A3953,
                include_bytes!("../../../data/a3953-pilot-state.bin").as_slice(),
            ),
            (
                ModelDriver::A3957,
                include_bytes!("../../../data/a3957-pilot-state.bin").as_slice(),
            ),
        ] {
            let body = &fixture[9..fixture.len() - 1];
            assert_eq!(registry::identify_state(body), Ok(driver));
            assert_eq!(registry::by_code(driver.code()), Some(driver));
            assert!(!driver.capabilities().positioned_sound_mode_write);
        }
        assert!(ModelDriver::A3953.capabilities().spatial_audio_write);
        assert!(
            ModelDriver::A3953
                .capabilities()
                .spatial_audio_content_write
        );
        assert!(ModelDriver::A3953.capabilities().press_sensitivity_write);
        assert!(ModelDriver::A3957.capabilities().gaming_mode_write);
        assert!(!ModelDriver::A3957.capabilities().spatial_audio_write);
        assert!(
            !ModelDriver::A3957
                .capabilities()
                .spatial_audio_content_write
        );
    }

    #[test]
    fn confirmed_layout_requires_the_measured_body_length() {
        for (driver, fixture) in [
            (
                ModelDriver::A3062,
                include_bytes!("../../../data/a3062-pilot-state.bin").as_slice(),
            ),
            (
                ModelDriver::A3949,
                include_bytes!("../../../data/a3949-pilot-state.bin").as_slice(),
            ),
            (
                ModelDriver::A3947,
                include_bytes!("../../../data/a3947-pilot-state.bin").as_slice(),
            ),
            (
                ModelDriver::A3953,
                include_bytes!("../../../data/a3953-pilot-state.bin").as_slice(),
            ),
            (
                ModelDriver::A3957,
                include_bytes!("../../../data/a3957-pilot-state.bin").as_slice(),
            ),
            (
                ModelDriver::A3954,
                include_bytes!("../../../data/a3954-pilot-state.bin").as_slice(),
            ),
            (
                ModelDriver::A3955,
                include_bytes!("../../../data/a3955-pilot-state.bin").as_slice(),
            ),
        ] {
            let body = &fixture[9..fixture.len() - 1];
            assert!(
                driver.decode_confirmed_state(body).is_some(),
                "measured {} state",
                driver.code()
            );
            let mut extra = body.to_vec();
            extra.push(0);
            assert!(
                driver.decode_confirmed_state(&extra).is_none(),
                "trailing byte for {}",
                driver.code()
            );
        }
    }

    #[test]
    fn liberty_confirmation_requires_the_model_serial() {
        for (driver, fixture, other) in [
            (
                ModelDriver::A3953,
                include_bytes!("../../../data/a3953-pilot-state.bin").as_slice(),
                b"3957TEST00000000".as_slice(),
            ),
            (
                ModelDriver::A3957,
                include_bytes!("../../../data/a3957-pilot-state.bin").as_slice(),
                b"3953TEST00000000".as_slice(),
            ),
        ] {
            let body = &fixture[9..fixture.len() - 1];
            assert!(driver.decode_confirmed_state(body).is_some());
            let mut contradictory = body.to_vec();
            contradictory[16..32].copy_from_slice(other);
            assert!(
                driver.decode_confirmed_state(&contradictory).is_none(),
                "a contradictory serial must not admit writes for {}",
                driver.code()
            );
            assert!(
                driver.decode_state(&contradictory).is_err(),
                "the model decoder rejects another model's serial"
            );
        }
    }

    #[test]
    fn drc_compensation_matches_the_legacy_measurements() {
        // Explicit results from the legacy `VolumeAdjustments::apply_drc` tests.
        for (gains, expected) in [
            (
                [-60, 60, 23, 120, 22, -120, -4, 16, 0, 0],
                [-11, 14, -8, 16, 3, -18, 6, 1, 0, -120],
            ),
            (
                [120, 120, 120, 120, 120, 120, 120, 120, 0, 0],
                [10, 6, 7, 7, 7, 7, 7, 13, 0, -120],
            ),
            (
                [-120, -120, -120, -120, -120, -120, -120, -120, 0, 0],
                [-10, -6, -7, -7, -7, -7, -7, -13, 0, -120],
            ),
        ] {
            let bytes = drc_band_bytes(gains);
            let decoded: [i16; EQUALIZER_BANDS] = bytes.map(EqualizerSetting::band_gain);
            assert_eq!(decoded, expected);
        }
    }

    #[test]
    fn confirmed_a3954_state_requires_recognized_serial_evidence() {
        let fixture = include_bytes!("../../../data/a3954-pilot-state.bin");
        let body = &fixture[9..fixture.len() - 1];
        assert!(ModelDriver::A3954.decode_confirmed_state(body).is_some());

        let mut contradictory = body.to_vec();
        contradictory[16..32].copy_from_slice(b"3949TEST00000000");
        assert!(
            ModelDriver::A3954
                .decode_confirmed_state(&contradictory)
                .is_none(),
            "a contradictory serial must not admit writes"
        );
        assert!(
            ModelDriver::A3954.decode_state(&contradictory).is_ok(),
            "the tolerant decoder still reads the layout"
        );

        contradictory[16..32].copy_from_slice(b"3954TEST00000000");
        assert!(
            ModelDriver::A3954
                .decode_confirmed_state(&contradictory)
                .is_some()
        );

        contradictory[16..32].copy_from_slice(&[b'0'; 16]);
        assert!(
            ModelDriver::A3954
                .decode_confirmed_state(&contradictory)
                .is_some()
        );
    }

    /// The single-frame view of one spatial-audio request.
    ///
    /// Production resolves a request to the frames a model needs; the model
    /// tests check the one-frame encodings, so this helper refuses a request
    /// that needs more than one frame.
    impl FamilyButtonExpectation {
        fn connected(self) -> bool {
            self.tws_connected
        }

        fn action(self) -> Option<u8> {
            self.action
        }
    }

    impl DeviceState {
        fn spatial_audio_write(
            self,
            write: SpatialAudioWrite,
            raw_state: &[u8],
        ) -> Result<SpatialAudioCommand, ModelError> {
            let mut commands = self.spatial_audio_commands(write, raw_state)?;
            if commands.len() == 1 {
                Ok(commands.remove(0))
            } else {
                Err(ModelError::InvalidSpatialAudioWrite)
            }
        }

        fn spatial_audio_enable_with_tracking(
            self,
            tracking: SpatialAudioMusicMode,
        ) -> Result<SpatialAudioCommand, ModelError> {
            let current = self
                .spatial_audio
                .ok_or(ModelError::InvalidSpatialAudioWrite)?;
            let mut commands = self.spatial_audio_commands(
                SpatialAudioWrite {
                    enabled: true,
                    mode: None,
                    music_mode: Some(tracking),
                },
                &[],
            )?;
            debug_assert_eq!(commands.len(), 1);
            let command = commands.remove(0);
            debug_assert_eq!(command.expected().music_mode, Some(tracking));
            debug_assert!(command.expected().enabled);
            let _ = current;
            Ok(command)
        }

        fn spatial_audio_tracking_write(
            self,
            tracking: SpatialAudioMusicMode,
            raw_state: &[u8],
        ) -> Result<SpatialAudioCommand, ModelError> {
            let current = self
                .spatial_audio
                .ok_or(ModelError::InvalidSpatialAudioWrite)?;
            let mut commands = self.spatial_audio_commands(
                SpatialAudioWrite {
                    enabled: current.enabled,
                    mode: None,
                    music_mode: Some(tracking),
                },
                raw_state,
            )?;
            if commands.len() == 1 {
                Ok(commands.remove(0))
            } else {
                Err(ModelError::InvalidSpatialAudioWrite)
            }
        }

        fn equalizer_write_expected(
            self,
            setting: EqualizerSetting,
        ) -> Result<StereoEqualizer, ModelError> {
            if !self.equalizer_write_available() {
                return Err(ModelError::InvalidEqualizerWrite);
            }
            let [left, right] = self.model.equalizer_expected_channels(setting);
            Ok(StereoEqualizer { left, right })
        }

        fn family_button_action(self, expected: FamilyButtonExpectation) -> Option<u8> {
            let status = self.family_buttons?.status(expected.button)?;
            Some(status.action(expected.tws_connected))
        }
    }

    /// The state body of a complete inbound fixture frame.
    fn fixture_body(fixture: &[u8]) -> &[u8] {
        &fixture[9..fixture.len() - 1]
    }

    /// The enable step of a spatial-audio transition.
    fn spatial_audio_enable_step(
        state: DeviceState,
        tracking: SpatialAudioMusicMode,
    ) -> Result<SpatialAudioCommand, ModelError> {
        state
            .spatial_audio_commands(
                SpatialAudioWrite {
                    enabled: true,
                    mode: None,
                    music_mode: Some(tracking),
                },
                &[],
            )
            .map(|mut commands| commands.pop().expect("one resolved frame"))
    }

    /// The frames a tracking change resolves to.
    fn spatial_audio_tracking_commands(
        state: DeviceState,
        tracking: SpatialAudioMusicMode,
        raw: &[u8],
    ) -> Result<Vec<SpatialAudioCommand>, ModelError> {
        let current = state
            .spatial_audio
            .ok_or(ModelError::InvalidSpatialAudioWrite)?;
        state.spatial_audio_commands(
            SpatialAudioWrite {
                enabled: current.enabled,
                mode: None,
                music_mode: Some(tracking),
            },
            raw,
        )
    }

    /// The action half a state reports for one button write.
    fn observed_button_action(state: DeviceState, expected: FamilyButtonExpectation) -> Option<u8> {
        let status = state.family_buttons?.status(expected.button)?;
        Some(status.action(expected.tws_connected))
    }

    #[test]
    fn reads_the_measured_a3954_capture() {
        let state = ModelDriver::A3954
            .decode_state(fixture_body(include_bytes!(
                "../../../data/a3954-pilot-state.bin"
            )))
            .expect("captured A3954 state");
        assert_eq!(state.tws_connected, Some(true));
        assert_eq!(state.battery.left, Some(96));
        assert_eq!(state.battery.right, Some(98));
        assert_eq!(state.battery.case, Some(100));
        assert_eq!(
            state.firmware_left.map(|version| version.to_string()),
            Some("04.29".to_owned())
        );
        assert_eq!(
            state.firmware_right.map(|version| version.to_string()),
            Some("04.29".to_owned())
        );
        assert_eq!(
            state.firmware_case.map(|version| version.to_string()),
            Some("01.58".to_owned())
        );
        assert_eq!(state.sound_mode, Some(SoundMode::NoiseCanceling));
        assert_eq!(
            state.equalizer,
            Some(EqualizerSetting {
                preset_id: 0xfefe,
                volume_adjustments: [18, 8, 0, 0, 0, 0, 0, 0, 0, 0],
            })
        );
        // The measured capture reports only the first channel; the write
        // duplicates the curve, and the read-back of a write must carry both.
        assert_eq!(state.equalizer_left, state.equalizer);
        assert_eq!(state.equalizer_right, None);
        assert_eq!(
            state.auto_power_off,
            Some(AutoPowerOff {
                enabled: true,
                duration: 2,
            })
        );
        assert_eq!(
            state.case_features,
            Some(CaseFeatures {
                atmospheric: false,
                remote_camera: false,
                find_device: true,
                case_spatial_audio: false,
            })
        );
        assert_eq!(
            state.spatial_audio,
            Some(SpatialAudioState {
                enabled: false,
                mode: SpatialAudioMode::Music,
                music_mode: Some(SpatialAudioMusicMode::Fixed),
            })
        );
        assert_eq!(state.sound_leak_compensation, Some(false));
        assert_eq!(state.case_language, Some(CaseLanguage::English));
    }

    #[test]
    fn reads_the_legacy_a3954_reference_state() {
        let state = ModelDriver::A3954
            .decode_state(fixture_body(include_bytes!(
                "../../../data/a3954-legacy-state.bin"
            )))
            .expect("legacy reference state");
        assert_eq!(state.battery.left, Some(99));
        assert_eq!(state.battery.right, Some(100));
        assert_eq!(state.battery.case, Some(100));
        assert_eq!(state.sound_mode, Some(SoundMode::Normal));
        assert_eq!(
            state.equalizer,
            Some(EqualizerSetting {
                preset_id: 0xfefe,
                volume_adjustments: [0; 10],
            })
        );
        assert_eq!(state.equalizer_left, state.equalizer);
        assert_eq!(state.equalizer_right, None);
        assert!(state.equalizer_write_available());
        assert_eq!(
            state.auto_power_off,
            Some(AutoPowerOff {
                enabled: true,
                duration: 0,
            })
        );
        assert_eq!(state.case_features, Some(CaseFeatures::default()));
        assert_eq!(state.sound_leak_compensation, Some(false));
        assert_eq!(state.case_language, Some(CaseLanguage::English));
    }

    #[test]
    fn a3954_equalizer_write_matches_the_legacy_reference_frame() {
        let body = fixture_body(include_bytes!("../../../data/a3954-legacy-state.bin"));
        let curve = EqualizerSetting {
            preset_id: 0xfefe,
            volume_adjustments: [60, 0, 0, 0, 0, 0, 0, -60, 0, 0],
        };
        let write = ModelDriver::A3954
            .equalizer_write_body(curve, body)
            .expect("legacy equalizer write");
        let expected: [u8; 114] = [
            0xfe, 0xfe, 0x00, 0x00, 0xb4, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x3c, 0x78, 0x78,
            0xb4, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x3c, 0x78, 0x78, 0x00, 0x00, 0x00, 0x91,
            0x93, 0x8b, 0x8d, 0x7a, 0x6f, 0x69, 0x64, 0x3c, 0x3c, 0x91, 0x93, 0x8b, 0x8d, 0x7a,
            0x6f, 0x69, 0x64, 0x3c, 0x3c, 0x00, 0x00, 0x00, 0x00, 0x01, 0x91, 0x93, 0x8b, 0x82,
            0x7a, 0x85, 0x85, 0x72, 0x3c, 0x3c, 0x91, 0x93, 0x8b, 0x82, 0x7a, 0x85, 0x85, 0x72,
            0x3c, 0x3c, 0xb4, 0x00, 0x78, 0x00, 0x78, 0x00, 0x78, 0x00, 0x78, 0x00, 0x78, 0x00,
            0x78, 0x00, 0x3c, 0x00, 0x78, 0x00, 0x78, 0x00, 0xb4, 0x00, 0x78, 0x00, 0x78, 0x00,
            0x78, 0x00, 0x78, 0x00, 0x78, 0x00, 0x78, 0x00, 0x3c, 0x00, 0x78, 0x00, 0x78, 0x00,
            0x00, 0x00,
        ];
        assert_eq!(write, expected);
    }

    #[test]
    fn a3954_equalizer_requires_both_earbuds() {
        let mut body = fixture_body(include_bytes!("../../../data/a3954-pilot-state.bin")).to_vec();
        body[1] = 0;
        let state = ModelDriver::A3954
            .decode_state(&body)
            .expect("one-earbud state");
        assert_eq!(state.tws_connected, Some(false));
        assert_eq!(state.equalizer, None);
        assert_eq!(state.equalizer_left, None);
        assert_eq!(state.equalizer_right, None);
        assert!(!state.equalizer_write_available());
        assert_eq!(
            state.equalizer_write_expected(EqualizerSetting {
                preset_id: 0xfefe,
                volume_adjustments: [0; 10],
            }),
            Err(ModelError::InvalidEqualizerWrite)
        );
        assert_eq!(
            ModelDriver::A3954.equalizer_write_body(
                EqualizerSetting {
                    preset_id: 0xfefe,
                    volume_adjustments: [0; 10],
                },
                &body,
            ),
            Err(ModelError::InvalidEqualizerWrite)
        );
    }

    #[test]
    fn a3954_equalizer_write_expects_the_measured_channel() {
        let body = fixture_body(include_bytes!("../../../data/a3954-legacy-state.bin"));
        let state = ModelDriver::A3954
            .decode_state(body)
            .expect("legacy reference state");
        let curve = EqualizerSetting {
            preset_id: 0xfefe,
            volume_adjustments: [60, 0, 0, 0, 0, 0, 0, -60, 0, 0],
        };
        assert_eq!(
            state.equalizer_write_expected(curve),
            Ok(StereoEqualizer {
                left: Some(curve),
                right: None,
            })
        );
    }

    #[test]
    fn a3954_read_back_must_not_contradict_its_optional_second_channel() {
        let curve = EqualizerSetting {
            preset_id: 0xfefe,
            volume_adjustments: [60, 0, 0, 0, 0, 0, 0, -60, 0, 0],
        };
        let band_bytes = [0xb4, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x3c, 0x78, 0x78];
        let mut body = fixture_body(include_bytes!("../../../data/a3954-pilot-state.bin")).to_vec();
        body[44..46].copy_from_slice(&curve.preset_id.to_le_bytes());
        body[46..56].copy_from_slice(&band_bytes);
        let expected = ModelDriver::A3954.equalizer_expected_channels(curve);
        let measured = ModelDriver::A3954
            .decode_state(&body)
            .expect("measured first channel");
        assert_eq!(measured.equalizer_left, Some(curve));
        assert_eq!(measured.equalizer_right, None);
        assert!(measured.equalizer_matches(expected));

        // A second channel that is really present must agree with the request.
        let mut contradictory = body.clone();
        contradictory[56..66].copy_from_slice(&[0x78; 10]);
        let contradictory = ModelDriver::A3954
            .decode_state(&contradictory)
            .expect("state with a present second channel");
        assert_eq!(contradictory.equalizer_left, Some(curve));
        assert_eq!(
            contradictory.equalizer_right,
            Some(EqualizerSetting {
                preset_id: 0xfefe,
                volume_adjustments: [0; 10],
            })
        );
        assert!(
            !contradictory.equalizer_matches(expected),
            "a contradictory second channel must not confirm the write"
        );

        // A stale first channel is never confirmed, with or without a second one.
        let mut stale = body.clone();
        stale[46..56].copy_from_slice(&[0x3c; 10]);
        let stale = ModelDriver::A3954
            .decode_state(&stale)
            .expect("state with a stale first channel");
        assert!(!stale.equalizer_matches(expected));

        let mut stale_with_second = body.clone();
        stale_with_second[46..56].copy_from_slice(&[0x3c; 10]);
        stale_with_second[56..66].copy_from_slice(&band_bytes);
        let stale_with_second = ModelDriver::A3954
            .decode_state(&stale_with_second)
            .expect("state with a stale first and present second channel");
        assert_eq!(stale_with_second.equalizer_right, Some(curve));
        assert!(!stale_with_second.equalizer_matches(expected));
    }

    #[test]
    fn every_writable_model_uses_one_equalizer_channel_contract() {
        use crate::{EqualizerRightChannel, registry::DRIVERS};
        let curve = EqualizerSetting {
            preset_id: 0xfefe,
            volume_adjustments: [60, 0, 0, 0, 0, 0, 0, -60, 0, 0],
        };
        let stale = EqualizerSetting {
            preset_id: 0xfefe,
            volume_adjustments: [0; 10],
        };
        // `equalizer_is_stereo` is the legacy list that selects the preset
        // mismatch shape; it is not derived from the right-channel category,
        // because such a derivation would change behavior for A3031, A3936,
        // A3952, A3968, D1202 and other Required families. Pin it per model and
        // require every stereo model to report a second channel.
        for model in DRIVERS {
            let expected_stereo = matches!(
                model,
                ModelDriver::A3031
                    | ModelDriver::A3947
                    | ModelDriver::A3953
                    | ModelDriver::A3954
                    | ModelDriver::A3955
                    | ModelDriver::A3957
            );
            assert_eq!(
                model.equalizer_is_stereo(),
                expected_stereo,
                "equalizer_is_stereo must keep its legacy set for {model:?}"
            );
            if model.equalizer_is_stereo() {
                assert!(
                    matches!(
                        model.equalizer_right_channel(),
                        EqualizerRightChannel::Required | EqualizerRightChannel::Optional
                    ),
                    "a stereo-reporting model decodes a second channel: {model:?}"
                );
            }
            let expected_state = model.equalizer_expected_state(curve);
            let expected = model.equalizer_expected_channels(curve);
            if !model.capabilities().equalizer_write {
                assert_eq!(
                    model.equalizer_right_channel(),
                    EqualizerRightChannel::NotReported,
                    "{model:?}"
                );
                assert_eq!(expected, [None, None], "{model:?}");
                assert!(!DeviceState::empty(model).equalizer_matches(expected));
                continue;
            }
            assert_eq!(expected_state.left, Some(curve), "{model:?}");
            assert_eq!(expected[0], Some(curve), "{model:?}");

            // Matching channels confirm; a stale first channel or a present
            // contradictory second channel never does.
            let mut both_requested = DeviceState::empty(model);
            both_requested.equalizer_left = Some(curve);
            both_requested.equalizer_right = Some(curve);
            assert!(
                both_requested.equalizer_matches(expected),
                "requested channels confirm {model:?}"
            );
            let mut stale_left = DeviceState::empty(model);
            stale_left.equalizer_left = Some(stale);
            assert!(
                !stale_left.equalizer_matches(expected),
                "stale left never confirms {model:?}"
            );
            let mut stale_with_requested_right = DeviceState::empty(model);
            stale_with_requested_right.equalizer_left = Some(stale);
            stale_with_requested_right.equalizer_right = Some(curve);
            assert!(
                !stale_with_requested_right.equalizer_matches(expected),
                "stale left with requested right never confirms {model:?}"
            );
            let mut requested_left_contradictory_right = DeviceState::empty(model);
            requested_left_contradictory_right.equalizer_left = Some(curve);
            requested_left_contradictory_right.equalizer_right = Some(stale);
            assert!(
                !requested_left_contradictory_right.equalizer_matches(expected),
                "a present contradictory right never confirms {model:?}"
            );

            match model.equalizer_right_channel() {
                EqualizerRightChannel::Required => {
                    assert_eq!(expected_state.right, Some(curve), "{model:?}");
                    assert_eq!(expected[1], Some(curve), "{model:?}");
                    let mut absent_right = DeviceState::empty(model);
                    absent_right.equalizer_left = Some(curve);
                    assert!(
                        !absent_right.equalizer_matches(expected),
                        "a missing required right channel never confirms {model:?}"
                    );
                    assert!(
                        !absent_right.reports_equalizer_channels(expected_state),
                        "a missing required right channel is not admitted for {model:?}"
                    );
                }
                EqualizerRightChannel::Optional
                | EqualizerRightChannel::Derived
                | EqualizerRightChannel::NotReported => {
                    assert_eq!(expected_state.right, None, "{model:?}");
                    assert_eq!(expected[1], None, "{model:?}");
                    let mut absent_right = DeviceState::empty(model);
                    absent_right.equalizer_left = Some(curve);
                    assert!(
                        absent_right.equalizer_matches(expected),
                        "an absent optional right channel confirms {model:?}"
                    );
                    assert!(
                        absent_right.reports_equalizer_channels(expected_state),
                        "an absent optional right channel is admitted for {model:?}"
                    );
                }
            }
        }
    }

    #[test]
    fn a3954_writes_use_the_legacy_wire_formats() {
        let body = fixture_body(include_bytes!("../../../data/a3954-legacy-state.bin"));
        let state = ModelDriver::A3954
            .decode_state(body)
            .expect("legacy reference state");
        assert_eq!(
            state
                .case_features_write(CaseFeatures {
                    case_spatial_audio: true,
                    ..CaseFeatures::default()
                })
                .expect("case feature write"),
            [0x00, 0x00, 0x01, 0x00]
        );
        assert_eq!(
            state
                .spatial_audio_write(
                    SpatialAudioWrite {
                        enabled: true,
                        mode: Some(SpatialAudioMode::Music),
                        music_mode: None,
                    },
                    body,
                )
                .expect("spatial audio enable"),
            SpatialAudioCommand {
                command: SPATIAL_AUDIO_COMMAND,
                body: vec![0x01, 0x01, 0x00],
                expected: SpatialAudioState {
                    enabled: true,
                    mode: SpatialAudioMode::Music,
                    music_mode: Some(SpatialAudioMusicMode::Fixed),
                },
            }
        );
        assert_eq!(
            state
                .sound_leak_compensation_write(true)
                .expect("sound leak compensation write"),
            [0x01]
        );
        assert_eq!(
            state
                .case_language_write(CaseLanguage::Chinese)
                .expect("case language write"),
            [0x02]
        );
        let enabled = state
            .auto_power_off_write(AutoPowerOffSetting::Enabled(3))
            .expect("auto power off write");
        assert_eq!(enabled.body(), [0x01, 0x03]);
        assert_eq!(
            enabled.expected(),
            AutoPowerOff {
                enabled: true,
                duration: 3,
            }
        );
        let disabled = state
            .auto_power_off_write(AutoPowerOffSetting::Disabled)
            .expect("auto power off disable");
        assert_eq!(disabled.body(), [0x00, 0x00]);
        assert_eq!(
            disabled.expected(),
            AutoPowerOff {
                enabled: false,
                duration: 0,
            }
        );
    }

    #[test]
    fn a3954_disabling_spatial_audio_resends_the_hear_id_and_both_curves() {
        let body = fixture_body(include_bytes!("../../../data/a3954-legacy-state.bin"));
        let state = ModelDriver::A3954
            .decode_state(body)
            .expect("legacy reference state");
        let write = state
            .spatial_audio_write(
                SpatialAudioWrite {
                    enabled: false,
                    mode: Some(SpatialAudioMode::Music),
                    music_mode: None,
                },
                body,
            )
            .expect("legacy spatial audio disable");
        assert_eq!(write.command, EQUALIZER_COMMAND);
        assert_eq!(
            write.expected,
            SpatialAudioState {
                enabled: false,
                mode: SpatialAudioMode::Music,
                music_mode: Some(SpatialAudioMusicMode::Fixed),
            }
        );
        // Independent re-derivation of the legacy `set_equalizer_configuration`
        // call in `handle_spatial_audio`: the state's preset and genre, both
        // measured channel curves (an absent channel stays `FF`), the hear-id
        // block with its enable flag, and the effective curve of the enabled
        // hear id interleaved with zeroes.
        let expected: [u8; 114] = [
            0xfe, 0xfe, 0x00, 0x00, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78,
            0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x00, 0x00, 0x01, 0x91,
            0x93, 0x8b, 0x8d, 0x7a, 0x6f, 0x69, 0x64, 0x3c, 0x3c, 0x91, 0x93, 0x8b, 0x8d, 0x7a,
            0x6f, 0x69, 0x64, 0x3c, 0x3c, 0x00, 0x00, 0x00, 0x00, 0x01, 0x91, 0x93, 0x8b, 0x82,
            0x7a, 0x85, 0x85, 0x72, 0x3c, 0x3c, 0x91, 0x93, 0x8b, 0x82, 0x7a, 0x85, 0x85, 0x72,
            0x3c, 0x3c, 0x91, 0x00, 0x93, 0x00, 0x8b, 0x00, 0x82, 0x00, 0x7a, 0x00, 0x85, 0x00,
            0x85, 0x00, 0x72, 0x00, 0x3c, 0x00, 0x3c, 0x00, 0x91, 0x00, 0x93, 0x00, 0x8b, 0x00,
            0x82, 0x00, 0x7a, 0x00, 0x85, 0x00, 0x85, 0x00, 0x72, 0x00, 0x3c, 0x00, 0x3c, 0x00,
            0x00, 0x00,
        ];
        assert_eq!(write.body, expected);
    }

    #[test]
    fn a3954_disabling_spatial_audio_keeps_hear_id_and_different_curves() {
        let reference = fixture_body(include_bytes!("../../../data/a3954-legacy-state.bin"));
        let mut body = reference.to_vec();
        let left = [0xb4, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x3c, 0x78, 0x78];
        let right = [0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0xb4];
        body[A3954_EQUALIZER_BANDS].copy_from_slice(&left);
        body[A3954_EQUALIZER_BANDS_SECOND].copy_from_slice(&right);
        // Hear id enabled with its custom curve: the legacy resend keeps the
        // flag and both curves and makes the custom curve effective.
        assert_eq!(body[A3954_HEAR_ID_ENABLED], 1);
        assert_eq!(body[92], 1);
        let state = ModelDriver::A3954
            .decode_state(&body)
            .expect("hear-id-enabled state");
        let write = state
            .spatial_audio_write(
                SpatialAudioWrite {
                    enabled: false,
                    mode: Some(SpatialAudioMode::Music),
                    music_mode: None,
                },
                &body,
            )
            .expect("legacy spatial audio disable");
        assert_eq!(write.body.len(), 114);
        // The write's 26-byte prefix carries the preset, the genre, both
        // channel curves and two unknown bytes; the hear-id block then follows
        // as flag, volume, time, type and custom curve before the effective
        // curve interleaved with zeroes.
        assert_eq!(&write.body[4..14], &left);
        assert_eq!(&write.body[14..24], &right);
        assert_eq!(
            write.body[A3954_EQUALIZER_WRITE_HEAR_ID_ENABLED],
            body[A3954_HEAR_ID_ENABLED]
        );
        assert_eq!(&write.body[27..47], &body[A3954_HEAR_ID_VOLUME]);
        assert_eq!(&write.body[47..51], &body[A3954_HEAR_ID_TIME]);
        assert_eq!(write.body[51], body[A3954_HEAR_ID_TYPE]);
        assert_eq!(&write.body[52..72], &body[A3954_HEAR_ID_CUSTOM]);
        // The effective curve is the enabled custom hear-id curve, not one of
        // the two equalizer channels.
        let mut active = Vec::new();
        for byte in &body[A3954_HEAR_ID_CUSTOM] {
            active.push(*byte);
            active.push(0);
        }
        assert_eq!(&write.body[72..112], active.as_slice());
        assert_eq!(&write.body[112..], &[0, 0]);
        // The common equalizer writer resets the hear-id flag and copies one
        // curve to both channels, so it cannot produce this frame.
        assert_ne!(
            write.body,
            ModelDriver::A3954
                .equalizer_write_body(state.equalizer.expect("first curve"), &body)
                .expect("common equalizer writer")
        );
    }

    #[test]
    fn a3954_spatial_audio_disable_cannot_encode_a_mode_change() {
        let body = fixture_body(include_bytes!("../../../data/a3954-legacy-state.bin"));
        let state = ModelDriver::A3954
            .decode_state(body)
            .expect("legacy reference state");
        // The disable path resends the equalizer, which carries no spatial
        // mode; the session applies a requested mode with the enable command
        // before disabling.
        assert_eq!(
            state.spatial_audio_write(
                SpatialAudioWrite {
                    enabled: false,
                    mode: Some(SpatialAudioMode::Gaming),
                    music_mode: None,
                },
                body,
            ),
            Err(ModelError::InvalidSpatialAudioWrite)
        );
    }

    #[test]
    fn a3954_legacy_reference_fixture_masks_both_serials() {
        let body = fixture_body(include_bytes!("../../../data/a3954-legacy-state.bin"));
        // `core/data/README.md` documents the masking: the device serial is
        // sixteen ASCII zeroes and the case serial is six zero bytes.
        assert_eq!(&body[16..32], &[b'0'; 16]);
        assert_eq!(&body[38..44], &[0u8; 6]);
        assert_eq!(
            ModelDriver::A3954
                .decode_confirmed_state(body)
                .map(|state| state.model),
            Some(ModelDriver::A3954)
        );
    }

    #[test]
    fn a3954_unknown_fields_are_not_reported_as_confirmed() {
        let captured = fixture_body(include_bytes!("../../../data/a3954-pilot-state.bin"));
        let decode = |offset: usize, value: u8| {
            let mut body = captured.to_vec();
            body[offset] = value;
            ModelDriver::A3954
                .decode_state(&body)
                .expect("measured layout with one changed field")
        };

        assert_eq!(decode(A3954_CASE_FEATURES.start, 2).case_features, None);
        assert_eq!(decode(A3954_SPATIAL_AUDIO.start, 2).spatial_audio, None);
        assert_eq!(decode(A3954_SPATIAL_AUDIO.start + 2, 4).spatial_audio, None);
        // Zero is the captured encoding of the fixed mode while spatial audio
        // is off; any other unrecognized music byte is unknown.
        assert_eq!(
            decode(A3954_SPATIAL_AUDIO.start + 1, 0).spatial_audio,
            Some(SpatialAudioState {
                enabled: false,
                mode: SpatialAudioMode::Music,
                music_mode: Some(SpatialAudioMusicMode::Fixed),
            })
        );
        assert_eq!(decode(A3954_SPATIAL_AUDIO.start + 1, 3).spatial_audio, None);
        assert_eq!(
            decode(A3954_SOUND_LEAK_COMPENSATION, 2).sound_leak_compensation,
            None
        );
        assert_eq!(decode(A3954_CASE_LANGUAGE, 3).case_language, None);
        assert_eq!(
            decode(A3954_AUTO_POWER_OFF.start + 1, 4).auto_power_off,
            None
        );
        assert_eq!(decode(A3954_DUAL_CONNECTIONS, 2).dual_connections, None);
    }

    /// The legacy reference state reports the measured action bytes
    /// `66 66 32 33 FF FF 44 44` and `00 00 11 11` with the TwsLowBits layout:
    /// the low nibble is the action while both earbuds are connected and the
    /// high nibble the action while they are separated.
    #[test]
    fn a3954_button_actions_are_read_from_the_measured_state() {
        let body = fixture_body(include_bytes!("../../../data/a3954-legacy-state.bin"));
        let state = ModelDriver::A3954
            .decode_state(body)
            .expect("legacy reference state");
        let buttons = state.family_buttons.expect("measured button configuration");
        let expected = [
            (
                FamilyButton::LeftSinglePress,
                FamilyButtonStatus {
                    connected_action: 6,
                    enabled: None,
                    tws_enabled: None,
                    disconnected_action: 6,
                },
            ),
            (
                FamilyButton::RightSinglePress,
                FamilyButtonStatus {
                    connected_action: 6,
                    enabled: None,
                    tws_enabled: None,
                    disconnected_action: 6,
                },
            ),
            (
                FamilyButton::LeftDoublePress,
                FamilyButtonStatus {
                    connected_action: 2,
                    enabled: None,
                    tws_enabled: None,
                    disconnected_action: 3,
                },
            ),
            (
                FamilyButton::RightDoublePress,
                FamilyButtonStatus {
                    connected_action: 3,
                    enabled: None,
                    tws_enabled: None,
                    disconnected_action: 3,
                },
            ),
            (
                FamilyButton::LeftTriplePress,
                FamilyButtonStatus {
                    connected_action: 0x0F,
                    enabled: None,
                    tws_enabled: None,
                    disconnected_action: 0x0F,
                },
            ),
            (
                FamilyButton::RightTriplePress,
                FamilyButtonStatus {
                    connected_action: 0x0F,
                    enabled: None,
                    tws_enabled: None,
                    disconnected_action: 0x0F,
                },
            ),
            (
                FamilyButton::LeftLongPress,
                FamilyButtonStatus {
                    connected_action: 4,
                    enabled: None,
                    tws_enabled: None,
                    disconnected_action: 4,
                },
            ),
            (
                FamilyButton::RightLongPress,
                FamilyButtonStatus {
                    connected_action: 4,
                    enabled: None,
                    tws_enabled: None,
                    disconnected_action: 4,
                },
            ),
            (
                FamilyButton::LeftSlideUp,
                FamilyButtonStatus {
                    connected_action: 0,
                    enabled: None,
                    tws_enabled: None,
                    disconnected_action: 0,
                },
            ),
            (
                FamilyButton::RightSlideUp,
                FamilyButtonStatus {
                    connected_action: 0,
                    enabled: None,
                    tws_enabled: None,
                    disconnected_action: 0,
                },
            ),
            (
                FamilyButton::LeftSlideDown,
                FamilyButtonStatus {
                    connected_action: 1,
                    enabled: None,
                    tws_enabled: None,
                    disconnected_action: 1,
                },
            ),
            (
                FamilyButton::RightSlideDown,
                FamilyButtonStatus {
                    connected_action: 1,
                    enabled: None,
                    tws_enabled: None,
                    disconnected_action: 1,
                },
            ),
        ];
        for (button, status) in expected {
            assert_eq!(buttons.status(button), Some(status), "{}", button.code());
        }
        assert!(state.model.capabilities().button_configuration_write);
        assert!(state.model.capabilities().button_reset);
    }

    /// The legacy `SetButtonConfiguration` body is `[side, button_id,
    /// packed_action]` with the ids from the A3954 registration.
    #[test]
    fn a3954_button_write_uses_the_legacy_side_and_button_ids() {
        let body = fixture_body(include_bytes!("../../../data/a3954-legacy-state.bin"));
        let state = ModelDriver::A3954
            .decode_state(body)
            .expect("legacy reference state");
        let cases = [
            (FamilyButton::LeftSinglePress, [0, 2, 0x66]),
            (FamilyButton::RightSinglePress, [1, 2, 0x66]),
            (FamilyButton::LeftDoublePress, [0, 0, 0x32]),
            (FamilyButton::RightDoublePress, [1, 0, 0x33]),
            (FamilyButton::LeftTriplePress, [0, 5, 0xff]),
            (FamilyButton::RightTriplePress, [1, 5, 0xff]),
            (FamilyButton::LeftLongPress, [0, 1, 0x44]),
            (FamilyButton::RightLongPress, [1, 1, 0x44]),
            (FamilyButton::LeftSlideUp, [0, 6, 0x00]),
            (FamilyButton::RightSlideUp, [1, 6, 0x00]),
            (FamilyButton::LeftSlideDown, [0, 7, 0x11]),
            (FamilyButton::RightSlideDown, [1, 7, 0x11]),
        ];
        for (button, expected) in cases {
            // The write selects the half the connected TWS status uses and
            // keeps the neighbouring half.
            let action = *a3954_button_actions(button)
                .first()
                .expect("legacy action table");
            let current = state
                .family_button_write(button, Some(action))
                .expect("measured layout");
            assert_eq!(current.body()[0..2], expected[0..2], "{}", button.code());
            assert_eq!(
                current.body()[2],
                (expected[2] & 0xF0) | action,
                "{}",
                button.code()
            );
            assert_eq!(current.expected().button, button);
            assert!(current.expected().tws_connected);
            // Disabling sets the selected half to the disabled sentinel.
            let disabled = state
                .family_button_write(button, None)
                .expect("measured layout");
            assert_eq!(disabled.body()[0..2], expected[0..2]);
            assert_eq!(disabled.body()[2], (expected[2] & 0xF0) | 0x0F);
            assert_eq!(disabled.expected().action, Some(DISABLED_ACTION));
        }
        assert_eq!(
            state.family_button_write(FamilyButton::LeftSinglePress, Some(DISABLED_ACTION)),
            Err(ModelError::InvalidButtonWrite)
        );
    }

    /// The write replaces the half selected by the fresh TWS status and keeps
    /// the neighbouring half, matching `ActionStatus::with_current_action_id`.
    #[test]
    fn a3954_button_write_keeps_the_neighbouring_tws_half() {
        let body = fixture_body(include_bytes!("../../../data/a3954-legacy-state.bin"));
        let connected = ModelDriver::A3954
            .decode_state(body)
            .expect("legacy reference state");
        // The measured left double press entry is `32`: connected 2, separated 3.
        let button = FamilyButton::LeftDoublePress;
        assert_eq!(
            connected
                .family_button_write(button, Some(0))
                .expect("measured layout")
                .body(),
            [0, 0, 0x30]
        );
        assert_eq!(
            connected
                .family_button_write(button, None)
                .expect("measured layout")
                .body(),
            [0, 0, 0x3f]
        );

        let mut split_body = body.to_vec();
        split_body[1] = 0;
        let split = ModelDriver::A3954
            .decode_state(&split_body)
            .expect("one-earbud state");
        assert_eq!(
            split
                .family_button_write(button, Some(1))
                .expect("measured layout")
                .body(),
            [0, 0, 0x12]
        );
        assert_eq!(
            split
                .family_button_write(button, None)
                .expect("measured layout")
                .body(),
            [0, 0, 0xf2]
        );
    }

    /// The expectation records the half the write changed, so a read-back whose
    /// TWS status differs still compares that half.
    #[test]
    fn a3954_button_write_expectation_follows_the_write_time_tws_status() {
        let body = fixture_body(include_bytes!("../../../data/a3954-legacy-state.bin"));
        let connected = ModelDriver::A3954
            .decode_state(body)
            .expect("legacy reference state");
        let expected = connected
            .family_button_write(FamilyButton::LeftSinglePress, Some(2))
            .expect("measured layout")
            .expected();
        assert!(expected.connected());
        assert_eq!(expected.action(), Some(2));
        assert_eq!(connected.family_button_action(expected), Some(6));

        // The device ignored the write and the earbuds separated: only the
        // separated half carries the requested action (`2F`).
        let mut ignored_body = body.to_vec();
        ignored_body[1] = 0;
        ignored_body[A3954_BUTTONS_MAIN.start] = 0x2f;
        let ignored = ModelDriver::A3954
            .decode_state(&ignored_body)
            .expect("measured layout");
        assert_eq!(
            ignored.family_button_action(expected),
            Some(DISABLED_ACTION)
        );
        assert_ne!(ignored.family_button_action(expected), expected.action());

        // The changed half reports the action although the TWS status changed.
        let mut applied_body = body.to_vec();
        applied_body[1] = 0;
        applied_body[A3954_BUTTONS_MAIN.start] = 0x62;
        let applied = ModelDriver::A3954
            .decode_state(&applied_body)
            .expect("measured layout");
        assert_eq!(applied.family_button_action(expected), Some(2));
    }

    #[test]
    fn a3954_button_actions_are_limited_to_the_legacy_assignments() {
        let body = fixture_body(include_bytes!("../../../data/a3954-legacy-state.bin"));
        let state = ModelDriver::A3954
            .decode_state(body)
            .expect("legacy reference state");
        for button in A3954_BUTTONS {
            for action in a3954_button_actions(button) {
                assert!(
                    state.family_button_write(button, Some(*action)).is_ok(),
                    "{} action {action}",
                    button.code()
                );
            }
            for action in [7, 8, 9, 0x0e, DISABLED_ACTION, 0x10, 0xff] {
                if a3954_button_actions(button).contains(&action) {
                    continue;
                }
                assert_eq!(
                    state.family_button_write(button, Some(action)),
                    Err(ModelError::InvalidButtonWrite),
                    "{} action {action:#04x}",
                    button.code()
                );
            }
        }
        assert!(a3954_button_actions(FamilyButton::LeftSlideUp).contains(&0));
        assert!(!a3954_button_actions(FamilyButton::LeftSlideUp).contains(&1));
        assert!(a3954_button_actions(FamilyButton::RightSlideDown).contains(&1));
        assert!(!a3954_button_actions(FamilyButton::RightSlideDown).contains(&0));
    }

    /// An unrecognized action id makes only its own button unavailable: the
    /// legacy driver keeps the reason and availability on the setting, and the
    /// rest of the configuration stays readable and writable.
    #[test]
    fn a3954_unknown_button_action_is_unavailable_per_button() {
        let captured = fixture_body(include_bytes!("../../../data/a3954-pilot-state.bin"));
        for (offset, value, unknown, action) in [
            (
                A3954_BUTTONS_MAIN.start,
                0x09,
                FamilyButton::LeftSinglePress,
                2,
            ),
            (
                A3954_BUTTONS_MAIN.start + 3,
                0x90,
                FamilyButton::RightDoublePress,
                2,
            ),
            (
                A3954_BUTTONS_SLIDE.start,
                0x22,
                FamilyButton::LeftSlideUp,
                0,
            ),
        ] {
            let mut body = captured.to_vec();
            body[offset] = value;
            let state = ModelDriver::A3954
                .decode_state(&body)
                .expect("measured layout with one changed field");
            let buttons = state
                .family_buttons
                .expect("the state still carries the button configuration");
            assert_eq!(buttons.status(unknown), None, "offset {offset}");
            assert!(
                buttons.status(FamilyButton::LeftLongPress).is_some(),
                "offset {offset}: the other buttons stay readable"
            );
            assert_eq!(
                state.family_button_write(unknown, Some(action)),
                Err(ModelError::InvalidButtonWrite),
                "offset {offset}: the unknown button cannot preserve its other half"
            );
            let write = state
                .family_button_write(FamilyButton::LeftLongPress, Some(4))
                .expect("the other buttons stay writable");
            assert_eq!(write.expected().button, FamilyButton::LeftLongPress);
            assert_eq!(
                observed_button_action(state, write.expected()),
                Some(4),
                "offset {offset}: the other buttons stay readable for a read-back"
            );
            // The reset action addresses the whole measured block, which is
            // still present, so one unknown button does not disable it.
            assert_eq!(state.button_reset(), Ok(()));
        }
    }

    #[test]
    fn a3954_button_reset_and_dual_connections_require_the_model() {
        let body = fixture_body(include_bytes!("../../../data/a3954-legacy-state.bin"));
        let state = ModelDriver::A3954
            .decode_state(body)
            .expect("legacy reference state");
        assert_eq!(state.button_reset(), Ok(()));
        assert_eq!(state.dual_connections, Some(false));
        assert_eq!(
            state.dual_connections_write(true).expect("measured layout"),
            [1]
        );
        assert_eq!(
            state
                .dual_connections_write(false)
                .expect("measured layout"),
            [0]
        );
        assert!(state.model.capabilities().dual_connections_write);
        assert!(state.model.capabilities().dual_connections_peer_read);
        assert!(state.model.capabilities().dual_connections_peer_forget);

        let mut unknown_flag = body.to_vec();
        unknown_flag[A3954_DUAL_CONNECTIONS] = 2;
        let unknown = ModelDriver::A3954
            .decode_state(&unknown_flag)
            .expect("measured layout");
        assert_eq!(unknown.dual_connections, None);
        assert_eq!(
            unknown.dual_connections_write(true),
            Err(ModelError::InvalidDualConnectionsWrite)
        );

        let a3949 = include_bytes!("../../../data/a3949-pilot-state.bin");
        let a3949_body = fixture_body(a3949);
        let a3949_state = ModelDriver::A3949
            .decode_state(a3949_body)
            .expect("measured A3949 state");
        // The A3949 registers the reset module and reports its button block.
        assert_eq!(a3949_state.button_reset(), Ok(()));
        assert_eq!(
            a3949_state.dual_connections_write(true),
            Err(ModelError::InvalidDualConnectionsWrite)
        );
        assert_eq!(
            ModelDriver::A3949.decode_dual_connections_page(&[1, 1]),
            Err(ModelError::InvalidDualConnectionsPage)
        );
    }

    /// Enabling spatial audio writes the measured `10 81` controls: enable,
    /// tracking and playback mode. A tracking change while spatial audio is on
    /// is exactly that one write.
    #[test]
    fn a3954_tracking_write_uses_the_measured_spatial_audio_command() {
        let mut body =
            fixture_body(include_bytes!("../../../data/a3954-legacy-state.bin")).to_vec();
        body[A3954_SPATIAL_AUDIO].copy_from_slice(&[0x01, 0x01, 0x02]);
        let state = ModelDriver::A3954
            .decode_state(&body)
            .expect("spatial-audio-enabled state");
        let write = state
            .spatial_audio_tracking_write(SpatialAudioMusicMode::HeadTracking, &body)
            .expect("tracking change");
        assert_eq!(write.command, SPATIAL_AUDIO_COMMAND);
        assert_eq!(write.body, vec![0x01, 0x02, 0x02]);
        assert_eq!(
            write.expected,
            SpatialAudioState {
                enabled: true,
                mode: SpatialAudioMode::Movie,
                music_mode: Some(SpatialAudioMusicMode::HeadTracking),
            }
        );
        // The explicit enable step carries the same measured frame.
        assert_eq!(
            state
                .spatial_audio_enable_with_tracking(SpatialAudioMusicMode::HeadTracking)
                .expect("enable step"),
            write
        );
    }

    /// While spatial audio is off the legacy handler first enables it with the
    /// requested tracking and then disables it by resending the equalizer. The
    /// disable resend carries no tracking byte, so the model refuses to express
    /// a tracking change from that state on its own.
    #[test]
    fn a3954_tracking_change_while_disabled_needs_the_enable_step() {
        let body = fixture_body(include_bytes!("../../../data/a3954-legacy-state.bin"));
        let state = ModelDriver::A3954
            .decode_state(body)
            .expect("legacy reference state");
        assert_eq!(
            state.spatial_audio_tracking_write(SpatialAudioMusicMode::HeadTracking, body),
            Err(ModelError::InvalidSpatialAudioWrite)
        );
        let enable = state
            .spatial_audio_enable_with_tracking(SpatialAudioMusicMode::HeadTracking)
            .expect("enable step");
        assert_eq!(enable.command, SPATIAL_AUDIO_COMMAND);
        assert_eq!(enable.body, vec![0x01, 0x02, 0x00]);
        assert_eq!(
            enable.expected,
            SpatialAudioState {
                enabled: true,
                mode: SpatialAudioMode::Music,
                music_mode: Some(SpatialAudioMusicMode::HeadTracking),
            }
        );

        // Once the enable step is confirmed, the tracking write is that single
        // measured command; the session then disables spatial audio again by
        // resending the equalizer configuration.
        let mut enabled = body.to_vec();
        enabled[A3954_SPATIAL_AUDIO].copy_from_slice(&[0x01, 0x02, 0x00]);
        let enabled_state = ModelDriver::A3954
            .decode_state(&enabled)
            .expect("head-tracking state");
        assert_eq!(
            enabled_state
                .spatial_audio_tracking_write(SpatialAudioMusicMode::HeadTracking, &enabled)
                .expect("tracking already applied"),
            enable
        );
        // The disable step of the composite transition is the ordinary spatial
        // audio disable, which keeps the tracking reported by the fresh state.
        let disable = enabled_state
            .spatial_audio_write(
                SpatialAudioWrite {
                    enabled: false,
                    mode: Some(SpatialAudioMode::Music),
                    music_mode: None,
                },
                &enabled,
            )
            .expect("disable step");
        assert_eq!(disable.command, EQUALIZER_COMMAND);
        assert_eq!(
            disable.expected,
            SpatialAudioState {
                enabled: false,
                mode: SpatialAudioMode::Music,
                music_mode: Some(SpatialAudioMusicMode::HeadTracking),
            }
        );
    }

    #[test]
    fn a3954_unknown_tracking_byte_is_not_reported_as_confirmed() {
        let captured = fixture_body(include_bytes!("../../../data/a3954-pilot-state.bin"));
        for value in [3, 4] {
            let mut body = captured.to_vec();
            body[A3954_SPATIAL_AUDIO.start + 1] = value;
            let state = ModelDriver::A3954
                .decode_state(&body)
                .expect("measured layout with one changed field");
            assert_eq!(state.spatial_audio, None);
            assert_eq!(
                spatial_audio_tracking_commands(state, SpatialAudioMusicMode::Fixed, &body),
                Err(ModelError::InvalidSpatialAudioWrite)
            );
            assert_eq!(
                spatial_audio_enable_step(state, SpatialAudioMusicMode::Fixed),
                Err(ModelError::InvalidSpatialAudioWrite)
            );
        }
    }
}

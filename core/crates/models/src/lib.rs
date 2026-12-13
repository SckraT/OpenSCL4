//! Model drivers for the device pilot.

#![forbid(unsafe_code)]

use std::fmt;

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
mod a3945;
mod a3947;
mod a3948;
mod a3949;
mod a3951;
mod a3952;
mod a3953;
mod a3955;
mod a3957;
mod a3959;
mod a3968;
mod d1202;
pub mod d1301;
mod drc;
mod dual;
mod dual_connections;
mod dual_with_peers;
mod equalizer_with_drc;
mod presets;
pub mod registry;
mod separate_identity;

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
pub use dual_connections::{
    DualConnectionsPage, DualConnectionsPeer, DualConnectionsPeers, PeerCommandBody, PeerId,
    decode_dual_connections_page,
};
pub use dual_with_peers::{
    A3330_CALL_BUTTON_ACTIONS, ButtonEntry, ButtonLayout, CALL_BUTTON_CONFIGURATION_COMMAND,
    ColorfulLightsOffsets, PairedLayout, button_entries, button_table_action_supported,
    call_button_entries, call_button_table_action_supported, call_button_table_entry_supported,
    layout as paired_layout,
};
pub use presets::{FactoryPreset, LEGACY_PRESET_NAMES, factory_presets};
pub use separate_identity::{
    A3909_BUTTONS, A3926_BUTTONS, A3930_A3951_BUTTONS, AGE_RANGE, BATTERY, CUSTOM_HEAR_ID,
    EQUALIZER_BAND_COUNT, EQUALIZER_BANDS as SEPARATE_IDENTITY_EQUALIZER_BANDS, EQUALIZER_PRESET,
    GENDER, HEAR_ID_CUSTOM, HEAR_ID_GENRE, HEAR_ID_TIME, HEAR_ID_TYPE, HEAR_ID_VOLUME,
    IDENTITY_LENGTH, SOUND_MODES, TWS_STATUS, decode_identity_firmware, decode_ldac_state,
};

/// Probe for the firmware versions and the device identifier.
pub const IDENTITY_COMMAND: [u8; 2] = [0x01, 0x05];

/// Read the state of a device using the common state command.
pub const STATE_COMMAND: [u8; 2] = [0x01, 0x01];

/// Read the separately reported LDAC state.
pub const LDAC_STATE_COMMAND: [u8; 2] = [0x01, 0x7f];

/// Write the selected driver's sound-mode controls.
pub const SOUND_MODE_COMMAND: [u8; 2] = [0x06, 0x81];

/// Write the equalizer curve together with the hear-id controls that gate it.
pub const EQUALIZER_COMMAND: [u8; 2] = [0x03, 0x87];

/// Write the equalizer curve of a device without a hear-id block.
pub const EQUALIZER_WITHOUT_HEAR_ID_COMMAND: [u8; 2] = [0x03, 0x86];

/// Write the A3949 gaming-mode flag.
pub const GAMING_MODE_COMMAND: [u8; 2] = [0x01, 0x87];

/// Write the A3957 gaming-mode flag.
pub const A3957_GAMING_MODE_COMMAND: [u8; 2] = [0x10, 0x85];

/// Write the auto power off value of a model that reports its extra fields.
pub const AUTO_POWER_OFF_COMMAND: [u8; 2] = [0x01, 0x86];

/// Write the A3953 press sensitivity value.
pub const PRESS_SENSITIVITY_COMMAND: [u8; 2] = [0x04, 0x85];

/// Write the A3004/A3005 ten-band curve together with its DRC block.
pub const EQUALIZER_WITH_DRC_COMMAND: [u8; 2] = [0x02, 0x83];

/// Write the A3033 wearing-detection flag or the family's shared layout flag.
pub const WEARING_DETECTION_COMMAND: [u8; 2] = [0x01, 0x81];

/// Write the touch-tone flag of the family's shared layout.
pub const TOUCH_TONE_COMMAND: [u8; 2] = [0x01, 0x83];

/// Write the wearing-tone flag of the Liberty 4 and Liberty 5.
pub const WEARING_TONE_COMMAND: [u8; 2] = [0x01, 0x8C];

/// Write one button action of the family's shared layout.
///
/// This is the same `04 81` request as [`BUTTON_CONFIGURATION_COMMAND`]; the
/// family layout writes the side, the wire button id and the action byte.
pub const BUTTON_COMMAND: [u8; 2] = [0x04, 0x81];

/// Action byte of a disabled button in the TWS low-bits encoding.
pub const DISABLED_ACTION: u8 = 0x0F;

/// Write one button action: one gesture of the family's per-button state, or
/// the double-press action of a model that reports the single configuration byte.
pub const BUTTON_CONFIGURATION_COMMAND: [u8; 2] = [0x04, 0x81];

/// Write the enabled flag of one button on a model that reports per-button flags.
pub const BUTTON_ENABLED_COMMAND: [u8; 2] = [0x04, 0x83];

/// Reset every button action to the device defaults.
pub const BUTTON_RESET_COMMAND: [u8; 2] = [0x04, 0x82];

/// The measured P40i ear-canal ANC write.
pub const ANC_PERSONALIZED_TO_EAR_CANAL_COMMAND: [u8; 2] = [0x03, 0x90];

/// Write the inverted "disable all buttons" flag of a paired model.
pub const BUTTONS_ENABLED_COMMAND: [u8; 2] = [0x10, 0x94];

/// Write the colorful-lights enabled flag of the A3876.
pub const COLORFUL_LIGHTS_ENABLED_COMMAND: [u8; 2] = [0x0E, 0x87];

/// Write the colorful-lights brightness of the A3876.
pub const COLORFUL_LIGHTS_BRIGHTNESS_COMMAND: [u8; 2] = [0x0E, 0x82];

/// Write the colorful-lights auto-off duration of the A3876.
pub const COLORFUL_LIGHTS_AUTO_OFF_COMMAND: [u8; 2] = [0x0E, 0x84];

/// Write the colorful-lights color of the A3876.
pub const COLORFUL_LIGHTS_COLOR_COMMAND: [u8; 2] = [0x0E, 0x85];

/// Write the colorful-lights mode of the A3876.
pub const COLORFUL_LIGHTS_MODE_COMMAND: [u8; 2] = [0x0E, 0x86];

/// Write the volume balance of the A3876.
pub const VOLUME_BALANCE_COMMAND: [u8; 2] = [0x10, 0x8C];

/// Number of button entries a family state can carry.
///
/// The six-entry states list the double, long and single press of each side;
/// the A3909 registration lists only the first four.
pub const BUTTON_COUNT: usize = 6;

/// Legacy A3909 button action ids (`BUTTON_ACTIONS` in
/// `lib/src/devices/soundcore/a3909.rs`).
const A3909_BUTTON_ACTIONS: [u8; 5] = [0, 1, 2, 3, 5];
/// `COMMON_ACTIONS` of the shared button module: every registered action except
/// the gaming mode, which is split off by the A3926 and A3951 registrations.
const COMMON_BUTTON_ACTIONS: [u8; 7] = [0, 1, 2, 3, 4, 5, 6];
/// `COMMON_ACTIONS_WITHOUT_SOUND_MODES`, the table of the A3930 registration.
const COMMON_BUTTON_ACTIONS_WITHOUT_SOUND_MODES: [u8; 6] = [0, 1, 2, 3, 5, 6];
/// `COMMON_ACTIONS_MINIMAL` of the shared button module, the table the D1202
/// registration offers for single presses.
const D1202_SINGLE_BUTTON_ACTIONS: [u8; 5] = [0, 1, 2, 3, 6];

/// Write the ambient sound mode cycle flags.
pub const SOUND_MODE_CYCLE_COMMAND: [u8; 2] = [0x06, 0x82];

/// Write the high-volume limiter enable flag and limit.
pub const LIMIT_HIGH_VOLUME_COMMAND: [u8; 2] = [0x20, 0x82];

/// Write the high-volume limiter's level reading refresh rate.
pub const LIMIT_HIGH_VOLUME_REFRESH_RATE_COMMAND: [u8; 2] = [0x20, 0x81];

/// Write the dual-connections enabled flag.
pub const DUAL_CONNECTIONS_COMMAND: [u8; 2] = [0x0b, 0x84];

/// Read the remembered dual-connections peers, one page per response.
pub const DUAL_CONNECTIONS_PEERS_COMMAND: [u8; 2] = [0x0b, 0x01];

/// Disconnect the peer whose address is carried in the body.
pub const DUAL_CONNECTIONS_DISCONNECT_COMMAND: [u8; 2] = [0x0b, 0x81];

/// Connect the peer whose address is carried in the body.
pub const DUAL_CONNECTIONS_CONNECT_COMMAND: [u8; 2] = [0x0b, 0x82];

/// Forget the peer whose address is carried in the body.
pub const DUAL_CONNECTIONS_FORGET_COMMAND: [u8; 2] = [0x0b, 0x83];

/// Write the surround-sound flag shared by the A3947, A3959 and A3968.
pub const SURROUND_SOUND_COMMAND: [u8; 2] = [0x02, 0x86];

/// Write the LDAC flag.
pub const LDAC_COMMAND: [u8; 2] = [0x01, 0xff];

/// Write the auto play/pause flag.
pub const AUTO_PLAY_PAUSE_COMMAND: [u8; 2] = [0x01, 0x81];

/// Write the voice prompt flag.
pub const VOICE_PROMPT_COMMAND: [u8; 2] = [0x01, 0xae];

/// Write the voice prompt flag of a model that reports the flag in its bulk
/// state. The A3876 and the A3116 write the same `01 90` command; the A3116
/// confirms the result with the targeted `01 10` read and the A3876 with a
/// fresh state response.
pub const VOICE_PROMPT_FLAG_COMMAND: [u8; 2] = [0x01, 0x90];

/// Write the battery notice flag (A3035 power-on notice, A3040 low battery).
pub const BATTERY_PROMPT_COMMAND: [u8; 2] = [0x01, 0xaf];

/// Write the low battery prompt flag of the models whose `01 AF` flag is shared
/// with the battery notice.
pub const LOW_BATTERY_PROMPT_COMMAND: [u8; 2] = [0x01, 0xaf];

/// Write the A3062 low battery prompt flag.
///
/// The A3062 registers the prompt as its own `10 82` setting, so it does not
/// share [`LOW_BATTERY_PROMPT_COMMAND`] with the A3040.
pub const A3062_LOW_BATTERY_PROMPT_COMMAND: [u8; 2] = [0x10, 0x82];

/// Write the Dolby Audio flag.
pub const DOLBY_AUDIO_COMMAND: [u8; 2] = [0x02, 0x86];

/// Write the side tone flag.
pub const SIDE_TONE_COMMAND: [u8; 2] = [0x01, 0x84];

const A3954_STATE_LENGTH: usize = 165;
const A3954_TWS_CONNECTED: usize = 1;
const A3954_CASE_FIRMWARE: std::ops::Range<usize> = 32..37;
const A3954_CASE_BATTERY: usize = 37;
/// Body offsets of the equalizer preset id and the two measured channels.
pub const A3954_EQUALIZER_PRESET: std::ops::Range<usize> = 44..46;
pub const A3954_EQUALIZER_BANDS: std::ops::Range<usize> = 46..56;
pub const A3954_EQUALIZER_BANDS_SECOND: std::ops::Range<usize> = 56..66;
/// Body offset of the hear-id enable flag in the measured state layout.
pub const A3954_HEAR_ID_ENABLED: usize = 67;
/// Body offsets of the custom hear-id block echoed by an equalizer write.
const A3954_HEAR_ID_VOLUME: std::ops::Range<usize> = 68..88;
const A3954_HEAR_ID_TIME: std::ops::Range<usize> = 88..92;
const A3954_HEAR_ID_TYPE: usize = 92;
/// The measured hear-id type value of a custom curve.
const A3954_HEAR_ID_TYPE_CUSTOM: u8 = 1;
const A3954_HEAR_ID_CUSTOM: std::ops::Range<usize> = 93..113;
const A3954_HEAR_ID_GENRE: std::ops::Range<usize> = 113..115;
const A3954_SOUND_MODE: usize = 125;
/// Body offsets of the eight non-slide button action bytes in state order.
pub const A3954_BUTTONS_MAIN: std::ops::Range<usize> = 116..124;
/// Body offsets of the four slide button action bytes in state order.
pub const A3954_BUTTONS_SLIDE: std::ops::Range<usize> = 161..165;
/// Number of button actions reported by the A3954 state.
pub const A3954_BUTTON_COUNT: usize = 12;
/// The action ids the legacy A3954 driver offers for every non-slide button.
pub const A3954_BUTTON_ACTIONS: &[u8] = &COMMON_BUTTON_ACTIONS;
/// The only action the legacy A3954 driver offers for a slide-up gesture.
pub const A3954_SLIDE_UP_ACTIONS: &[u8] = &[0];
/// The only action the legacy A3954 driver offers for a slide-down gesture.
pub const A3954_SLIDE_DOWN_ACTIONS: &[u8] = &[1];
/// Every A3954 button in the measured state order.
pub const A3954_BUTTONS: [FamilyButton; A3954_BUTTON_COUNT] = [
    FamilyButton::LeftSinglePress,
    FamilyButton::RightSinglePress,
    FamilyButton::LeftDoublePress,
    FamilyButton::RightDoublePress,
    FamilyButton::LeftTriplePress,
    FamilyButton::RightTriplePress,
    FamilyButton::LeftLongPress,
    FamilyButton::RightLongPress,
    FamilyButton::LeftSlideUp,
    FamilyButton::RightSlideUp,
    FamilyButton::LeftSlideDown,
    FamilyButton::RightSlideDown,
];
/// Body offset of the ambient sound mode cycle bit flags.
pub const A3954_AMBIENT_SOUND_MODE_CYCLE: usize = 124;
/// Body offsets of the case-feature toggles.
pub const A3954_CASE_FEATURES: std::ops::Range<usize> = 132..136;
/// Body offset of the atmospheric-pressure reading.
pub const A3954_AIR_PRESSURE: usize = 136;
/// Body offset of the low-battery prompt enable flag.
pub const A3954_LOW_BATTERY_PROMPT: usize = 140;
/// Body offset of the LDAC enable flag.
pub const A3954_LDAC: usize = 141;
/// Body offset of the dual-connections enable flag.
pub const A3954_DUAL_CONNECTIONS: usize = 142;
/// Body offsets of the auto power off value.
pub const A3954_AUTO_POWER_OFF: std::ops::Range<usize> = 143..145;
/// Body offsets of the high-volume limiter enable, level and refresh rate.
pub const A3954_LIMIT_HIGH_VOLUME: std::ops::Range<usize> = 145..148;
/// Body offsets of the earbud spatial-audio controls.
pub const A3954_SPATIAL_AUDIO: std::ops::Range<usize> = 148..151;
/// Body offset of the Easy Chat enable flag.
pub const A3954_EASY_CHAT_ENABLED: usize = 151;
/// Body offset of the sound leak compensation flag.
pub const A3954_SOUND_LEAK_COMPENSATION: usize = 153;
/// Body offset of the case language.
pub const A3954_CASE_LANGUAGE: usize = 157;
/// Body offset of the Easy Chat wait-time code.
pub const A3954_EASY_CHAT_WAIT_TIME: usize = 158;
/// Body offset of the wearing-detection enable flag.
pub const A3954_WEARING_DETECTION: usize = 159;
/// Length of the measured A3954 equalizer write body.
const A3954_EQUALIZER_WRITE_LENGTH: usize = 114;
/// Offsets of the preset and the two channel curves inside the equalizer write.
pub const A3954_EQUALIZER_WRITE_PRESET: std::ops::Range<usize> = 0..2;
/// Offsets of the two channel curves inside the equalizer write.
pub const A3954_EQUALIZER_WRITE_BANDS: std::ops::Range<usize> = 4..24;
/// Offset of the disabled hear-id flag inside the equalizer write.
pub const A3954_EQUALIZER_WRITE_HEAR_ID_ENABLED: usize = 26;

/// Write the A3954 case toggles.
pub const CASE_FEATURES_COMMAND: [u8; 2] = [0x07, 0x87];

/// Write the A3954 case language.
pub const CASE_LANGUAGE_COMMAND: [u8; 2] = [0x07, 0x8A];

/// Write the A3954-specific sound leak compensation flag.
pub const SOUND_LEAK_COMPENSATION_COMMAND: [u8; 2] = [0x10, 0x9A];

/// Write the A3954 Easy Chat enable flag and wait time.
///
/// The body is `[enabled, wait_time]`; the legacy driver builds it from the
/// whole `EasyChat` value, so a one-field change keeps the other reported field.
pub const EASY_CHAT_COMMAND: [u8; 2] = [0x10, 0x9D];

/// Write the A3957-specific sound leak compensation flag.
pub const A3957_SOUND_LEAK_COMPENSATION_COMMAND: [u8; 2] = [0x10, 0x86];

/// Write the A3953 ambient sound mode prompt flag.
pub const AMBIENT_SOUND_PROMPT_COMMAND: [u8; 2] = [0x10, 0x83];

/// One wire request: the command and the body to transmit.
pub type WireRequest = ([u8; 2], Vec<u8>);

/// The wire requests of one model write, in transmission order.
pub type WireRequests = Vec<WireRequest>;

/// A driver selected from a checked identity response.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ModelDriver {
    /// Soundcore Q20i (A3004).
    A3004,
    /// Soundcore Q11i (A3005).
    A3005,
    /// Soundcore Life Q35 (A3027).
    A3027,
    /// Soundcore Q30 / Life Q30 (A3028).
    A3028,
    /// Soundcore Life Tune (A3029).
    A3029,
    /// Soundcore Life Tune Pro (A3030).
    A3030,
    /// Soundcore Vortex (A3031).
    A3031,
    /// Soundcore Life 2 Neo (A3033).
    A3033,
    /// Soundcore Space One (A3035).
    A3035,
    /// Soundcore Space Q45 (A3040).
    A3040,
    /// Soundcore Space One Pro.
    A3062,
    /// Soundcore Motion+ (A3116).
    A3116,
    /// Soundcore C30i (A3330).
    A3330,
    /// Soundcore AeroClip (A3388).
    A3388,
    /// Soundcore V20i (A3876).
    A3876,
    /// Soundcore Liberty 2 Pro.
    A3909,
    /// Soundcore Life Dot 2S.
    A3926,
    /// Soundcore Liberty 2 Pro+.
    A3930,
    /// Soundcore Life Dot 2 NC (A3931).
    A3931,
    /// Soundcore Life Note 3 (A3933).
    A3933,
    /// Soundcore Life A2 NC (A3935).
    A3935,
    /// Soundcore Life P3 (A3939).
    A3939,
    /// Soundcore Space A40.
    A3936,
    /// Soundcore Life P2 Mini.
    A3944,
    /// Soundcore Life Note 3S.
    A3945,
    /// Soundcore Liberty 4 NC.
    A3947,
    /// Soundcore A20i.
    A3948,
    /// Soundcore P20i, P25i and R50i.
    A3949,
    /// Soundcore Liberty Air 2 Pro.
    A3951,
    /// Soundcore Liberty 3 Pro.
    A3952,
    /// Soundcore Liberty 4.
    A3953,
    /// Soundcore Liberty 4 Pro.
    A3954,
    /// Soundcore P40i.
    A3955,
    /// Soundcore Liberty 5.
    A3957,
    /// Soundcore P30i.
    A3959,
    /// Soundcore Sport X20.
    A3968,
    /// Soundcore C50i (D1101).
    D1101,
    /// Soundcore P31i (D1202).
    D1202,
    /// Soundcore R60i NC (D1202C).
    D1202C,
    /// Soundcore Sleep A30 (D1301).
    D1301,
}

impl ModelDriver {
    /// Selects a driver from a validated identity response.
    pub fn identify(body: &[u8]) -> Result<Self, ModelError> {
        registry::identify_identity(body)
    }

    /// Returns the recorded connection metadata that selects this public code.
    ///
    /// Only the D1202 family needs it: both codes report the same state serial,
    /// so the recorded Soundcore RFCOMM service UUID is the discriminator.
    pub fn service_id(self) -> Option<[u8; 16]> {
        d1202::service_id(self)
    }

    /// Whether the model's state response reports whether the earbuds are
    /// connected to each other.
    ///
    /// Only a model that reports the status can gate an operation on it: a
    /// model without the status field cannot distinguish a confirmed connection
    /// from a missing one.
    pub const fn reports_tws_status(self) -> bool {
        matches!(self, Self::D1202 | Self::D1202C)
    }

    /// Operations implemented in the new session for this model.
    pub const fn capabilities(self) -> Capabilities {
        Capabilities {
            positioned_sound_mode_write: matches!(self, Self::A3954),
            ambient_sound_mode_write: matches!(
                self,
                Self::A3004
                    | Self::A3027
                    | Self::A3030
                    | Self::A3031
                    | Self::A3028
                    | Self::A3029
                    | Self::A3035
                    | Self::A3040
                    | Self::A3062
                    | Self::A3930
                    | Self::A3931
                    | Self::A3933
                    | Self::A3935
                    | Self::A3936
                    | Self::A3939
                    | Self::A3951
                    | Self::A3952
                    | Self::A3953
                    | Self::A3957
                    | Self::A3959
                    | Self::A3947
                    | Self::A3955
                    | Self::A3968
                    | Self::D1202
                    | Self::D1202C
            ),
            ambient_noise_canceling_mode_write: matches!(
                self,
                Self::A3027
                    | Self::A3030
                    | Self::A3031
                    | Self::A3028
                    | Self::A3029
                    | Self::A3931
                    | Self::A3933
                    | Self::A3935
                    | Self::A3939
            ),
            ambient_transparency_mode_write: matches!(
                self,
                Self::A3931 | Self::A3933 | Self::A3935 | Self::A3939
            ),
            equalizer_write: matches!(
                self,
                Self::A3004
                    | Self::A3005
                    | Self::A3027
                    | Self::A3030
                    | Self::A3031
                    | Self::A3028
                    | Self::A3029
                    | Self::A3033
                    | Self::A3035
                    | Self::A3040
                    | Self::A3062
                    | Self::A3116
                    | Self::A3330
                    | Self::A3388
                    | Self::A3876
                    | Self::A3909
                    | Self::A3926
                    | Self::A3930
                    | Self::A3931
                    | Self::A3933
                    | Self::A3935
                    | Self::A3936
                    | Self::A3939
                    | Self::A3944
                    | Self::A3945
                    | Self::A3948
                    | Self::A3949
                    | Self::A3951
                    | Self::A3952
                    | Self::A3953
                    | Self::A3954
                    | Self::A3957
                    | Self::A3959
                    | Self::A3947
                    | Self::A3955
                    | Self::A3968
                    | Self::D1101
                    | Self::D1202
                    | Self::D1202C
            ),
            gaming_mode_write: matches!(
                self,
                Self::A3876
                    | Self::A3933
                    | Self::A3936
                    | Self::A3939
                    | Self::A3945
                    | Self::A3947
                    | Self::A3949
                    | Self::A3957
                    | Self::A3959
            ),
            auto_power_off_write: matches!(
                self,
                Self::A3005
                    | Self::A3028
                    | Self::A3029
                    | Self::A3031
                    | Self::A3035
                    | Self::A3040
                    | Self::A3062
                    | Self::A3116
                    | Self::A3876
                    | Self::A3931
                    | Self::A3935
                    | Self::A3936
                    | Self::A3952
                    | Self::A3953
                    | Self::A3954
                    | Self::A3957
                    | Self::A3959
                    | Self::A3947
                    | Self::A3955
                    | Self::A3968
                    | Self::D1101
                    | Self::D1202
                    | Self::D1202C
            ),
            case_battery: matches!(
                self,
                Self::A3330
                    | Self::A3388
                    | Self::A3933
                    | Self::A3939
                    | Self::A3945
                    | Self::A3953
                    | Self::A3954
                    | Self::A3957
            ),
            volume_write: matches!(self, Self::A3116),
            voice_prompt_write: matches!(
                self,
                Self::A3035 | Self::A3040 | Self::A3062 | Self::A3116 | Self::A3876
            ),
            power_off: matches!(self, Self::A3116),
            button_configuration_write: matches!(
                self,
                Self::A3035
                    | Self::A3040
                    | Self::A3330
                    | Self::A3388
                    | Self::A3876
                    | Self::A3909
                    | Self::A3926
                    | Self::A3930
                    | Self::A3931
                    | Self::A3933
                    | Self::A3935
                    | Self::A3936
                    | Self::A3939
                    | Self::A3944
                    | Self::A3945
                    | Self::A3947
                    | Self::A3948
                    | Self::A3949
                    | Self::A3955
                    | Self::A3951
                    | Self::A3952
                    | Self::A3953
                    | Self::A3954
                    | Self::A3957
                    | Self::A3959
                    | Self::A3968
                    | Self::D1101
                    | Self::D1202
                    | Self::D1202C
                    | Self::D1301
            ),
            buttons_enabled_write: matches!(
                self,
                Self::A3330 | Self::A3388 | Self::D1101 | Self::D1301
            ),
            // The A3330 registers a second button table for the buttons pressed
            // during a call, written with its own `04 87` command.
            call_button_configuration_write: matches!(self, Self::A3330),
            // The A3909 driver registers the per-button setting but not the
            // reset module.
            button_reset: matches!(
                self,
                Self::A3330
                    | Self::A3388
                    | Self::A3876
                    | Self::A3926
                    | Self::A3930
                    | Self::A3931
                    | Self::A3933
                    | Self::A3935
                    | Self::A3936
                    | Self::A3939
                    | Self::A3945
                    | Self::A3947
                    | Self::A3948
                    | Self::A3949
                    | Self::A3955
                    | Self::A3951
                    | Self::A3952
                    | Self::A3953
                    | Self::A3954
                    | Self::A3957
                    | Self::A3959
                    | Self::D1202
                    | Self::D1202C
                    | Self::D1301
            ),
            // Only the A3035/A3040 family and the A3062 report the single
            // double-press configuration byte; the other button models have
            // per-button state.
            button_double_press_write: matches!(self, Self::A3035 | Self::A3040 | Self::A3062),
            colorful_lights: matches!(self, Self::A3876),
            colorful_lights_write: matches!(self, Self::A3876),
            volume_balance: matches!(self, Self::A3876),
            volume_balance_write: matches!(self, Self::A3876),
            ambient_sound_mode_cycle_write: matches!(
                self,
                Self::A3035
                    | Self::A3040
                    | Self::A3062
                    | Self::A3933
                    | Self::A3936
                    | Self::A3939
                    | Self::A3952
                    | Self::A3953
                    | Self::A3954
                    | Self::A3955
                    | Self::A3957
                    | Self::A3959
                    | Self::A3968
            ),
            limit_high_volume_write: matches!(
                self,
                Self::A3035
                    | Self::A3040
                    | Self::A3062
                    | Self::A3947
                    | Self::A3954
                    | Self::A3955
                    | Self::A3957
                    | Self::D1202
                    | Self::D1202C
            ),
            wearing_detection_write: matches!(
                self,
                Self::A3027
                    | Self::A3030
                    | Self::A3033
                    | Self::A3933
                    | Self::A3939
                    | Self::A3945
                    | Self::A3951
                    | Self::A3952
                    | Self::A3953
                    | Self::A3954
                    | Self::A3957
            ),
            // The family's shared layout reports and writes the touch-tone flag.
            touch_tone_write: matches!(
                self,
                Self::A3031
                    | Self::A3330
                    | Self::A3388
                    | Self::A3931
                    | Self::A3933
                    | Self::A3935
                    | Self::A3936
                    | Self::A3939
                    | Self::A3944
                    | Self::A3945
                    | Self::A3947
                    | Self::A3948
                    | Self::A3949
                    | Self::A3951
                    | Self::A3952
                    | Self::A3955
                    | Self::A3957
                    | Self::A3959
                    | Self::A3968
                    | Self::D1202
                    | Self::D1202C
            ),
            dual_connections_write: matches!(
                self,
                Self::A3005
                    | Self::A3035
                    | Self::A3040
                    | Self::A3062
                    | Self::A3330
                    | Self::A3388
                    | Self::A3876
                    | Self::A3936
                    | Self::A3953
                    | Self::A3954
                    | Self::A3955
                    | Self::A3957
                    | Self::A3959
                    | Self::A3968
                    | Self::D1101
                    | Self::D1202
                    | Self::D1202C
            ),
            dual_connections_peer_read: matches!(
                self,
                Self::A3005
                    | Self::A3035
                    | Self::A3040
                    | Self::A3062
                    | Self::A3330
                    | Self::A3388
                    | Self::A3876
                    | Self::A3936
                    | Self::A3953
                    | Self::A3954
                    | Self::A3955
                    | Self::A3957
                    | Self::A3959
                    | Self::A3968
                    | Self::D1101
                    | Self::D1202
                    | Self::D1202C
            ),
            dual_connections_peer_forget: matches!(
                self,
                Self::A3005
                    | Self::A3035
                    | Self::A3040
                    | Self::A3062
                    | Self::A3330
                    | Self::A3388
                    | Self::A3876
                    | Self::A3936
                    | Self::A3953
                    | Self::A3954
                    | Self::A3955
                    | Self::A3957
                    | Self::A3959
                    | Self::A3968
                    | Self::D1101
                    | Self::D1202
                    | Self::D1202C
            ),
            // The legacy drivers that register the shared dual-connections
            // module (the donor models and the paired family) send 0B 81/0B 82
            // without waiting for a response. The session confirms the addressed
            // PeerId from a fresh complete list; models without the module keep
            // the typed rejection.
            dual_connections_peer_connect: matches!(
                self,
                Self::A3005
                    | Self::A3035
                    | Self::A3040
                    | Self::A3062
                    | Self::A3330
                    | Self::A3388
                    | Self::A3876
                    | Self::A3936
                    | Self::A3953
                    | Self::A3954
                    | Self::A3955
                    | Self::A3957
                    | Self::A3959
                    | Self::A3968
                    | Self::D1101
                    | Self::D1202
                    | Self::D1202C
            ),
            ldac_write: matches!(
                self,
                Self::A3035
                    | Self::A3040
                    | Self::A3062
                    | Self::A3936
                    | Self::A3951
                    | Self::A3952
                    | Self::A3953
                    | Self::A3954
                    | Self::A3957
                    | Self::D1101
                    | Self::D1202
                    | Self::D1202C
            ),
            auto_play_pause_write: matches!(self, Self::A3035 | Self::A3947),
            battery_alert_write: matches!(self, Self::A3035),
            low_battery_prompt_write: matches!(
                self,
                Self::A3040
                    | Self::A3062
                    | Self::A3330
                    | Self::A3388
                    | Self::A3947
                    | Self::A3953
                    | Self::A3954
                    | Self::A3955
                    | Self::A3957
                    | Self::A3959
                    | Self::D1101
                    | Self::D1202
                    | Self::D1202C
                    | Self::D1301
            ),
            wearing_tone_write: matches!(
                self,
                Self::A3947 | Self::A3952 | Self::A3953 | Self::A3957
            ),
            ambient_sound_prompt_write: matches!(self, Self::A3953),
            // The A3062 registers its own Dolby Audio and side tone flags.
            dolby_audio_write: matches!(self, Self::A3062),
            side_tone_write: matches!(self, Self::A3062),
            // The session can confirm writes of the spatial-audio controls.
            spatial_audio_write: matches!(
                self,
                Self::A3953 | Self::A3954 | Self::D1202 | Self::D1202C
            ),
            // The session can confirm writes of the spatial-audio content profile.
            spatial_audio_content_write: matches!(self, Self::A3953 | Self::A3954),
            // The session can confirm a playback-mode change: the A3953/A3954
            // through their content profile, the D1202 family through the same
            // control frame that enables the effect.
            spatial_audio_mode_write: matches!(
                self,
                Self::A3953 | Self::A3954 | Self::D1202 | Self::D1202C
            ),
            // The session can confirm writes of the A3954 case toggles.
            case_features_write: matches!(self, Self::A3954),
            // The A3947, A3954 and A3957 report the flag; the A3947 and A3957 use
            // the same 10 86 opcode while the A3954 uses 10 9A.
            sound_leak_compensation_write: matches!(self, Self::A3947 | Self::A3954 | Self::A3957),
            // The A3947 and A3959 report the top-level flag and the A3968 the
            // shared flag in its settings snapshot; all three use the same
            // legacy `02 86` command.
            surround_sound_write: matches!(self, Self::A3947 | Self::A3959 | Self::A3968),
            // Only the Liberty 4 NC registers the legacy touch-lock flag.
            touch_lock_write: matches!(self, Self::A3947),
            // The session can confirm writes of the A3954 case language.
            case_language_write: matches!(self, Self::A3954),
            // The session can confirm the A3954 Easy Chat fields from the state.
            easy_chat_write: matches!(self, Self::A3954),
            // The session can confirm writes of the earbud press sensitivity.
            press_sensitivity_write: matches!(self, Self::A3953),
            // The session can accept writes of a value the state does not report.
            immersive_experience_write: matches!(self, Self::A3955),
            // The session can confirm writes of the extended sound-mode sub-modes.
            extended_sound_mode_write: matches!(
                self,
                Self::A3936
                    | Self::A3947
                    | Self::A3952
                    | Self::A3953
                    | Self::A3955
                    | Self::A3957
                    | Self::A3968
            ),
            // The session can confirm the P40i ear-canal ANC write from the state.
            anc_personalized_to_ear_canal_write: matches!(self, Self::A3955),
            // The state reports a per-button enabled flag before the action byte.
            button_enabled_flags: matches!(self, Self::A3947),
            listening_mode_write: matches!(self, Self::D1301),
            default_listening_mode_write: matches!(self, Self::D1301),
            noise_canceling_write: matches!(self, Self::D1301),
            post_sleep_audio_write: matches!(self, Self::D1301),
            auto_switch_once_asleep_write: matches!(self, Self::D1301),
            // The legacy flag registration sends these prompt writes without
            // waiting for a response and confirms them from the bulk state.
            listening_mode_prompt_write: matches!(self, Self::D1301),
            noise_canceling_prompt_write: matches!(self, Self::D1301),
            incoming_calls_during_bluetooth_mode_write: matches!(self, Self::D1301),
            auto_power_off_prompt_write: matches!(self, Self::D1301),
            auto_stop_timer: matches!(self, Self::D1301),
            alarms: matches!(self, Self::D1301),
        }
    }

    /// Whether the legacy high-volume limiter handler accepts this decibel limit.
    ///
    /// The handler only accepts multiples of five inside 75..=100; the models
    /// that register the limiter share the rule.
    pub const fn high_volume_limit_is_writable(self, db_limit: u8) -> bool {
        self.capabilities().limit_high_volume_write
            && db_limit >= 75
            && db_limit <= 100
            && db_limit.is_multiple_of(5)
    }

    /// Whether the model's state stores the named extended sound-mode field.
    pub const fn supports_extended_sound_mode(self, setting: ExtendedSoundModeSetting) -> bool {
        match self {
            Self::A3947 => matches!(
                setting,
                ExtendedSoundModeSetting::Transparency(_)
                    | ExtendedSoundModeSetting::NoiseCanceling(
                        NoiseCancelingMode::Manual
                            | NoiseCancelingMode::Adaptive
                            | NoiseCancelingMode::Transportation,
                    )
                    | ExtendedSoundModeSetting::ManualNoiseCanceling(_)
                    | ExtendedSoundModeSetting::Transportation(_)
                    | ExtendedSoundModeSetting::WindNoiseSuppression(_)
                    | ExtendedSoundModeSetting::EnvironmentDetection(_)
            ),
            Self::A3955 => matches!(
                setting,
                ExtendedSoundModeSetting::Transparency(_)
                    | ExtendedSoundModeSetting::NoiseCanceling(
                        NoiseCancelingMode::Manual
                            | NoiseCancelingMode::Adaptive
                            | NoiseCancelingMode::MultiScene,
                    )
                    | ExtendedSoundModeSetting::ManualNoiseCanceling(_)
                    | ExtendedSoundModeSetting::MultiScene(_)
                    | ExtendedSoundModeSetting::WindNoiseSuppression(_)
            ),
            // The A3953 legacy registration exposes only the wind-noise
            // suppression toggle out of its six-byte sound-mode block; the
            // other sub-modes are preserved on write but were never selectable.
            Self::A3953 => {
                matches!(setting, ExtendedSoundModeSetting::WindNoiseSuppression(_))
            }
            Self::A3957 => a3957::supports_submode(setting),
            // The shared six-byte block of the A3936, A3952 and A3968 offers the
            // transparency and noise-canceling sub-modes, the named manual
            // strength (weak/moderate/strong) and the wind-suppression flag.
            Self::A3936 | Self::A3952 | Self::A3968 => matches!(
                setting,
                ExtendedSoundModeSetting::Transparency(_)
                    | ExtendedSoundModeSetting::NoiseCanceling(
                        NoiseCancelingMode::Manual | NoiseCancelingMode::Adaptive
                    )
                    | ExtendedSoundModeSetting::ManualNoiseCanceling(1..=3)
                    | ExtendedSoundModeSetting::WindNoiseSuppression(_)
            ),
            _ => false,
        }
    }

    /// Whether the model's state carries the packed sound-mode block.
    ///
    /// The A3035, A3040 and A3062 pack the manual and adaptive noise-canceling
    /// levels, the sub-mode bytes and the wind-suppression flag into the write
    /// body of their ambient sound mode.
    pub const fn has_packed_sound_modes(self) -> bool {
        matches!(self, Self::A3035 | Self::A3040 | Self::A3062)
    }

    /// Whether the model's state carries a managed sound-mode block.
    ///
    /// The packed families and the D1202 family report sub-modes as bytes with
    /// a typed write of their own; the other families either keep the block
    /// private without a command or publish a more specific layout.
    pub const fn has_managed_sound_modes(self) -> bool {
        self.has_packed_sound_modes() || matches!(self, Self::D1202 | Self::D1202C)
    }

    /// Returns the stable model code.
    pub const fn code(self) -> &'static str {
        match self {
            Self::A3004 => "A3004",
            Self::A3005 => "A3005",
            Self::A3027 => "A3027",
            Self::A3028 => "A3028",
            Self::A3029 => "A3029",
            Self::A3030 => "A3030",
            Self::A3031 => "A3031",
            Self::A3033 => "A3033",
            Self::A3035 => "A3035",
            Self::A3040 => "A3040",
            Self::A3062 => "A3062",
            Self::A3116 => "A3116",
            Self::A3330 => "A3330",
            Self::A3388 => "A3388",
            Self::A3876 => "A3876",
            Self::A3909 => "A3909",
            Self::A3926 => "A3926",
            Self::A3930 => "A3930",
            Self::A3931 => "A3931",
            Self::A3933 => "A3933",
            Self::A3935 => "A3935",
            Self::A3939 => "A3939",
            Self::A3936 => "A3936",
            Self::A3944 => "A3944",
            Self::A3945 => "A3945",
            Self::A3947 => "A3947",
            Self::A3948 => "A3948",
            Self::A3949 => "A3949",
            Self::A3951 => "A3951",
            Self::A3952 => "A3952",
            Self::A3953 => "A3953",
            Self::A3954 => "A3954",
            Self::A3955 => "A3955",
            Self::A3957 => "A3957",
            Self::A3959 => "A3959",
            Self::A3968 => "A3968",
            Self::D1101 => "D1101",
            Self::D1202 => "D1202",
            Self::D1202C => "D1202C",
            Self::D1301 => "D1301",
        }
    }

    /// The framing this model uses on the wire.
    ///
    /// The A3116 speaker sends and receives frames without the trailing
    /// additive checksum the other measured models use.
    pub const fn framing(self) -> ChecksumKind {
        match self {
            Self::A3116 => ChecksumKind::None,
            Self::A3004
            | Self::A3005
            | Self::A3027
            | Self::A3030
            | Self::A3031
            | Self::A3028
            | Self::A3029
            | Self::A3033
            | Self::A3035
            | Self::A3040
            | Self::A3062
            | Self::A3330
            | Self::A3388
            | Self::A3876
            | Self::A3909
            | Self::A3926
            | Self::A3930
            | Self::A3931
            | Self::A3933
            | Self::A3935
            | Self::A3936
            | Self::A3939
            | Self::A3944
            | Self::A3945
            | Self::A3947
            | Self::A3948
            | Self::A3949
            | Self::A3951
            | Self::A3952
            | Self::A3953
            | Self::A3954
            | Self::A3955
            | Self::A3957
            | Self::A3959
            | Self::A3968
            | Self::D1101
            | Self::D1202
            | Self::D1202C
            | Self::D1301 => ChecksumKind::Suffix,
        }
    }

    /// Whether the model reads its firmware and serial through a separate
    /// `01 05` identity response instead of its state body.
    pub const fn has_separate_identity(self) -> bool {
        matches!(
            self,
            Self::A3031
                | Self::A3909
                | Self::A3926
                | Self::A3930
                | Self::A3931
                | Self::A3935
                | Self::A3951
        )
    }

    /// Whether the model reports its LDAC flag with a separate `01 7F` request.
    pub const fn reads_ldac_state(self) -> bool {
        matches!(self, Self::A3930 | Self::A3951)
    }

    /// Whether the model uses one of the paired state layouts of
    /// [`dual_with_peers`].
    pub const fn has_paired_layout(self) -> bool {
        matches!(self, Self::A3330 | Self::A3388 | Self::A3876 | Self::D1101)
    }

    /// The noise-canceling sub-modes the legacy driver registers for the shared
    /// four-byte ambient block.
    ///
    /// The build order is the legacy `AvailableSoundModes` table, not the wire
    /// order: `Transport` (0), `Indoor` (2) and `Outdoor` (1).
    pub const fn ambient_noise_canceling_modes(self) -> &'static [AmbientNoiseCancelingMode] {
        match self {
            Self::A3027 | Self::A3030 => a3027::AMBIENT_NOISE_CANCELING_MODES,
            Self::A3028 | Self::A3029 => a3028::AMBIENT_NOISE_CANCELING_MODES,
            Self::A3031 => a3031::AMBIENT_NOISE_CANCELING_MODES,
            Self::A3931 | Self::A3935 => a3931::AMBIENT_NOISE_CANCELING_MODES,
            Self::A3933 | Self::A3939 => a3933::AMBIENT_NOISE_CANCELING_MODES,
            _ => &[],
        }
    }

    /// Whether the legacy driver offers the given noise-canceling sub-mode.
    ///
    /// The parser accepts the fourth wire value (`Custom`) as a state value, but
    /// none of the models in this family registers it as a selectable setting.
    pub fn supports_ambient_noise_canceling_mode(self, mode: AmbientNoiseCancelingMode) -> bool {
        self.ambient_noise_canceling_modes().contains(&mode)
    }

    /// The transparency sub-modes the legacy driver registers for the shared
    /// four-byte ambient block.
    ///
    /// Only the A3931/A3935 and A3933/A3939 drivers register transparency
    /// sub-modes; the A3027, A3028, A3030 and A3031 drivers keep the legacy
    /// `transparency_modes` table empty, so a transparency selection is a typed
    /// refusal for them.
    pub const fn ambient_transparency_modes(self) -> &'static [TransparencyMode] {
        match self {
            Self::A3931 | Self::A3935 => a3931::AMBIENT_TRANSPARENCY_MODES,
            Self::A3933 | Self::A3939 => a3933::AMBIENT_TRANSPARENCY_MODES,
            _ => &[],
        }
    }

    /// Whether the legacy driver offers the given transparency sub-mode.
    pub fn supports_ambient_transparency_mode(self, mode: TransparencyMode) -> bool {
        self.ambient_transparency_modes().contains(&mode)
    }

    /// The shared six-byte sound-mode layout of a dual-battery model, if the
    /// model decodes one.
    pub const fn dual_sound_mode_layout(self) -> Option<&'static dual::DualLayout> {
        match self {
            Self::A3936 => Some(&a3936::LAYOUT),
            Self::A3952 => Some(&a3952::LAYOUT),
            Self::A3968 => Some(&a3968::LAYOUT),
            _ => None,
        }
    }

    /// Whether the model reports the six-byte dual-battery sound-mode block.
    pub const fn is_dual_sound_mode_layout(self) -> bool {
        matches!(self, Self::A3936 | Self::A3952 | Self::A3968)
    }

    /// Whether the model can select the given ambient sound mode.
    pub const fn supports_ambient_mode(self, mode: SoundMode) -> bool {
        match self {
            Self::A3004
            | Self::A3027
            | Self::A3030
            | Self::A3031
            | Self::A3028
            | Self::A3029
            | Self::A3035
            | Self::A3040
            | Self::A3062
            | Self::A3931
            | Self::A3933
            | Self::A3935
            | Self::A3936
            | Self::A3939
            | Self::A3952
            | Self::A3953
            | Self::A3957
            | Self::A3959
            | Self::A3947
            | Self::A3955
            | Self::A3968
            | Self::D1202
            | Self::D1202C => !matches!(mode, SoundMode::AirplaneMode),
            Self::A3930 => a3930::supports_ambient_mode(mode),
            Self::A3951 => a3951::supports_ambient_mode(mode),
            Self::A3005
            | Self::A3033
            | Self::A3116
            | Self::A3330
            | Self::A3388
            | Self::A3876
            | Self::A3909
            | Self::A3926
            | Self::A3944
            | Self::A3945
            | Self::A3948
            | Self::A3949
            | Self::A3954
            | Self::D1101
            | Self::D1301 => false,
        }
    }

    /// Returns the request and reply command for the initial state.
    pub const fn state_command(self) -> [u8; 2] {
        STATE_COMMAND
    }

    /// Number of equalizer bands carried in the model's curve.
    pub const fn equalizer_bands(self) -> usize {
        match self {
            Self::A3004 | Self::A3005 => equalizer_with_drc::BAND_COUNT,
            Self::A3027 | Self::A3030 | Self::A3031 => a3028::EQUALIZER_BAND_COUNT,
            Self::A3028 | Self::A3029 | Self::A3033 => a3028::EQUALIZER_BAND_COUNT,
            Self::D1202 | Self::D1202C => EQUALIZER_BANDS,
            Self::A3035 => a3035::EQUALIZER_BAND_COUNT,
            Self::A3040 => a3040::EQUALIZER_BAND_COUNT,
            Self::A3116 => a3116::EQUALIZER_BAND_COUNT,
            Self::A3909 | Self::A3926 | Self::A3930 | Self::A3951 => {
                separate_identity::EQUALIZER_BAND_COUNT
            }
            Self::A3931 | Self::A3935 => a3931::EQUALIZER_BAND_COUNT,
            Self::A3953 | Self::A3957 => a3953::VISIBLE_EQUALIZER_BANDS,
            Self::A3062
            | Self::A3947
            | Self::A3955
            | Self::A3933
            | Self::A3936
            | Self::A3939
            | Self::A3944
            | Self::A3945
            | Self::A3948
            | Self::A3949
            | Self::A3952
            | Self::A3954
            | Self::A3959
            | Self::A3968
            | Self::A3330
            | Self::A3388
            | Self::A3876
            | Self::D1101
            | Self::D1301 => EQUALIZER_BANDS,
        }
    }

    /// The wire command for the model's equalizer write.
    ///
    /// The separate-identity family picks between the hear-id and no-hear-id
    /// commands from the state's age range; its resolved write carries the
    /// command it selected.
    pub const fn equalizer_command(self) -> [u8; 2] {
        match self {
            Self::A3004 | Self::A3005 => EQUALIZER_WITH_DRC_COMMAND,
            Self::A3027 | Self::A3030 | Self::A3031 => a3028::A3028_EQUALIZER_COMMAND,
            Self::A3028 | Self::A3029 | Self::A3033 | Self::A3945 => a3028::A3028_EQUALIZER_COMMAND,
            Self::A3944 | Self::A3948 | Self::A3959 => EQUALIZER_WITH_DRC_COMMAND,
            Self::A3116 => A3116_EQUALIZER_BANDS_COMMAND,
            Self::A3909 => a3909::A3909_EQUALIZER_COMMAND,
            Self::A3931 | Self::A3935 => a3931::EQUALIZER_COMMAND,
            Self::A3933 | Self::A3939 => a3933::EQUALIZER_COMMAND,
            Self::A3330 | Self::A3388 | Self::A3876 => [0x02, 0x83],
            Self::D1101 => [0x02, 0x81],
            Self::D1202 | Self::D1202C => D1202_EQUALIZER_COMMAND,
            Self::A3949 => a3949::EQUALIZER_COMMAND,
            Self::A3035
            | Self::A3040
            | Self::A3062
            | Self::A3926
            | Self::A3930
            | Self::A3936
            | Self::A3951
            | Self::A3952
            | Self::A3968
            | Self::A3947
            | Self::A3955
            | Self::A3953
            | Self::A3954
            | Self::A3957
            | Self::D1301 => EQUALIZER_COMMAND,
        }
    }

    /// The wire command for the model's gaming-mode write.
    pub const fn gaming_mode_command(self) -> [u8; 2] {
        match self {
            Self::A3947 => A3947_GAMING_MODE_COMMAND,
            Self::A3957 => A3957_GAMING_MODE_COMMAND,
            _ => GAMING_MODE_COMMAND,
        }
    }

    /// Number of equalizer channels the model's write format carries.
    ///
    /// Every channel of a stereo format receives the requested curve, so a
    /// confirmation must compare them separately.
    pub const fn equalizer_write_channels(self) -> usize {
        match self {
            Self::A3947
            | Self::A3953
            | Self::A3954
            | Self::A3955
            | Self::A3957
            | Self::D1202
            | Self::D1202C => 2,
            Self::A3028 | Self::A3029 | Self::A3031 | Self::A3062 => 1,
            Self::A3004
            | Self::A3005
            | Self::A3027
            | Self::A3030
            | Self::A3033
            | Self::A3035
            | Self::A3040
            | Self::A3116
            | Self::A3330
            | Self::A3388
            | Self::A3876
            | Self::A3909
            | Self::A3926
            | Self::A3930
            | Self::A3931
            | Self::A3933
            | Self::A3935
            | Self::A3936
            | Self::A3939
            | Self::A3944
            | Self::A3945
            | Self::A3948
            | Self::A3949
            | Self::A3951
            | Self::A3952
            | Self::A3959
            | Self::A3968
            | Self::D1101
            | Self::D1301 => 1,
        }
    }

    /// The wire command for the model's auto power off write.
    pub const fn auto_power_off_command(self) -> [u8; 2] {
        match self {
            Self::A3116 => A3116_AUTO_POWER_OFF_COMMAND,
            Self::A3909 | Self::A3926 | Self::A3930 | Self::A3931 | Self::A3935 | Self::A3951 => {
                AUTO_POWER_OFF_COMMAND
            }
            Self::A3005
            | Self::A3027
            | Self::A3030
            | Self::A3028
            | Self::A3029
            | Self::A3031
            | Self::A3035
            | Self::A3040
            | Self::A3062
            | Self::A3033
            | Self::A3004
            | Self::A3933
            | Self::A3936
            | Self::A3939
            | Self::A3944
            | Self::A3945
            | Self::A3948
            | Self::A3949
            | Self::A3952
            | Self::A3953
            | Self::A3954
            | Self::A3957
            | Self::A3959
            | Self::A3947
            | Self::A3955
            | Self::A3968
            | Self::A3330
            | Self::A3388
            | Self::A3876
            | Self::D1101
            | Self::D1202
            | Self::D1202C
            | Self::D1301 => AUTO_POWER_OFF_COMMAND,
        }
    }

    /// Number of entries in the model's auto power off duration table.
    ///
    /// The A3028 family table is the half-hour table shared by the models that
    /// report the extra field pair; the A3116 and A3959 keep their own tables.
    pub const fn auto_power_off_duration_count(self) -> u8 {
        match self {
            Self::A3116 => a3116::AUTO_POWER_OFF_DURATION_COUNT,
            Self::D1202 | Self::D1202C => d1202::AUTO_POWER_OFF_DURATION_COUNT,
            Self::A3959 => a3959::AUTO_POWER_OFF_DURATION_COUNT,
            Self::A3931 | Self::A3935 => a3931::AUTO_POWER_OFF_DURATION_COUNT,
            Self::A3004
            | Self::A3027
            | Self::A3030
            | Self::A3033
            | Self::A3330
            | Self::A3388
            | Self::A3909
            | Self::A3926
            | Self::A3930
            | Self::A3933
            | Self::A3939
            | Self::A3944
            | Self::A3945
            | Self::A3948
            | Self::A3949
            | Self::A3951
            | Self::D1301 => 0,
            Self::A3005
            | Self::A3028
            | Self::A3029
            | Self::A3031
            | Self::A3035
            | Self::A3040
            | Self::A3062
            | Self::A3876
            | Self::A3936
            | Self::A3952
            | Self::A3953
            | Self::A3954
            | Self::A3957
            | Self::A3947
            | Self::A3955
            | Self::A3968
            | Self::D1101 => a3028::AUTO_POWER_OFF_DURATION_COUNT,
        }
    }

    /// Whether the shared curve fits this model's wire and write format.
    pub fn equalizer_is_writable(self, setting: EqualizerSetting) -> bool {
        if !self.capabilities().equalizer_write {
            return false;
        }
        if self == Self::A3909 {
            return a3909::equalizer_is_writable(setting);
        }
        setting.is_writable()
            && setting.volume_adjustments[self.equalizer_bands()..]
                .iter()
                .all(|gain| *gain == 0)
            && match self {
                Self::A3116 => a3116::equalizer_is_writable(setting),
                Self::A3004
                | Self::A3005
                | Self::A3027
                | Self::A3030
                | Self::A3031
                | Self::A3028
                | Self::A3029
                | Self::A3033
                | Self::A3035
                | Self::A3040
                | Self::A3062
                | Self::A3330
                | Self::A3388
                | Self::A3876
                | Self::A3926
                | Self::A3930
                | Self::A3931
                | Self::A3933
                | Self::A3935
                | Self::A3936
                | Self::A3939
                | Self::A3944
                | Self::A3945
                | Self::A3948
                | Self::A3951
                | Self::A3952
                | Self::A3953
                | Self::A3957
                | Self::A3954
                | Self::A3959
                | Self::A3947
                | Self::A3955
                | Self::A3968
                | Self::D1101 => true,
                // The A3909 preset check returns above. The A3949 has no custom
                // preset in its legacy registration, so only the preset-table
                // curves are writable.
                Self::A3909 => true,
                Self::A3949 => a3949::is_legacy_preset(setting),
                Self::D1202 | Self::D1202C => true,
                Self::D1301 => false,
            }
    }

    /// Whether the requested volume is inside this model's range.
    pub const fn volume_is_writable(self, volume: u8) -> bool {
        matches!(self, Self::A3116) && volume <= a3116::VOLUME_MAX
    }

    /// The wire requests for the model's equalizer write.
    ///
    /// Most models send one frame. The A3116 sends the preset and the band
    /// block as two commands when both change.
    pub fn equalizer_write_requests(
        self,
        setting: EqualizerSetting,
        state: &[u8],
    ) -> Result<WireRequests, ModelError> {
        if !self.equalizer_is_writable(setting) {
            return Err(ModelError::InvalidEqualizerWrite);
        }
        match self {
            Self::A3116 => a3116::equalizer_write_requests(setting, state),
            _ => Ok(vec![self.equalizer_write(setting, state)?.into_parts()]),
        }
    }

    /// Whether the state reports one curve per earbud for the equalizer.
    pub const fn equalizer_reports_both_channels(self) -> bool {
        matches!(
            self,
            Self::A3876
                | Self::A3926
                | Self::A3930
                | Self::A3931
                | Self::A3933
                | Self::A3935
                | Self::A3936
                | Self::A3939
                | Self::A3945
                | Self::A3951
                | Self::A3031
                | Self::A3952
                | Self::A3953
                | Self::A3954
                | Self::A3957
                | Self::A3968
        )
    }

    /// Whether the model writes and confirms two equalizer channels.
    ///
    /// A mono model writes one eight-band block. A stereo model writes the same
    /// curve to both channels, so a read-back must report both to confirm the
    /// write and a mismatch reports both channels.
    pub const fn equalizer_is_stereo(self) -> bool {
        matches!(
            self,
            Self::A3031 | Self::A3947 | Self::A3953 | Self::A3954 | Self::A3955 | Self::A3957
        )
    }

    /// Whether the legacy equalizer module gates writes on the TWS status.
    ///
    /// The shared family registration of the dual-state models and the
    /// separate-identity earbuds refuse equalizer writes while the earbuds are
    /// not connected to each other.
    pub const fn equalizer_requires_connected_earbuds(self) -> bool {
        matches!(
            self,
            Self::A3926
                | Self::A3930
                | Self::A3931
                | Self::A3933
                | Self::A3935
                | Self::A3939
                | Self::A3944
                | Self::A3945
                | Self::A3947
                | Self::A3948
                | Self::A3949
                | Self::A3031
                | Self::A3951
                | Self::A3953
                | Self::A3954
                | Self::A3955
                | Self::A3957
                | Self::A3959
        )
    }

    /// Whether a matching acknowledgement is the only evidence for a write.
    ///
    /// A3909 reports the custom preset id without the requested band gains.
    pub fn equalizer_write_is_ack_only(self, setting: EqualizerSetting) -> bool {
        self == Self::A3909 && setting.preset_id == a3909::CUSTOM_PRESET_ID
    }

    /// The curve a fresh state must report on each equalizer channel.
    ///
    /// A model whose write carries two channels expects the same requested
    /// curve on both; a single-channel model leaves the second channel absent.
    pub fn equalizer_expected_channels(
        self,
        setting: EqualizerSetting,
    ) -> [Option<EqualizerSetting>; 2] {
        if !self.capabilities().equalizer_write {
            return [None; 2];
        }
        // The A3388 and D1101 legacy state models repeat the one measured curve
        // for the second channel, so a read-back reports it there; the repeated
        // value is not a second measurement but it is the value the state shows.
        if self == Self::A3909
            || self.equalizer_reports_both_channels()
            || matches!(
                self,
                Self::A3388 | Self::A3947 | Self::A3954 | Self::A3955 | Self::D1101
            )
            || matches!(self, Self::D1202 | Self::D1202C)
        {
            [Some(setting), Some(setting)]
        } else {
            [Some(setting), None]
        }
    }

    /// The equalizer channels a fresh read-back must report after writing
    /// `setting`.
    ///
    /// The A3945 registration writes the curve into two channels and reports
    /// both separately. The A3944, A3948 and A3959 layouts report one curve that
    /// the driver writes once. Every other driver confirms through the single
    /// decoded curve.
    pub fn equalizer_expected_state(self, setting: EqualizerSetting) -> StereoEqualizer {
        match self {
            // The family writes the requested curve into both channel blocks.
            Self::D1202 | Self::D1202C => StereoEqualizer {
                left: Some(setting),
                right: Some(setting),
            },
            Self::A3931 | Self::A3933 | Self::A3935 | Self::A3939 | Self::A3945 => {
                StereoEqualizer {
                    left: Some(setting),
                    right: Some(setting),
                }
            }
            Self::A3944 | Self::A3948 | Self::A3959 => StereoEqualizer {
                left: Some(setting),
                right: None,
            },
            Self::A3031 => StereoEqualizer {
                left: Some(setting),
                right: Some(setting),
            },
            // The Liberty state may report one channel as the absent marker
            // before the first write, so only the first channel is required for
            // admission; the fresh read-back confirms both written channels.
            // The measured capture may report the second channel as the
            // absent marker before the first write, so only the first channel
            // is required for admission; the fresh read-back confirms both
            // written channels.
            Self::A3953 | Self::A3954 | Self::A3957 => StereoEqualizer {
                left: Some(setting),
                right: None,
            },
            Self::A3027 | Self::A3030 => StereoEqualizer {
                left: Some(setting),
                right: None,
            },
            // The A3949 reports one measured curve that the driver writes once.
            Self::A3949 => StereoEqualizer {
                left: Some(setting),
                right: None,
            },
            // The paired layouts confirm the measured channel only; a layout
            // that measures the second channel separately confirms both.
            Self::A3330 | Self::A3388 | Self::A3876 | Self::D1101 => StereoEqualizer {
                left: Some(setting),
                right: dual_with_peers::layout(self)
                    .is_some_and(|layout| layout.equalizer_right_bands.is_some())
                    .then_some(setting),
            },
            _ => StereoEqualizer {
                left: None,
                right: None,
            },
        }
    }

    /// Whether the state reports the button, so a write can be confirmed.
    pub const fn button_supported(self, button: FamilyButton) -> bool {
        match self {
            // The A3954 reports the full measured layout, including the two
            // slide gestures of each earbud.
            Self::A3954 => true,
            // Liberty 4 exposes single, double and triple press only. Its
            // long-press bytes are present but are not configurable.
            Self::A3953 => button.index() < 6,
            // Liberty 5 reports all eight press gestures and no slide gestures.
            Self::A3957 => button.index() < 8,
            // The D1202 family registers the eight press gestures and no slide
            // gestures.
            Self::D1202 | Self::D1202C => button.index() < 8,
            Self::A3944 | Self::A3945 | Self::A3948 => matches!(
                button,
                FamilyButton::LeftSinglePress
                    | FamilyButton::RightSinglePress
                    | FamilyButton::LeftDoublePress
                    | FamilyButton::RightDoublePress
                    | FamilyButton::LeftLongPress
                    | FamilyButton::RightLongPress
            ),
            Self::A3947 | Self::A3955 | Self::A3959 => true,
            // The D1301 registration configures double and triple presses; it
            // has no single or long press entries.
            Self::D1301 => matches!(
                button,
                FamilyButton::LeftDoublePress
                    | FamilyButton::RightDoublePress
                    | FamilyButton::LeftTriplePress
                    | FamilyButton::RightTriplePress
            ),
            _ => false,
        }
    }

    /// The wire button id of this press kind for a model that writes buttons.
    pub const fn button_wire_id(self, button: FamilyButton) -> Option<u8> {
        if !self.button_supported(button) {
            return None;
        }
        match button {
            FamilyButton::LeftDoublePress | FamilyButton::RightDoublePress => Some(0),
            FamilyButton::LeftLongPress | FamilyButton::RightLongPress => Some(1),
            FamilyButton::LeftSinglePress | FamilyButton::RightSinglePress => Some(2),
            FamilyButton::LeftTriplePress | FamilyButton::RightTriplePress => Some(5),
            FamilyButton::LeftSlideUp | FamilyButton::RightSlideUp => Some(6),
            FamilyButton::LeftSlideDown | FamilyButton::RightSlideDown => Some(7),
        }
    }

    /// The action ids the model's legacy registration offers for this button.
    ///
    /// The A3944, A3945 and A3948 register
    /// `COMMON_ACTIONS_WITHOUT_SOUND_MODES`; the A3959 registers
    /// `COMMON_ACTIONS`, which also offers the ambient mode.
    pub fn family_button_actions(self, button: FamilyButton) -> Option<&'static [u8]> {
        if !self.button_supported(button) {
            return None;
        }
        match self {
            Self::A3954 => match button {
                FamilyButton::LeftSlideUp | FamilyButton::RightSlideUp => {
                    Some(A3954_SLIDE_UP_ACTIONS)
                }
                FamilyButton::LeftSlideDown | FamilyButton::RightSlideDown => {
                    Some(A3954_SLIDE_DOWN_ACTIONS)
                }
                _ => Some(A3954_BUTTON_ACTIONS),
            },
            Self::A3947 | Self::A3953 | Self::A3955 | Self::A3957 => {
                Some(&COMMON_BUTTON_ACTIONS[..])
            }
            // The D1202 registration offers the minimal table for single presses
            // and the shared table for the other gestures.
            Self::D1202 | Self::D1202C => match button {
                FamilyButton::LeftSinglePress | FamilyButton::RightSinglePress => {
                    Some(&D1202_SINGLE_BUTTON_ACTIONS[..])
                }
                _ => Some(&COMMON_BUTTON_ACTIONS[..]),
            },
            Self::A3959 => Some(&[0, 1, 2, 3, 4, 5, 6]),
            Self::A3944 | Self::A3945 | Self::A3948 => Some(&[0, 1, 2, 3, 5, 6]),
            // The D1301 registration has its own table without the ambient
            // sound mode or the voice-assistant action.
            Self::D1301 => Some(&d1301::BUTTON_ACTION_IDS[..]),
            _ => None,
        }
    }

    /// Whether the legacy registration derives availability from the action
    /// nibble instead of trusting the reported enabled flag.
    pub const fn family_button_ignores_enabled_flag(self) -> bool {
        // The D1301 registration has no enabled byte (`EnabledFlagKind::None`);
        // a disabled button is encoded as the sentinel action, like A3953/A3954.
        // The D1202 family registers the shared button module with
        // `EnabledFlagKind::None` too, so its disabled state is the sentinel.
        matches!(
            self,
            Self::A3953 | Self::A3954 | Self::D1202 | Self::D1202C | Self::D1301
        )
    }

    /// The legacy action ids the model's button registration offers.
    ///
    /// The A3909 has its own table without the ambient-sound-mode action, the
    /// A3930 registers the shared table without sound modes, and the A3926 and
    /// A3951 register `COMMON_ACTIONS`.
    pub fn button_actions(self) -> Option<&'static [u8]> {
        match self {
            Self::A3909 => Some(&A3909_BUTTON_ACTIONS[..]),
            Self::A3926 | Self::A3951 => Some(&COMMON_BUTTON_ACTIONS[..]),
            Self::A3931 | Self::A3933 | Self::A3935 | Self::A3939 => {
                Some(&COMMON_BUTTON_ACTIONS[..])
            }
            Self::A3930 => Some(&COMMON_BUTTON_ACTIONS_WITHOUT_SOUND_MODES[..]),
            // The A3949 legacy registration offers `COMMON_ACTIONS_WITHOUT_SOUND_MODES`
            // for every one of its six gestures.
            Self::A3949 => Some(&a3949::ACTION_IDS[..]),
            Self::A3004
            | Self::A3005
            | Self::A3027
            | Self::A3030
            | Self::A3031
            | Self::A3028
            | Self::A3029
            | Self::A3033
            | Self::A3035
            | Self::A3040
            | Self::A3062
            | Self::A3116
            | Self::A3330
            | Self::A3388
            | Self::A3876
            | Self::A3936
            | Self::A3944
            | Self::A3945
            | Self::A3948
            | Self::A3952
            | Self::A3953
            | Self::A3954
            | Self::A3957
            | Self::A3959
            | Self::A3947
            | Self::A3955
            | Self::A3968
            | Self::D1101
            | Self::D1202
            | Self::D1202C
            | Self::D1301 => None,
        }
    }

    /// Whether the model's legacy button table offers an action id.
    pub fn button_action_supported(self, action: u8) -> bool {
        self.capabilities().button_configuration_write
            && self
                .button_actions()
                .is_some_and(|actions| actions.contains(&action))
    }

    /// Whether the paired layer's legacy table offers an action for one gesture.
    ///
    /// The A3330 and A3388 share `COMMON_ACTIONS_WITHOUT_SOUND_MODES` for every
    /// gesture, the A3876 offers `BUTTON_ACTIONS` for double, triple and long
    /// presses and `COMMON_ACTIONS_MINIMAL` for single presses, and the D1101
    /// offers `MULTI_PRESS_ACTIONS` for double and triple presses and
    /// `LONG_PRESS_ACTIONS` for long presses.
    pub fn paired_button_action_supported(
        self,
        button: Button,
        gesture: Gesture,
        action: u8,
    ) -> bool {
        self.capabilities().button_configuration_write
            && dual_with_peers::button_table_action_supported(self, button, gesture, action)
    }

    /// Whether the model registers the call-button table entry of one gesture.
    ///
    /// The A3330 legacy driver registers a second action table for the buttons
    /// pressed during a call: double and long presses of each side, written with
    /// the separate `04 87` command.
    pub fn call_button_supported(self, button: Button, gesture: Gesture) -> bool {
        self.capabilities().call_button_configuration_write
            && dual_with_peers::call_button_table_entry_supported(self, button, gesture)
    }

    /// Whether the call-button table offers an action id for one gesture.
    pub fn call_button_action_supported(
        self,
        button: Button,
        gesture: Gesture,
        action: u8,
    ) -> bool {
        self.call_button_supported(button, gesture)
            && dual_with_peers::call_button_table_action_supported(self, button, gesture, action)
    }

    /// Whether the model's legacy registration carries this press gesture.
    ///
    /// The A3909 button setting lists only the double and long presses.
    pub const fn button_gesture_supported(self, gesture: Gesture) -> bool {
        match self {
            Self::A3909 => matches!(gesture, Gesture::Double | Gesture::Long),
            Self::A3926 | Self::A3930 | Self::A3951 => true,
            Self::A3931 | Self::A3933 | Self::A3935 | Self::A3939 => true,
            // The A3949 registration configures single, double and long presses.
            Self::A3949 => matches!(gesture, Gesture::Single | Gesture::Double | Gesture::Long),
            Self::A3004
            | Self::A3005
            | Self::A3027
            | Self::A3030
            | Self::A3031
            | Self::A3028
            | Self::A3029
            | Self::A3033
            | Self::A3035
            | Self::A3040
            | Self::A3062
            | Self::A3116
            | Self::A3330
            | Self::A3388
            | Self::A3876
            | Self::A3936
            | Self::A3944
            | Self::A3945
            | Self::A3948
            | Self::A3952
            | Self::A3953
            | Self::A3954
            | Self::A3957
            | Self::A3959
            | Self::A3947
            | Self::A3955
            | Self::A3968
            | Self::D1101
            | Self::D1202
            | Self::D1202C
            | Self::D1301 => false,
        }
    }

    /// Whether the action byte of this press gesture packs both TWS halves.
    ///
    /// The six-entry registrations parse the double and long presses with
    /// `ActionKind::TwsLowBits`; their single presses and every A3909 entry
    /// carry one action id. The A3949 state packs both halves for every one of
    /// its six gestures.
    pub const fn button_packs_action_halves(self, gesture: Gesture) -> bool {
        matches!(self, Self::A3949)
            || (matches!(
                self,
                Self::A3926
                    | Self::A3930
                    | Self::A3931
                    | Self::A3933
                    | Self::A3935
                    | Self::A3939
                    | Self::A3951
            ) && matches!(gesture, Gesture::Double | Gesture::Long))
    }

    /// Whether the model's button entries carry an enabled flag byte.
    ///
    /// The A3909 registration uses `EnabledFlagKind::None`: its disabled button
    /// is encoded as the sentinel action and a single `04 81` re-enables it.
    pub const fn button_reports_enabled_flag(self) -> bool {
        matches!(
            self,
            Self::A3926
                | Self::A3930
                | Self::A3931
                | Self::A3933
                | Self::A3935
                | Self::A3939
                | Self::A3951
        )
    }

    /// The action ids the legacy registration offers for one dual-battery button.
    ///
    /// A3936 and A3968 expose only the documented minimal set on the single
    /// press; A3952 offers the common set on every press kind.
    pub fn dual_button_actions(self, button: DualButton) -> &'static [u8] {
        const MINIMAL: [u8; 5] = [0, 1, 2, 3, 6];
        const COMMON: [u8; 7] = [0, 1, 2, 3, 4, 5, 6];
        const WITH_GAME_MODE: [u8; 8] = [0, 1, 2, 3, 4, 5, 6, 9];
        match self {
            Self::A3936 => {
                if button.is_single_press() {
                    &MINIMAL
                } else {
                    &WITH_GAME_MODE
                }
            }
            Self::A3952 => &COMMON,
            Self::A3968 => {
                if button.is_single_press() {
                    &MINIMAL
                } else {
                    &COMMON
                }
            }
            _ => &[],
        }
    }

    /// Whether the legacy registration offers an action for one dual-battery
    /// button.
    pub fn dual_button_action_supported(self, button: DualButton, action: u8) -> bool {
        self.capabilities().button_configuration_write
            && self.dual_button_actions(button).contains(&action)
    }

    /// Whether a button change also needs the separate enabled-flag command.
    ///
    /// A3936 and A3952 report a per-button enabled byte, so a disabled button
    /// needs the `04 83` write in addition to the `04 81` action write.
    pub const fn button_enabled_flags(self) -> bool {
        matches!(self, Self::A3936 | Self::A3952 | Self::A3947)
    }

    /// The playback modes the model's spatial-audio setting accepts.
    pub const fn spatial_audio_modes(self) -> &'static [SpatialAudioMode] {
        const LIBERTY: [SpatialAudioMode; 2] = [SpatialAudioMode::Music, SpatialAudioMode::Movie];
        const LIBERTY_PRO: [SpatialAudioMode; 4] = [
            SpatialAudioMode::Music,
            SpatialAudioMode::Podcast,
            SpatialAudioMode::Movie,
            SpatialAudioMode::Gaming,
        ];
        const D1202: [SpatialAudioMode; 3] = [
            SpatialAudioMode::Music,
            SpatialAudioMode::Movie,
            SpatialAudioMode::Gaming,
        ];
        match self {
            Self::A3953 => &LIBERTY,
            Self::A3954 => &LIBERTY_PRO,
            Self::D1202 | Self::D1202C => &D1202,
            _ => &[],
        }
    }

    /// The stage variants the model's spatial-audio controls carry.
    pub const fn spatial_audio_music_modes(self) -> &'static [SpatialAudioMusicMode] {
        const BOTH: [SpatialAudioMusicMode; 2] = [
            SpatialAudioMusicMode::Fixed,
            SpatialAudioMusicMode::HeadTracking,
        ];
        match self {
            Self::A3953 | Self::A3954 => &BOTH,
            _ => &[],
        }
    }

    /// Decodes the state response for the selected model.
    pub fn decode_state(self, body: &[u8]) -> Result<DeviceState, ModelError> {
        if dual_with_peers::layout(self).is_some() {
            return dual_with_peers::decode_state(self, body);
        }
        match self {
            Self::A3004 => a3004::decode_state(self, body),
            Self::A3005 => a3005::decode_state(self, body),
            Self::A3027 | Self::A3030 => a3027::decode_state(self, body),
            Self::A3028 | Self::A3029 => a3028::decode_state(self, body),
            Self::A3031 => a3031::decode_state(body),
            Self::A3033 => a3033::decode_state(self, body),
            Self::A3035 => a3035::decode_state(body),
            Self::A3040 => a3040::decode_state(body),
            Self::A3062 => a3062::decode_state(body),
            Self::A3116 => a3116::decode_state(self, body),
            Self::A3909 => a3909::decode_state(body),
            Self::A3926 => a3926::decode_state(body),
            Self::A3930 => a3930::decode_state(body),
            Self::A3931 | Self::A3935 => a3931::decode_state(self, body),
            Self::A3933 | Self::A3939 => a3933::decode_state(self, body),
            Self::A3936 => a3936::decode_state(body),
            Self::A3944 => a3944::decode_state(body),
            Self::A3945 => a3945::decode_state(body),
            Self::A3947 => a3947::decode_state(body),
            Self::A3948 => a3948::decode_state(body),
            Self::D1202 | Self::D1202C => d1202::decode_state(self, body),
            Self::D1301 => d1301::decode_state(body),
            Self::A3949 => a3949::decode_state(body),
            Self::A3951 => a3951::decode_state(body),
            Self::A3952 => a3952::decode_state(body),
            Self::A3953 => a3953::decode_state(body),
            Self::A3954 => self.decode_a3954_state(body),
            Self::A3955 => a3955::decode_state(body),
            Self::A3957 => a3957::decode_state(body),
            Self::A3959 => a3959::decode_state(body),
            Self::A3968 => a3968::decode_state(body),
            Self::A3330 | Self::A3388 | Self::A3876 | Self::D1101 => {
                dual_with_peers::decode_state(self, body)
            }
        }
    }

    /// Decodes one `0B 01` peer-list page for a model that reports the list.
    ///
    /// The page container is shared by the models that register the legacy
    /// dual-connections module — the A3035/A3040 family and the A3005 — so the
    /// page, list and opaque command body are one shared type for all of them. A
    /// model without that module rejects the body.
    pub fn decode_dual_connections_page(
        self,
        body: &[u8],
    ) -> Result<DualConnectionsPage, ModelError> {
        if self.capabilities().dual_connections_peer_read {
            decode_dual_connections_page(body)
        } else {
            Err(ModelError::InvalidDualConnectionsPage)
        }
    }

    /// Decodes a state response only when it has this pilot's measured layout.
    ///
    /// The general decoder accepts trailing data for diagnostics and future
    /// layouts; a write is admitted only from the confirmed state formats. An
    /// A3954 state also needs the measured serial evidence used for redaction,
    /// and the A3004, A3005, A3028 family, the A3033, the A3116 and the
    /// A3035/A3040 need the serial that selects their public code. The
    /// separate-identity family has no serial in its state: its model comes from
    /// the `01 05` identity response, and the confirmed layout only has to match
    /// that model's measured body lengths.
    pub fn decode_confirmed_state(self, body: &[u8]) -> Option<DeviceState> {
        if matches!(self, Self::D1202 | Self::D1202C) {
            // Both codes share one measured layout and one state serial, so the
            // confirmed layout — not the serial's model number — admits a write.
            return d1202::has_confirmed_layout(body)
                .then(|| d1202::decode_state(self, body).ok())
                .flatten();
        }
        if dual_with_peers::layout(self).is_some() {
            return dual_with_peers::has_confirmed_layout(self, body)
                .then(|| dual_with_peers::decode_state(self, body).ok())
                .flatten();
        }
        let layout_matches = match self {
            Self::A3004 => a3004::has_confirmed_layout(body),
            Self::A3005 => a3005::has_confirmed_layout(body),
            Self::A3027 | Self::A3030 => a3027::has_confirmed_layout(body),
            Self::A3028 | Self::A3029 => a3028::has_confirmed_layout(body),
            Self::A3031 => a3031::has_confirmed_layout(body),
            Self::A3033 => a3033::has_confirmed_layout(body),
            Self::A3035 => a3035::has_confirmed_layout(body),
            Self::A3040 => a3040::has_confirmed_layout(body),
            Self::A3062 => body.len() == a3062::STATE_LENGTH,
            Self::A3116 => a3116::has_confirmed_layout(body),
            Self::A3909 => a3909::has_confirmed_layout(body),
            Self::A3926 => a3926::has_confirmed_layout(body),
            Self::A3930 => a3930::has_confirmed_layout(body),
            Self::A3931 | Self::A3935 => a3931::has_confirmed_layout(body),
            Self::A3933 | Self::A3939 => a3933::has_confirmed_layout(body),
            Self::A3936 => a3936::has_confirmed_layout(body),
            Self::A3944 => a3944::has_confirmed_layout(body),
            Self::A3945 => a3945::has_confirmed_layout(body),
            Self::A3947 => body.len() == a3947::STATE_LENGTH,
            Self::A3948 => a3948::has_confirmed_layout(body),
            Self::D1301 => d1301::has_confirmed_layout(body),
            Self::A3949 => body.len() == a3949::STATE_LENGTH,
            Self::A3951 => a3951::has_confirmed_layout(body),
            Self::A3952 => a3952::has_confirmed_layout(body),
            Self::A3953 => a3953::has_confirmed_layout(body),
            Self::A3954 => body.len() == A3954_STATE_LENGTH,
            Self::A3955 => body.len() == a3955::STATE_LENGTH,
            Self::A3957 => a3957::has_confirmed_layout(body),
            Self::A3959 => a3959::has_confirmed_layout(body),
            Self::A3968 => a3968::has_confirmed_layout(body),
            Self::A3330 | Self::A3388 | Self::A3876 | Self::D1101 => {
                dual_with_peers::has_confirmed_layout(self, body)
            }
            Self::D1202 | Self::D1202C => d1202::has_confirmed_layout(body),
        };
        let serial_matches = match self {
            Self::A3004 => a3004::state_serial(body).is_ok_and(|serial| serial.identifies(self)),
            Self::A3005 => a3005::state_serial(body).is_ok_and(|serial| serial.identifies(self)),
            Self::A3027 | Self::A3030 => {
                a3027::state_serial(body).is_ok_and(|serial| serial.identifies(self))
            }
            Self::A3028 | Self::A3029 => {
                a3028::state_serial(body).is_ok_and(|serial| serial.identifies(self))
            }
            Self::A3033 => a3033::state_serial(body).is_ok_and(|serial| serial.identifies(self)),
            Self::A3035 => a3035::state_serial(body).is_ok_and(|serial| serial.identifies(self)),
            Self::A3040 => a3040::state_serial(body).is_ok_and(|serial| serial.identifies(self)),
            Self::A3116 => a3116::state_serial(body).is_ok_and(|serial| serial.identifies(self)),
            Self::A3933 | Self::A3939 => {
                a3933::state_serial(body).is_ok_and(|serial| serial.identifies(self))
            }
            Self::A3936 => a3936::state_serial(body).is_ok_and(|serial| serial.identifies(self)),
            Self::A3944 => a3944::state_serial(body).is_ok_and(|serial| serial.identifies(self)),
            Self::A3945 => a3945::state_serial(body).is_ok_and(|serial| serial.identifies(self)),
            Self::A3947 => a3947::state_serial(body).is_ok_and(|serial| serial.identifies(self)),
            Self::A3948 => a3948::state_serial(body).is_ok_and(|serial| serial.identifies(self)),
            Self::A3952 => a3952::state_serial(body).is_ok_and(|serial| serial.identifies(self)),
            Self::A3953 => a3953::state_serial(body).is_ok_and(|serial| serial.identifies(self)),
            Self::A3957 => a3957::state_serial(body).is_ok_and(|serial| serial.identifies(self)),
            Self::A3959 => a3959::state_serial(body).is_ok_and(|serial| serial.identifies(self)),
            Self::A3968 => a3968::state_serial(body).is_ok_and(|serial| serial.identifies(self)),
            Self::A3954 => a3954_state_serial_is_recognized(body),
            Self::A3955 => a3955::state_serial(body).is_ok_and(|serial| serial.identifies(self)),
            Self::D1202 | Self::D1202C => false,
            Self::A3931 | Self::A3935 => true,
            Self::A3031
            | Self::A3062
            | Self::A3909
            | Self::A3926
            | Self::A3930
            | Self::A3949
            | Self::A3951
            | Self::D1301 => true,
            Self::A3330 | Self::A3388 | Self::A3876 | Self::D1101 => {
                dual_with_peers::state_serial(body).is_ok_and(|serial| serial.identifies(self))
            }
        };
        (layout_matches && serial_matches)
            .then(|| self.decode_state(body).ok())
            .flatten()
    }

    /// Extra state reads the model needs after its bulk state response.
    ///
    /// The A3116 reads its voice prompt flag separately when its firmware
    /// supports the targeted command; the returned reads run before the
    /// session reports the state as confirmed.
    pub fn post_state_reads(self, state: &DeviceState) -> Vec<[u8; 2]> {
        match self {
            Self::A3116 => a3116::post_state_reads(state),
            Self::D1202 | Self::D1202C => Vec::new(),
            Self::A3004
            | Self::A3005
            | Self::A3027
            | Self::A3030
            | Self::A3031
            | Self::A3028
            | Self::A3029
            | Self::A3033
            | Self::A3035
            | Self::A3040
            | Self::A3062
            | Self::A3330
            | Self::A3388
            | Self::A3876
            | Self::A3909
            | Self::A3926
            | Self::A3930
            | Self::A3931
            | Self::A3933
            | Self::A3935
            | Self::A3936
            | Self::A3939
            | Self::A3944
            | Self::A3945
            | Self::A3948
            | Self::A3949
            | Self::A3951
            | Self::A3952
            | Self::A3953
            | Self::A3954
            | Self::A3957
            | Self::A3959
            | Self::A3947
            | Self::A3955
            | Self::A3968
            | Self::D1101
            | Self::D1301 => Vec::new(),
        }
    }

    /// Applies one of the extra state reads to the decoded state.
    pub fn apply_state_read(
        self,
        state: &mut DeviceState,
        command: [u8; 2],
        body: &[u8],
    ) -> Result<(), ModelError> {
        match self {
            Self::A3116 => a3116::apply_state_read(state, command, body),
            Self::D1202 | Self::D1202C => Err(ModelError::IncompleteState),
            Self::A3004
            | Self::A3005
            | Self::A3027
            | Self::A3030
            | Self::A3031
            | Self::A3028
            | Self::A3029
            | Self::A3033
            | Self::A3035
            | Self::A3040
            | Self::A3062
            | Self::A3330
            | Self::A3388
            | Self::A3876
            | Self::A3909
            | Self::A3926
            | Self::A3930
            | Self::A3931
            | Self::A3933
            | Self::A3935
            | Self::A3936
            | Self::A3939
            | Self::A3944
            | Self::A3945
            | Self::A3948
            | Self::A3949
            | Self::A3951
            | Self::A3952
            | Self::A3953
            | Self::A3954
            | Self::A3957
            | Self::A3959
            | Self::A3947
            | Self::A3955
            | Self::A3968
            | Self::D1101
            | Self::D1301 => Err(ModelError::IncompleteState),
        }
    }

    fn decode_a3954_state(self, body: &[u8]) -> Result<DeviceState, ModelError> {
        if body.len() < A3954_STATE_LENGTH {
            return Err(ModelError::IncompleteState);
        }
        let battery = BatteryLevels {
            device: None,
            left: battery_percent(body[2], 100, 0)?,
            right: battery_percent(body[3], 100, 0)?,
            case: battery_percent(body[A3954_CASE_BATTERY], 10, 1)?,
        };
        let tws_connected = optional_bool(body[A3954_TWS_CONNECTED]);
        let sound_mode = SoundMode::decode(body[A3954_SOUND_MODE])?;
        // The legacy driver marks the curve unavailable until both earbuds are
        // connected; a write then must be rejected before transmission.
        let (equalizer_left, equalizer_right) = if tws_connected == Some(true) {
            a3954_equalizer_channels(body)
        } else {
            (None, None)
        };
        Ok(DeviceState {
            extended_sound_modes: None,
            anc_personalized_to_ear_canal: None,
            model: self,
            battery,
            battery_charging: None,
            battery_charging_left: Some(battery_charging(body[4])),
            battery_charging_right: Some(battery_charging(body[5])),
            volume: None,
            sound_mode: Some(sound_mode),
            sound_mode_controls: Some(SoundModeControls::A3954(A3954SoundModeControls {
                position: body[A3954_SOUND_MODE + 1],
                airplane_mode: body[A3954_SOUND_MODE + 2],
                wind_noise_suppression: body[A3954_SOUND_MODE + 3] & 1 != 0,
            })),
            equalizer: equalizer_left.or(equalizer_right),
            equalizer_left,
            equalizer_right,
            tws_connected,
            host_device: host_device(body),
            buttons: None,
            family_buttons: a3954_buttons(body),
            touch_tone: None,
            side_tone: None,
            tws_status: None,
            dual_buttons: None,
            ambient_sound_mode_cycle: None,
            gaming_mode: None,
            auto_power_off: a3954_auto_power_off(body),
            case_features: CaseFeatures::decode(&body[A3954_CASE_FEATURES]),
            spatial_audio: a3954_spatial_audio(body),
            sound_leak_compensation: optional_bool(body[A3954_SOUND_LEAK_COMPENSATION]),
            surround_sound: None,
            touch_lock: None,
            case_language: CaseLanguage::decode(body[A3954_CASE_LANGUAGE]),
            easy_chat: EasyChat::from_wire(
                body[A3954_EASY_CHAT_ENABLED],
                body[A3954_EASY_CHAT_WAIT_TIME],
            ),
            air_pressure: Some(AirPressure::from_hundredths(body[A3954_AIR_PRESSURE])),
            press_sensitivity: None,
            ldac: None,
            voice_prompt: None,
            wearing_detection: optional_bool(body[A3954_WEARING_DETECTION]),
            dual_connections: optional_bool(body[A3954_DUAL_CONNECTIONS]),
            listening_mode: None,
            default_listening_mode: None,
            noise_canceling: None,
            sleep_audio: None,
            firmware_device: None,
            firmware_left: FirmwareVersion::parse(&body[6..11])?,
            firmware_right: FirmwareVersion::parse(&body[11..16])?,
            firmware_case: FirmwareVersion::parse(&body[A3954_CASE_FIRMWARE])?,
            settings: SettingsSnapshot {
                ambient_sound_mode_cycle: Some(AmbientSoundModeCycle::decode(
                    body[A3954_AMBIENT_SOUND_MODE_CYCLE],
                )),
                limit_high_volume: a3954_limit_high_volume(body),
                ldac: optional_bool(body[A3954_LDAC]),
                low_battery_prompt: optional_bool(body[A3954_LOW_BATTERY_PROMPT]),
                ..SettingsSnapshot::default()
            },
            paired: None,
        })
    }

    /// Builds the driver's measured equalizer write from a fresh state response.
    ///
    /// The A3062 write echoes the state's hear-id fields with hear-id disabled,
    /// so the requested curve is the one in effect. The A3028 family and the
    /// A3033 write only eight bands and have no hear-id block. The A3004 and
    /// A3005 write the ten-band curve followed by its DRC block. The A3116 needs
    /// two frames and is served by [`Self::equalizer_write_requests`] instead.
    pub fn equalizer_write(
        self,
        setting: EqualizerSetting,
        state: &[u8],
    ) -> Result<EqualizerWrite, ModelError> {
        match self {
            Self::A3004 | Self::A3005 => Ok(EqualizerWrite::new(
                EQUALIZER_WITH_DRC_COMMAND,
                equalizer_with_drc::write_body(setting)?,
            )),
            Self::A3027 | Self::A3030 => Ok(EqualizerWrite::new(
                a3028::A3028_EQUALIZER_COMMAND,
                a3027::equalizer_write_body(setting, state)?,
            )),
            Self::A3028 | Self::A3029 => a3028::equalizer_write(setting, state),
            Self::A3031 => Ok(EqualizerWrite::new(
                a3028::A3028_EQUALIZER_COMMAND,
                a3031::equalizer_write_body(setting, state)?,
            )),
            Self::A3033 => Ok(EqualizerWrite::new(
                a3028::A3028_EQUALIZER_COMMAND,
                a3033::equalizer_write_body(setting)?,
            )),
            Self::A3035 => Ok(EqualizerWrite::new(
                EQUALIZER_COMMAND,
                a3035::equalizer_write_body(setting, state)?,
            )),
            Self::A3040 => Ok(EqualizerWrite::new(
                EQUALIZER_COMMAND,
                a3040::equalizer_write_body(setting, state)?,
            )),
            Self::A3062 => a3062::equalizer_write(setting, state),
            Self::A3909 => a3909::equalizer_write(setting),
            Self::A3926 => a3926::equalizer_write(setting, state),
            Self::A3930 => a3930::equalizer_write(setting, state),
            Self::A3931 | Self::A3935 => Ok(EqualizerWrite::new(
                a3931::EQUALIZER_COMMAND,
                a3931::equalizer_write_body(setting, state)?,
            )),
            Self::A3933 | Self::A3939 => Ok(EqualizerWrite::new(
                a3933::EQUALIZER_COMMAND,
                a3933::equalizer_write_body(setting, state)?,
            )),
            Self::A3936 => dual::equalizer_write(setting, state, &a3936::LAYOUT, true),
            Self::A3951 => a3951::equalizer_write(setting, state),
            Self::A3953 => Ok(EqualizerWrite::new(
                EQUALIZER_COMMAND,
                a3953::equalizer_write_body(setting, state)?,
            )),
            Self::A3957 => Ok(EqualizerWrite::new(
                EQUALIZER_COMMAND,
                a3957::equalizer_write_body(setting, state)?,
            )),
            // The A3952 legacy registration does not force hear-id support, so a
            // state whose age-range byte is absent selects the `03 86` format.
            Self::A3952 => dual::equalizer_write(setting, state, &a3952::LAYOUT, false),
            Self::A3968 => dual::equalizer_write(setting, state, &a3968::LAYOUT, true),
            Self::A3944 => Ok(EqualizerWrite::new(
                EQUALIZER_WITH_DRC_COMMAND,
                a3944::equalizer_write_body(setting, state)?,
            )),
            Self::A3945 => Ok(EqualizerWrite::new(
                a3028::A3028_EQUALIZER_COMMAND,
                a3945::equalizer_write_body(setting, state)?,
            )),
            Self::A3948 => Ok(EqualizerWrite::new(
                EQUALIZER_WITH_DRC_COMMAND,
                a3948::equalizer_write_body(setting, state)?,
            )),
            Self::A3959 => Ok(EqualizerWrite::new(
                EQUALIZER_WITH_DRC_COMMAND,
                a3959::equalizer_write_body(setting, state)?,
            )),
            Self::A3954 => Ok(EqualizerWrite::new(
                EQUALIZER_COMMAND,
                a3954_equalizer_write_body(setting, state)?,
            )),
            Self::A3947 => Ok(EqualizerWrite::new(
                EQUALIZER_COMMAND,
                a3947::equalizer_write_body(setting, state)?,
            )),
            Self::A3955 => Ok(EqualizerWrite::new(
                EQUALIZER_COMMAND,
                a3955::equalizer_write_body(setting, state)?,
            )),
            Self::A3949 => Ok(EqualizerWrite::new(
                a3949::EQUALIZER_COMMAND,
                a3949::equalizer_write_body(setting, state)?,
            )),
            Self::D1202 | Self::D1202C => Ok(EqualizerWrite::new(
                D1202_EQUALIZER_COMMAND,
                d1202::equalizer_write_body(setting, state)?,
            )),
            Self::A3116 | Self::D1301 => Err(ModelError::InvalidEqualizerWrite),
            Self::A3330 | Self::A3388 | Self::A3876 | Self::D1101 => Ok(EqualizerWrite::new(
                self.equalizer_command(),
                dual_with_peers::equalizer_write_body(self, setting)?,
            )),
        }
    }

    /// Builds the model's measured equalizer wire body.
    ///
    /// This is the body-only view of [`Self::equalizer_write`] used by the
    /// model-level tests.
    pub fn equalizer_write_body(
        self,
        setting: EqualizerSetting,
        state: &[u8],
    ) -> Result<Vec<u8>, ModelError> {
        self.equalizer_write(setting, state)
            .map(|write| write.into_parts().1)
    }
}

/// Implemented operations exposed by a model driver.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Capabilities {
    /// The session can confirm writes of the sound mode and its scale position.
    pub positioned_sound_mode_write: bool,
    /// The session can confirm writes of the ambient mode without a scale position.
    pub ambient_sound_mode_write: bool,
    /// The session can confirm a noise-canceling sub-mode change of the shared
    /// four-byte ambient block, including the legacy ordered workaround.
    pub ambient_noise_canceling_mode_write: bool,
    /// The session can confirm a transparency sub-mode change of the shared
    /// four-byte ambient block.
    pub ambient_transparency_mode_write: bool,
    /// The session can confirm writes of the equalizer curve.
    pub equalizer_write: bool,
    /// The session can confirm writes of the gaming-mode flag.
    pub gaming_mode_write: bool,
    /// The session can confirm writes of the auto power off value.
    pub auto_power_off_write: bool,
    /// The state reports a charging-case battery level.
    pub case_battery: bool,
    /// The session can confirm writes of the reported volume.
    pub volume_write: bool,
    /// The session can confirm writes of the voice prompt flag.
    pub voice_prompt_write: bool,
    /// The session can accept the power off action.
    pub power_off: bool,
    /// The session can confirm a per-button action write.
    pub button_configuration_write: bool,
    /// The session can confirm a call-button action write of the A3330's
    /// second action table (`04 87`).
    pub call_button_configuration_write: bool,
    /// The session can confirm writes of the buttons-enabled flag.
    pub buttons_enabled_write: bool,
    /// The session can confirm the single double-press configuration byte the
    /// A3035/A3040 family reports. Other button models keep per-button state.
    pub button_double_press_write: bool,
    /// The session can request the reset-buttons action.
    pub button_reset: bool,
    /// The state reports the colorful-light settings.
    pub colorful_lights: bool,
    /// The session can confirm writes of the colorful-light settings.
    pub colorful_lights_write: bool,
    /// The state reports a volume balance value.
    pub volume_balance: bool,
    /// The session can confirm writes of the volume balance.
    pub volume_balance_write: bool,
    /// The session can confirm writes of the ambient sound mode cycle flags.
    pub ambient_sound_mode_cycle_write: bool,
    /// The session can confirm writes of the high-volume limiter.
    pub limit_high_volume_write: bool,
    /// The session can confirm writes of the wearing-detection flag.
    pub wearing_detection_write: bool,
    /// The session can confirm writes of the touch-tone flag.
    pub touch_tone_write: bool,
    /// The session can confirm writes of the dual-connections enabled flag.
    pub dual_connections_write: bool,
    /// The session can read the masked dual-connections peer list.
    pub dual_connections_peer_read: bool,
    /// The session can forget a peer and confirm it from a fresh list read.
    pub dual_connections_peer_forget: bool,
    /// The session can connect and disconnect a peer and confirm the action
    /// from the peer's flag on a fresh list read.
    ///
    /// The A3062, A3953, A3954 and A3957 admit these actions: their legacy
    /// drivers send `0B 81`/`0B 82` without waiting for a response, so the
    /// session confirms the action by re-reading the list and checking the
    /// addressed peer's connection flag. Every other peer-list model keeps
    /// rejecting the actions until the contract is confirmed on its own firmware.
    pub dual_connections_peer_connect: bool,
    /// The session can confirm writes of the LDAC flag.
    pub ldac_write: bool,
    /// The session can confirm writes of the auto play/pause flag.
    pub auto_play_pause_write: bool,
    /// The session can confirm writes of the battery notice flag.
    pub battery_alert_write: bool,
    /// The session can confirm writes of the low battery prompt flag.
    pub low_battery_prompt_write: bool,
    /// The session can confirm writes of the wearing-tone flag.
    pub wearing_tone_write: bool,
    /// The session can confirm writes of the A3953 ambient sound prompt flag.
    pub ambient_sound_prompt_write: bool,
    /// The session can confirm writes of the Dolby Audio flag.
    pub dolby_audio_write: bool,
    /// The session can confirm writes of the side tone flag.
    pub side_tone_write: bool,
    /// The session can confirm writes of the spatial-audio controls.
    pub spatial_audio_write: bool,
    /// The session can confirm writes of the spatial-audio content profile.
    pub spatial_audio_content_write: bool,
    /// The session can confirm a spatial-audio playback-mode change.
    ///
    /// The A3953/A3954 write the content profile with their own command; the
    /// D1202 family carries the mode in the same `10 81` frame that enables or
    /// disables the effect, so both write paths can confirm the reported mode.
    pub spatial_audio_mode_write: bool,
    /// The session can confirm writes of the case-feature toggles.
    pub case_features_write: bool,
    /// The session can confirm writes of the sound leak compensation flag.
    pub sound_leak_compensation_write: bool,
    /// The session can confirm writes of the surround sound flag.
    pub surround_sound_write: bool,
    /// The session can confirm writes of the touch lock flag.
    pub touch_lock_write: bool,
    /// The session can confirm writes of the case language.
    pub case_language_write: bool,
    /// The session can confirm writes of the Easy Chat enable flag and wait time.
    pub easy_chat_write: bool,
    /// The session can confirm writes of the earbud press sensitivity.
    pub press_sensitivity_write: bool,
    /// The session can accept writes of a value the state does not report.
    pub immersive_experience_write: bool,
    /// The session can confirm writes of the extended sound-mode sub-modes.
    pub extended_sound_mode_write: bool,
    /// The session can confirm the P40i ear-canal ANC write from the state.
    pub anc_personalized_to_ear_canal_write: bool,
    /// The state reports a per-button enabled flag before the action byte.
    pub button_enabled_flags: bool,
    /// The session can confirm writes of the current listening mode.
    pub listening_mode_write: bool,
    /// The session can confirm writes of the default listening mode.
    pub default_listening_mode_write: bool,
    /// The session can confirm writes of the noise canceling flag.
    pub noise_canceling_write: bool,
    /// The session can confirm writes of the post-sleep audio action.
    pub post_sleep_audio_write: bool,
    /// The session can confirm writes of the auto-switch-once-asleep flag.
    pub auto_switch_once_asleep_write: bool,
    /// The session can confirm writes of the D1301 listening-mode prompt flag.
    pub listening_mode_prompt_write: bool,
    /// The session can confirm writes of the D1301 noise-canceling prompt flag.
    pub noise_canceling_prompt_write: bool,
    /// The session can confirm writes of the D1301 incoming-calls flag.
    pub incoming_calls_during_bluetooth_mode_write: bool,
    /// The session can confirm writes of the D1301 auto-power-off prompt flag.
    pub auto_power_off_prompt_write: bool,
    /// The session can read and rewrite the auto-stop timer report.
    pub auto_stop_timer: bool,
    /// The session can read and rewrite the alarm list.
    pub alarms: bool,
}

/// Case toggles carried by one A3954 case-feature write.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CaseFeatures {
    /// Atmospheric pressure detection during descent.
    pub atmospheric: bool,
    /// Remote camera shutter from the case.
    pub remote_camera: bool,
    /// Find-my-device ringing from the case.
    pub find_device: bool,
    /// Spatial audio controlled from the case.
    pub case_spatial_audio: bool,
}

impl CaseFeatures {
    /// Encodes a `07 87` write, whose barometer flag follows the other three.
    pub const fn bytes(self) -> [u8; 4] {
        [
            self.remote_camera as u8,
            self.find_device as u8,
            self.case_spatial_audio as u8,
            self.atmospheric as u8,
        ]
    }

    /// Reads the state reply, which carries the barometer flag first.
    fn decode(body: &[u8]) -> Option<Self> {
        let [
            atmospheric @ 0..=1,
            remote_camera @ 0..=1,
            find_device @ 0..=1,
            case_spatial_audio @ 0..=1,
        ] = body
        else {
            return None;
        };
        Some(Self {
            atmospheric: *atmospheric == 1,
            remote_camera: *remote_camera == 1,
            find_device: *find_device == 1,
            case_spatial_audio: *case_spatial_audio == 1,
        })
    }
}

/// Language of the A3954 charging case prompts.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CaseLanguage {
    /// Japanese.
    #[default]
    Japanese,
    /// English.
    English,
    /// Chinese.
    Chinese,
}

impl CaseLanguage {
    /// The measured value for a valid wire byte.
    const fn decode(byte: u8) -> Option<Self> {
        match byte {
            0 => Some(Self::Japanese),
            1 => Some(Self::English),
            2 => Some(Self::Chinese),
            _ => None,
        }
    }

    const fn wire(self) -> u8 {
        match self {
            Self::Japanese => 0,
            Self::English => 1,
            Self::Chinese => 2,
        }
    }

    /// Returns the stable identifier.
    pub const fn code(self) -> &'static str {
        match self {
            Self::Japanese => "Japanese",
            Self::English => "English",
            Self::Chinese => "Chinese",
        }
    }
}

/// Atmospheric pressure reported by the A3954 charging case.
///
/// The legacy driver decodes one byte and displays it as hundredths of a
/// standard atmosphere (`AirPressure::Display`, `x-standard-atmospheres`), so
/// the byte is not a percentage: `0x62` is `0.98 Atm`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AirPressure(u8);

impl AirPressure {
    /// Wraps the raw hundredths reading, as the legacy parser does.
    pub const fn from_hundredths(hundredths: u8) -> Self {
        Self(hundredths)
    }

    /// The raw hundredths reading.
    pub const fn hundredths(self) -> u8 {
        self.0
    }
}

impl std::fmt::Display for AirPressure {
    /// Formats the value the way the legacy structure does, e.g. `0.98`.
    ///
    /// The legacy formatter does not pad the fractional part (`1.0` for one
    /// atmosphere), so this keeps the same output.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}.{}", self.0 / 100, self.0 % 100)
    }
}

/// The wait time the A3954 Easy Chat keeps listening.
///
/// The legacy enum registers three wire values and has no separate read for
/// them; the measured state carries the same code at body offset 158.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EasyChatWaitTime {
    /// Five seconds.
    FiveSeconds,
    /// Ten seconds.
    TenSeconds,
    /// Fifteen seconds.
    FifteenSeconds,
}

impl EasyChatWaitTime {
    /// The measured wire code.
    pub const fn wire(self) -> u8 {
        match self {
            Self::FiveSeconds => 0,
            Self::TenSeconds => 1,
            Self::FifteenSeconds => 2,
        }
    }

    /// The wait time of a measured wire code; an unknown code has no value.
    pub const fn from_wire(byte: u8) -> Option<Self> {
        match byte {
            0 => Some(Self::FiveSeconds),
            1 => Some(Self::TenSeconds),
            2 => Some(Self::FifteenSeconds),
            _ => None,
        }
    }

    /// The wait time in seconds, for consumers that publish a scalar.
    pub const fn seconds(self) -> u8 {
        match self {
            Self::FiveSeconds => 5,
            Self::TenSeconds => 10,
            Self::FifteenSeconds => 15,
        }
    }
}

/// Easy Chat state of the measured A3954 layout.
///
/// The two fields come from two separate state bytes, and the legacy state
/// modifier writes both together, so a one-field change keeps the other
/// reported value.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EasyChat {
    /// Whether Easy Chat is enabled.
    pub enabled: bool,
    /// How long the earbuds keep listening for the wake phrase.
    pub wait_time: EasyChatWaitTime,
}

impl EasyChat {
    /// Reads both measured bytes; an unrecognized code makes the field unknown.
    pub fn from_wire(enabled: u8, wait_time: u8) -> Option<Self> {
        let enabled = optional_bool(enabled)?;
        let wait_time = EasyChatWaitTime::from_wire(wait_time)?;
        Some(Self { enabled, wait_time })
    }
}

/// One Easy Chat field changed against the reported current value.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EasyChatSetting {
    /// Enable or disable Easy Chat.
    Enabled(bool),
    /// Change the wait time.
    WaitTime(EasyChatWaitTime),
}

impl EasyChatSetting {
    /// The whole Easy Chat value a read-back must report after this change.
    pub const fn expected(self, current: EasyChat) -> EasyChat {
        match self {
            Self::Enabled(enabled) => EasyChat { enabled, ..current },
            Self::WaitTime(wait_time) => EasyChat {
                wait_time,
                ..current
            },
        }
    }

    /// The `10 9D` body: both fields, with the changed one applied.
    pub const fn write_body(self, current: EasyChat) -> [u8; 2] {
        let expected = self.expected(current);
        [
            if expected.enabled { 1 } else { 0 },
            expected.wait_time.wire(),
        ]
    }
}

/// The side of the pair that hosts the current connection.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HostDevice {
    /// The left earbud.
    Left,
    /// The right earbud.
    Right,
}

impl HostDevice {
    /// Returns the stable CLI identifier.
    pub const fn code(self) -> &'static str {
        match self {
            Self::Left => "Left",
            Self::Right => "Right",
        }
    }
}

/// The measured TWS status of a paired or dual-battery state.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TwsStatus {
    /// Whether the earbuds are connected to each other.
    ///
    /// `None` when the state reports a byte outside the measured values: an
    /// unknown byte is not a confirmed disconnection. This mirrors
    /// [`DeviceState::tws_connected`].
    pub connected: Option<bool>,
    /// The side that hosts the connection.
    pub host: HostDevice,
}

impl TwsStatus {
    /// Whether the left earbud hosts the connection.
    pub const fn host_is_left(self) -> bool {
        matches!(self.host, HostDevice::Left)
    }
}

/// Colorful-light mode of a model that reports the light settings.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ColorfulLightsMode {
    /// A steady light.
    LightOn,
    /// A breathing effect.
    Breathing,
    /// A flashing effect.
    Flash,
    /// The light follows the music.
    MusicFollows,
}

impl ColorfulLightsMode {
    /// Decodes a measured mode byte. An unrecognized byte stays unknown instead
    /// of being reported as a confirmed mode.
    fn decode(byte: u8) -> Option<Self> {
        match byte {
            0 => Some(Self::LightOn),
            1 => Some(Self::Breathing),
            2 => Some(Self::Flash),
            3 => Some(Self::MusicFollows),
            _ => None,
        }
    }

    /// Encodes the mode byte of the legacy builder.
    pub const fn wire(self) -> u8 {
        match self {
            Self::LightOn => 0,
            Self::Breathing => 1,
            Self::Flash => 2,
            Self::MusicFollows => 3,
        }
    }

    /// Returns the stable CLI identifier.
    pub const fn code(self) -> &'static str {
        match self {
            Self::LightOn => "LightOn",
            Self::Breathing => "Breathing",
            Self::Flash => "Flash",
            Self::MusicFollows => "MusicFollows",
        }
    }
}

/// Color reported by the colorful-light settings.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RgbColor {
    /// Red channel.
    pub red: u8,
    /// Green channel.
    pub green: u8,
    /// Blue channel.
    pub blue: u8,
}

/// Colorful-light settings reported by the A3876 state.
///
/// Every field is `None` when the measured byte is outside the values the
/// legacy structures recognize; an unknown byte is not a confirmed value and
/// does not confirm a write.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ColorfulLights {
    /// Whether the lights are enabled.
    pub enabled: Option<bool>,
    /// Brightness on the model's one-to-ten scale.
    pub brightness: Option<u8>,
    /// Inactivity period before the lights turn off, in minutes.
    pub auto_lights_off_minutes: Option<u8>,
    /// Selected light mode.
    pub mode: Option<ColorfulLightsMode>,
    /// Selected color.
    pub color: RgbColor,
}

/// Number of (side, gesture) pairs a paired button configuration can carry.
pub const BUTTON_GESTURES: usize = 8;

pub(crate) const fn button_index(button: Button, gesture: Gesture) -> usize {
    (gesture as usize) * 2 + (button as usize)
}

/// Reported action state of one paired-layout button gesture.
///
/// The legacy layouts pack the connected and disconnected TWS action ids into
/// one byte, and the `0xF` half marks the gesture as disabled. Both halves must
/// carry a known id or the disabled marker for the entry to be decoded.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PairedButtonStatus {
    raw: u8,
    connected: Option<u8>,
    disconnected: Option<u8>,
}

impl PairedButtonStatus {
    pub(crate) const fn new(raw: u8, connected: Option<u8>, disconnected: Option<u8>) -> Self {
        Self {
            raw,
            connected,
            disconnected,
        }
    }

    /// The raw action byte with both TWS halves, used to keep the untouched half.
    pub const fn raw(self) -> u8 {
        self.raw
    }

    /// The action id for the reported TWS connection, or none for the disabled
    /// `0xF` marker.
    pub const fn action(self, tws_connected: bool) -> Option<u8> {
        if tws_connected {
            self.connected
        } else {
            self.disconnected
        }
    }
}

/// Decoded per-gesture button actions of one paired state response.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PairedButtonConfiguration {
    statuses: [Option<PairedButtonStatus>; BUTTON_GESTURES],
}

impl PairedButtonConfiguration {
    pub(crate) fn new(statuses: [Option<PairedButtonStatus>; BUTTON_GESTURES]) -> Self {
        Self { statuses }
    }

    /// The reported status of one side and gesture.
    ///
    /// `None` means the model does not report that gesture or that the measured
    /// byte carries an action id outside the model's table; neither confirms a
    /// write.
    pub fn status(self, button: Button, gesture: Gesture) -> Option<PairedButtonStatus> {
        self.statuses[button_index(button, gesture)]
    }
}

/// A paired-layout button action write and the half a read-back must report.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PairedButtonWrite {
    body: [u8; 3],
    expected: PairedButtonExpectation,
}

impl PairedButtonWrite {
    /// The write body: the side, the button id and the packed action byte.
    ///
    /// The command is the model's own: `04 81` for the main table and `04 87`
    /// for the A3330 call-button table.
    pub const fn body(self) -> [u8; 3] {
        self.body
    }

    /// The half of the action byte a read-back must report.
    pub const fn expected(self) -> PairedButtonExpectation {
        self.expected
    }
}

/// Which legacy button table of a paired state a write addresses.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PairedButtonTable {
    /// The `04 81` table every paired model registers.
    Standard,
    /// The A3330 `04 87` call-button table.
    Call,
}

impl PairedButtonTable {
    fn configuration(self, paired: PairedState) -> Option<PairedButtonConfiguration> {
        match self {
            Self::Standard => paired.buttons,
            Self::Call => paired.call_buttons,
        }
    }
}

/// The action half of a paired-layout button write a fresh read-back must
/// report.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PairedButtonExpectation {
    button: Button,
    gesture: Gesture,
    tws_connected: bool,
    action: Option<u8>,
    table: PairedButtonTable,
}

impl PairedButtonExpectation {
    /// Whether the write selected the connected half of the TWS action byte.
    pub const fn tws_connected(self) -> bool {
        self.tws_connected
    }

    /// The action reported by the changed half of a fresh state, if any.
    pub fn observed(self, state: DeviceState) -> Option<Option<u8>> {
        let paired = state.paired?;
        let status = self
            .table
            .configuration(paired)?
            .status(self.button, self.gesture)?;
        Some(status.action(self.tws_connected))
    }

    /// Whether the state reports the requested action in the changed half.
    ///
    /// Only the half selected when the write was built is compared, so a TWS
    /// change between the write and its read-back cannot confirm another half.
    pub fn matches(self, state: DeviceState) -> bool {
        self.observed(state) == Some(self.action)
    }
}

/// One colorful-light field write of the A3876.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ColorfulLightsSetting {
    /// Enable or disable the lights.
    Enabled(bool),
    /// Set the brightness on the model's one-to-ten scale.
    Brightness(u8),
    /// Set the inactivity period before the lights turn off, in minutes.
    AutoLightsOffMinutes(u8),
    /// Select the light mode.
    Mode(ColorfulLightsMode),
    /// Select the light color.
    Color(RgbColor),
}

impl ColorfulLightsSetting {
    /// The wire command of the legacy builder for this field.
    pub const fn command(self) -> [u8; 2] {
        match self {
            Self::Enabled(_) => COLORFUL_LIGHTS_ENABLED_COMMAND,
            Self::Brightness(_) => COLORFUL_LIGHTS_BRIGHTNESS_COMMAND,
            Self::AutoLightsOffMinutes(_) => COLORFUL_LIGHTS_AUTO_OFF_COMMAND,
            Self::Mode(_) => COLORFUL_LIGHTS_MODE_COMMAND,
            Self::Color(_) => COLORFUL_LIGHTS_COLOR_COMMAND,
        }
    }
}

/// The wire body and the value that confirms a colorful-light write.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ColorfulLightsWrite {
    body: [u8; 3],
    len: u8,
    expected: ColorfulLightsSetting,
}

impl ColorfulLightsWrite {
    pub(crate) const fn new(body: [u8; 3], len: u8, expected: ColorfulLightsSetting) -> Self {
        Self {
            body,
            len,
            expected,
        }
    }

    /// The body of the legacy builder for the written field.
    pub fn body(&self) -> &[u8] {
        &self.body[..usize::from(self.len)]
    }

    /// The field value a fresh state response must report.
    pub const fn expected(&self) -> ColorfulLightsSetting {
        self.expected
    }

    /// Whether the state reports the written field with the requested value.
    pub fn matches(&self, state: DeviceState) -> bool {
        self.observed(state) == Some(self.expected)
    }

    /// The field value the read-back reported, when it is a recognized value.
    pub fn observed(&self, state: DeviceState) -> Option<ColorfulLightsSetting> {
        let lights = state.paired?.colorful_lights?;
        match self.expected {
            ColorfulLightsSetting::Enabled(_) => lights.enabled.map(ColorfulLightsSetting::Enabled),
            ColorfulLightsSetting::Brightness(_) => {
                lights.brightness.map(ColorfulLightsSetting::Brightness)
            }
            ColorfulLightsSetting::AutoLightsOffMinutes(_) => lights
                .auto_lights_off_minutes
                .map(ColorfulLightsSetting::AutoLightsOffMinutes),
            ColorfulLightsSetting::Mode(_) => lights.mode.map(ColorfulLightsSetting::Mode),
            ColorfulLightsSetting::Color(_) => Some(ColorfulLightsSetting::Color(lights.color)),
        }
    }
}

/// The wire body and the value that confirms a volume-balance write.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct VolumeBalanceWrite {
    body: [u8; 1],
    expected: i8,
}

impl VolumeBalanceWrite {
    /// The `10 8C` body.
    pub const fn body(self) -> [u8; 1] {
        self.body
    }

    /// The balance a fresh state response must report.
    pub const fn expected(self) -> i8 {
        self.expected
    }

    /// Whether the state reports the requested balance.
    pub fn matches(self, state: DeviceState) -> bool {
        self.observed(state) == Some(self.expected)
    }

    /// The balance the read-back reported, when it is a recognized value.
    pub fn observed(self, state: DeviceState) -> Option<i8> {
        state.paired?.volume_balance
    }
}

/// Read-only settings reported by the paired state layouts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PairedState {
    /// TWS connection status.
    pub tws: TwsStatus,
    /// Whether the button controls are enabled, when the model reports them.
    pub buttons_enabled: Option<bool>,
    /// Per-gesture button actions, when the model reports its action block.
    pub buttons: Option<PairedButtonConfiguration>,
    /// Per-gesture call-button actions, when the model registers a second table
    /// (the A3330). The entries are the same side and gesture pair as the main
    /// table, so they are kept in a separate configuration.
    pub call_buttons: Option<PairedButtonConfiguration>,
    /// Whether LDAC is enabled, when the model reports the flag.
    pub ldac: Option<bool>,
    /// Colorful-light settings, when the model reports them.
    pub colorful_lights: Option<ColorfulLights>,
    /// Volume balance, when the model reports it.
    pub volume_balance: Option<i8>,
    /// Low battery prompt, when the model reports it.
    pub low_battery_prompt: Option<bool>,
    /// Touch tone, when the model reports it.
    pub touch_tone: Option<bool>,
    /// Voice prompt, when the model reports it.
    pub voice_prompt: Option<bool>,
    /// Whether multipoint connections are enabled, when the model reports it.
    pub dual_connections_enabled: Option<bool>,
}

/// One field of a model's managed sound-mode block that the session can write.
///
/// The packed A3035/A3040/A3062 block and the D1202 family's seven-byte block
/// carry their sub-modes as bytes the legacy registrations expose as settings.
/// The catalog translates one setting value into one of these fields, and the
/// session writes the whole `06 81` body from the confirmed state.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ManagedSoundModeField {
    /// The manual noise-canceling strength, 1..=5.
    ManualNoiseCanceling,
    /// The read-only adaptive noise-canceling level.
    AdaptiveNoiseCancelingLevel,
    /// The manual transparency strength, 1..=5.
    ManualTransparency,
    /// The noise-canceling sub-mode byte of the model's own enum.
    NoiseCancelingMode,
    /// The transparency sub-mode byte of the model's own enum.
    TransparencyMode,
    /// Whether wind-noise suppression is enabled.
    WindNoiseSuppression,
    /// The multi-scene sub-mode byte of the model's own enum.
    MultiSceneNoiseCanceling,
    /// Whether real-time adaptive noise canceling is enabled.
    RealTimeAdaptiveNoiseCanceling,
}

impl ManagedSoundModeField {
    /// The stable code of the field, used in the evidence and the catalog.
    pub const fn code(self) -> &'static str {
        match self {
            Self::ManualNoiseCanceling => "manualNoiseCanceling",
            Self::AdaptiveNoiseCancelingLevel => "adaptiveNoiseCanceling",
            Self::ManualTransparency => "manualTransparency",
            Self::NoiseCancelingMode => "noiseCancelingMode",
            Self::TransparencyMode => "transparencyMode",
            Self::WindNoiseSuppression => "windNoiseSuppression",
            Self::MultiSceneNoiseCanceling => "multiSceneNoiseCanceling",
            Self::RealTimeAdaptiveNoiseCanceling => "realTimeAdaptiveNoiseCanceling",
        }
    }
}

/// One requested value of a managed sound-mode field.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ManagedSoundModeWrite {
    /// The field to change.
    pub field: ManagedSoundModeField,
    /// The requested wire value; booleans are `0`/`1`.
    pub value: u8,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SoundModeControls {
    A3004([u8; 3]),
    /// The shared four-byte ambient block of the A3028, A3029, A3931, A3933,
    /// A3935 and A3939 families.
    Ambient([u8; 3]),
    A3035([u8; 4]),
    A3040([u8; 5]),
    A3062([u8; 5]),
    /// The six-byte sound-mode block of the A3953 Liberty state.
    A3953([u8; 6]),
    /// The seven-byte sound-mode block of the A3957 Liberty state.
    A3957([u8; 7]),
    /// The six-byte sound-mode block of a dual-battery model, as reported.
    Dual([u8; 6]),
    SeparateIdentity([u8; 4]),
    A3954(A3954SoundModeControls),
    A3959(a3959::A3959SoundModes),
    /// The seven-byte sound-mode block of the D1202 family.
    D1202([u8; 7]),
}

/// A validated equalizer write for one model.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EqualizerWrite {
    command: [u8; 2],
    body: Vec<u8>,
}

impl EqualizerWrite {
    pub(crate) fn new(command: [u8; 2], body: Vec<u8>) -> Self {
        Self { command, body }
    }

    /// The wire command selected for this write.
    pub const fn command(&self) -> [u8; 2] {
        self.command
    }

    /// The wire body of the write.
    pub fn body(&self) -> &[u8] {
        &self.body
    }

    /// Consumes the write into its command and body.
    pub fn into_parts(self) -> ([u8; 2], Vec<u8>) {
        (self.command, self.body)
    }
}

/// Firmware versions read from a separate `01 05` identity response.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct IdentityFirmware {
    /// Left earbud firmware, when the response reports it.
    pub left: Option<FirmwareVersion>,
    /// Right earbud firmware, when the response reports it.
    pub right: Option<FirmwareVersion>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct A3954SoundModeControls {
    position: u8,
    airplane_mode: u8,
    wind_noise_suppression: bool,
}

/// State reported by the device through its state response.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DeviceState {
    /// Driver that decoded the response.
    pub model: ModelDriver,
    /// Reported battery percentages.
    pub battery: BatteryLevels,
    /// Whether the battery is charging, when the model reports it as one flag.
    pub battery_charging: Option<bool>,
    /// Whether the left earbud is charging, when the model reports per-side flags.
    pub battery_charging_left: Option<bool>,
    /// Whether the right earbud is charging, when the model reports per-side flags.
    pub battery_charging_right: Option<bool>,
    /// The reported volume, when it is part of the state response.
    pub volume: Option<u8>,
    /// Current sound mode, if the device reports one for the pilot.
    pub sound_mode: Option<SoundMode>,
    sound_mode_controls: Option<SoundModeControls>,
    /// The first confirmed equalizer curve, kept for clients that show one channel.
    pub equalizer: Option<EqualizerSetting>,
    /// The reported equalizer curve of the first channel, if the state carries one.
    pub equalizer_left: Option<EqualizerSetting>,
    /// The reported equalizer curve of the second channel, if the state carries one.
    pub equalizer_right: Option<EqualizerSetting>,
    /// Whether both earbuds are connected, when the model reports a TWS status.
    pub tws_connected: Option<bool>,
    /// The earbud that leads the TWS connection, when the model reports it.
    ///
    /// The legacy TWS information exposes the host device read-only; no setting
    /// writes it.
    pub host_device: Option<HostDevice>,
    /// The reported per-button configuration, when the model reports one.
    pub buttons: Option<ButtonConfiguration>,
    /// The reported per-button configuration of the family's shared layout.
    ///
    /// The A3944/A3945/A3948/A3959 registration models each button as one
    /// press kind instead of the earbud-side plus gesture pair, so the two
    /// layouts keep separate types and fields.
    pub family_buttons: Option<FamilyButtonConfiguration>,
    /// Whether the touch-tone flag is on, when the model reports it.
    pub touch_tone: Option<bool>,
    /// Whether the side tone is enabled, when the state reports the flag.
    ///
    /// Read-only: the legacy driver of the model parses the byte but registers
    /// no side-tone setting and has no write body, so the operation stays a
    /// documented gap rather than an invented write.
    pub side_tone: Option<bool>,
    /// TWS status of a dual-battery device, if it reports one.
    pub tws_status: Option<TwsStatus>,
    /// The TWS-aware button block of a dual-battery device, if the state carries one.
    pub dual_buttons: Option<DualButtonConfiguration>,
    /// How a dual-battery model stores its ambient sound mode cycle, if reported.
    pub ambient_sound_mode_cycle: Option<AmbientSoundModeCycleState>,
    /// Whether gaming mode is on, when the device reports a recognized flag.
    pub gaming_mode: Option<bool>,
    /// The reported auto power off value, when the state carries extra fields.
    pub auto_power_off: Option<AutoPowerOff>,
    /// The reported case-feature toggles, if the state carries them.
    pub case_features: Option<CaseFeatures>,
    /// The reported spatial-audio controls, when the state carries them.
    pub spatial_audio: Option<SpatialAudioState>,
    /// Whether sound leak compensation is on, if the state reports the flag.
    pub sound_leak_compensation: Option<bool>,
    /// Whether surround sound is on, if the state reports the shared flag.
    pub surround_sound: Option<bool>,
    /// Whether the touch controls are locked, if the state reports the flag.
    pub touch_lock: Option<bool>,
    /// The reported case language, if the state carries it.
    pub case_language: Option<CaseLanguage>,
    /// The reported Easy Chat enable flag and wait time, if the state carries
    /// recognized values.
    pub easy_chat: Option<EasyChat>,
    /// The reported atmospheric pressure, if the state carries the reading.
    ///
    /// Read-only: the legacy air-pressure module registers only an information
    /// value and rejects every write.
    pub air_pressure: Option<AirPressure>,
    /// The reported earbud press sensitivity, when the state carries a
    /// recognized value.
    pub press_sensitivity: Option<u8>,
    /// The separately reported LDAC flag, when the model reads it.
    pub ldac: Option<bool>,
    /// Whether voice prompts are enabled, when the model exposes the targeted flag.
    pub voice_prompt: Option<bool>,
    /// Whether wearing detection is enabled, when the state reports a recognized
    /// flag.
    pub wearing_detection: Option<bool>,
    /// Whether dual connections are enabled, when the state reports a recognized
    /// flag.
    ///
    /// Models of the A3035/A3040 family report the same flag inside
    /// [`SettingsSnapshot::dual_connections`]; [`Self::dual_connections_enabled`]
    /// reads either representation so the session has one answer for the family.
    pub dual_connections: Option<bool>,
    /// The decoded extended sound-mode block of the Liberty 4 NC and P40i.
    pub extended_sound_modes: Option<ExtendedSoundModes>,
    /// The reported ear-canal ANC flag of the P40i, when the state carries it.
    pub anc_personalized_to_ear_canal: Option<bool>,
    /// The current listening mode, when the model reports one.
    pub listening_mode: Option<ListeningMode>,
    /// The listening mode selected on power-on, when the model reports one.
    pub default_listening_mode: Option<ListeningMode>,
    /// The reported noise canceling flag, when the model reports one.
    pub noise_canceling: Option<bool>,
    /// The reported post-sleep audio behavior, when the model reports one.
    pub sleep_audio: Option<SleepAudio>,
    /// The firmware of a device with a single battery, if reported.
    pub firmware_device: Option<FirmwareVersion>,
    /// Left earbud firmware, if reported.
    pub firmware_left: Option<FirmwareVersion>,
    /// Right earbud firmware, if reported.
    pub firmware_right: Option<FirmwareVersion>,
    /// Charging-case firmware, if reported.
    pub firmware_case: Option<FirmwareVersion>,
    /// Additional settings the model's state reports.
    pub settings: SettingsSnapshot,
    /// Read-only paired-model settings, when the model reports them.
    pub paired: Option<PairedState>,
}

impl DeviceState {
    /// Returns the state with the firmware read from a separate identity body.
    pub fn with_identity_firmware(mut self, firmware: IdentityFirmware) -> Self {
        self.firmware_left = firmware.left;
        self.firmware_right = firmware.right;
        self
    }

    /// Returns the state with the separately reported LDAC flag.
    pub fn with_ldac(mut self, ldac: bool) -> Self {
        self.ldac = Some(ldac);
        self
    }

    /// Builds the eight-byte ambient-mode write of the D1202 family.
    ///
    /// The family echoes its seven measured controls and replaces only the
    /// ambient-mode byte, so the write needs a state that carries them.
    pub fn d1202_sound_mode_write(self, mode: SoundMode) -> Result<[u8; 8], ModelError> {
        let Some(SoundModeControls::D1202(controls)) = self.sound_mode_controls else {
            return Err(ModelError::InvalidSoundModeWrite);
        };
        d1202::ambient_sound_mode_write(mode, controls)
    }

    /// Builds the spatial-audio requests for a model that reports the controls.
    ///
    /// Both measured models carry the same three controls, but not the same
    /// write path: the A3953 writes them with `10 81`, while the A3954 turns
    /// spatial audio off by resending the equalizer configuration, which
    /// carries no control. A request that changes a control while disabling
    /// therefore resolves to the enable frame first and the disable frame after
    /// it; the last frame's expected controls are the final read-back.
    pub fn spatial_audio_commands(
        self,
        write: SpatialAudioWrite,
        raw_state: &[u8],
    ) -> Result<Vec<SpatialAudioCommand>, ModelError> {
        if !self.model.capabilities().spatial_audio_write {
            return Err(ModelError::InvalidSpatialAudioWrite);
        }
        let current = self
            .spatial_audio
            .ok_or(ModelError::InvalidSpatialAudioWrite)?;
        let requested = SpatialAudioState {
            enabled: write.enabled,
            mode: write.mode.unwrap_or(current.mode),
            music_mode: write.music_mode.or(current.music_mode),
        };
        if !self.model.spatial_audio_modes().contains(&requested.mode) {
            return Err(ModelError::InvalidSpatialAudioWrite);
        }
        match self.model {
            ModelDriver::A3953 => Ok(vec![a3953::spatial_audio_command(requested)?]),
            ModelDriver::A3954 => self.a3954_spatial_audio_commands(requested, current, raw_state),
            ModelDriver::D1202 | ModelDriver::D1202C => {
                // The family has no stage variant: a tracking request is a typed
                // refusal rather than a write the state could not confirm.
                if requested.music_mode.is_some() {
                    return Err(ModelError::InvalidSpatialAudioWrite);
                }
                d1202::spatial_audio_commands(write, &self, raw_state)
            }
            _ => Err(ModelError::InvalidSpatialAudioWrite),
        }
    }

    /// Resolves one A3954 spatial-audio request to its measured frames.
    ///
    /// Enabling is one `10 81` write. Disabling is the legacy state modifier
    /// that resends the state's equalizer configuration, so it needs the raw
    /// response and a confirmed curve; a request that also changes a control
    /// first enables with the requested controls.
    fn a3954_spatial_audio_commands(
        self,
        requested: SpatialAudioState,
        current: SpatialAudioState,
        raw_state: &[u8],
    ) -> Result<Vec<SpatialAudioCommand>, ModelError> {
        if requested.enabled {
            return Ok(vec![a3954_spatial_audio_enable_command(requested)]);
        }
        // The disable frame carries no control, so a request that also changes
        // one first sends the enable command with every requested control.
        let enable = SpatialAudioState {
            enabled: true,
            ..requested
        };
        if self.equalizer.is_none() {
            return Err(ModelError::InvalidSpatialAudioWrite);
        }
        let disable = SpatialAudioCommand::new(
            self.model.equalizer_command(),
            a3954_spatial_audio_disable_body(raw_state)?,
            SpatialAudioState {
                enabled: false,
                ..requested
            },
        );
        if requested.mode == current.mode && requested.music_mode == current.music_mode {
            return Ok(vec![disable]);
        }
        Ok(vec![a3954_spatial_audio_enable_command(enable), disable])
    }

    /// Builds the spatial-audio requests for a content-profile write.
    ///
    /// The A3953 keeps the confirmed enabled flag and stage variant and rewrites
    /// the whole control block in one frame. The A3954 turns spatial audio off by
    /// resending its equalizer configuration, so a profile change while it is
    /// off is the two-step transition of [`Self::spatial_audio_commands`]: the
    /// enable frame carries the requested profile and the disable frame is
    /// built from the state that confirms it. The last frame's expected controls
    /// are the final read-back.
    pub fn spatial_audio_content_commands(
        self,
        mode: SpatialAudioMode,
        raw_state: &[u8],
    ) -> Result<Vec<SpatialAudioCommand>, ModelError> {
        if !self.model.capabilities().spatial_audio_content_write {
            return Err(ModelError::InvalidSpatialAudioContentWrite);
        }
        let current = self
            .spatial_audio
            .ok_or(ModelError::InvalidSpatialAudioContentWrite)?;
        let write = SpatialAudioWrite {
            enabled: current.enabled,
            mode: Some(mode),
            music_mode: None,
        };
        self.spatial_audio_commands(write, raw_state)
    }

    /// Builds a case-feature write for a device that reports the toggles.
    pub fn case_features_write(self, setting: CaseFeatures) -> Result<[u8; 4], ModelError> {
        if !self.model.capabilities().case_features_write || self.case_features.is_none() {
            return Err(ModelError::InvalidCaseFeaturesWrite);
        }
        Ok(setting.bytes())
    }

    /// Builds a sound leak compensation write for a device that reports the flag.
    pub fn sound_leak_compensation_write(self, enabled: bool) -> Result<[u8; 1], ModelError> {
        if !self.model.capabilities().sound_leak_compensation_write
            || self.sound_leak_compensation.is_none()
        {
            return Err(ModelError::InvalidSoundLeakCompensationWrite);
        }
        Ok([u8::from(enabled)])
    }

    /// The surround-sound flag the state reports, whichever layout carries it.
    ///
    /// The A3947 and A3959 report the flag at the top level and the A3968 in
    /// its settings snapshot, so a write and its read-back compare the same
    /// value.
    pub fn reported_surround_sound(self) -> Option<bool> {
        self.surround_sound.or(self.settings.surround_sound)
    }

    /// Builds a surround sound write for a device that reports the shared flag.
    pub fn surround_sound_write(self, enabled: bool) -> Result<[u8; 1], ModelError> {
        if !self.model.capabilities().surround_sound_write
            || self.reported_surround_sound().is_none()
        {
            return Err(ModelError::InvalidSurroundSoundWrite);
        }
        Ok([u8::from(enabled)])
    }

    /// Builds a touch lock write for a device that reports the flag.
    pub fn touch_lock_write(self, enabled: bool) -> Result<[u8; 1], ModelError> {
        if !self.model.capabilities().touch_lock_write || self.touch_lock.is_none() {
            return Err(ModelError::InvalidTouchLockWrite);
        }
        Ok([u8::from(enabled)])
    }

    /// Builds a case language write for a device that reports the language.
    pub fn case_language_write(self, language: CaseLanguage) -> Result<[u8; 1], ModelError> {
        if !self.model.capabilities().case_language_write || self.case_language.is_none() {
            return Err(ModelError::InvalidCaseLanguageWrite);
        }
        Ok([language.wire()])
    }

    /// Builds a press-sensitivity write for a device that reports the value.
    pub fn press_sensitivity_write(self, value: u8) -> Result<[u8; 1], ModelError> {
        if !self.model.capabilities().press_sensitivity_write || self.press_sensitivity.is_none() {
            return Err(ModelError::InvalidPressSensitivityWrite);
        }
        a3953::press_sensitivity_write(value)
    }

    /// The dual-connections flag the state reports, whichever layout carries it.
    ///
    /// The A3035/A3040 family reports the flag in its settings snapshot while the
    /// A3005 reports it as a state field. The session reads both through this one
    /// accessor so a peer-list decision never depends on the model's layout.
    pub const fn dual_connections_enabled(&self) -> Option<bool> {
        match self.dual_connections {
            Some(enabled) => Some(enabled),
            None => match self.paired {
                Some(paired) => paired.dual_connections_enabled,
                None => self.settings.dual_connections,
            },
        }
    }

    /// Whether a snapshot of this state admits an equalizer write.
    ///
    /// The legacy family gates the equalizer on a connected pair of earbuds and
    /// reports both channels, so a single-earbud snapshot or a snapshot without
    /// a confirmed second channel cannot confirm the write. The dual-battery
    /// family writes both channels from a state whose second block may be the
    /// absent marker; the fresh read-back after the write still has to report
    /// both channels, so the absent initial block does not block the write.
    pub fn equalizer_write_available(&self) -> bool {
        if !self.model.capabilities().equalizer_write {
            return false;
        }
        if self.model.reports_tws_status() {
            // An unrecognized status is not a confirmed connection.
            return self.tws_connected == Some(true);
        }
        if self.model.equalizer_requires_connected_earbuds() && self.tws_connected != Some(true) {
            return false;
        }
        // The paired legacy client hides the equalizer while the pair reports
        // that the earbuds are not connected to each other. An unknown byte is
        // not a confirmed disconnection and does not hide it.
        if self.model.has_paired_layout() && self.tws_connected == Some(false) {
            return false;
        }
        // The A3949 state parser reads the ten-band block through the legacy
        // `take_optional`: a first band byte of `FF` means the block is absent,
        // so there is no curve the write could rewrite.
        if self.model == ModelDriver::A3949 && self.equalizer.is_none() {
            return false;
        }
        if self.model.equalizer_reports_both_channels()
            && !matches!(
                self.model,
                ModelDriver::A3936
                    | ModelDriver::A3952
                    | ModelDriver::A3968
                    | ModelDriver::A3953
                    | ModelDriver::A3954
                    | ModelDriver::A3957
            )
            && (self.equalizer_left.is_none() || self.equalizer_right.is_none())
        {
            return false;
        }
        true
    }

    /// Whether every channel reports the curve a write expects.
    pub fn equalizer_matches(&self, expected: [Option<EqualizerSetting>; 2]) -> bool {
        self.equalizer_left == expected[0] && self.equalizer_right == expected[1]
    }

    /// Whether the state reports every equalizer channel a write expects.
    ///
    /// A stereo write cannot be confirmed by a state that omits one of the
    /// channels it changes.
    pub fn reports_equalizer_channels(&self, expected: StereoEqualizer) -> bool {
        // The D1202 family reports one curve before the write and both after it:
        // the write re-encodes the absent second block, so only the reported
        // channel can be required for admission. The fresh read-back still has
        // to carry both written channels.
        if matches!(self.model, ModelDriver::D1202 | ModelDriver::D1202C) {
            return expected.left.is_none_or(|_| self.equalizer_left.is_some());
        }
        expected.left.is_none_or(|_| self.equalizer_left.is_some())
            && expected
                .right
                .is_none_or(|_| self.equalizer_right.is_some())
    }

    /// Returns the reported setting for a model with a measured position scale.
    pub fn sound_mode_setting(self) -> Option<SoundModeSetting> {
        let Some(SoundModeControls::A3954(controls)) = self.sound_mode_controls else {
            return None;
        };
        Some(SoundModeSetting {
            mode: self.sound_mode?,
            position: controls.position,
        })
    }

    /// Builds a measured write while retaining airplane and wind controls.
    pub fn sound_mode_write(self, setting: SoundModeSetting) -> Result<SoundModeWrite, ModelError> {
        let Some(SoundModeControls::A3954(controls)) = self.sound_mode_controls else {
            return Err(ModelError::InvalidSoundModeWrite);
        };
        SoundModeWrite::new(
            setting,
            controls.airplane_mode,
            controls.wind_noise_suppression,
        )
    }

    /// Builds an ambient-mode write from the latest measured controls.
    ///
    /// The A3035/A3040 writes carry their packed sound-mode controls; the A3062
    /// write carries its sound-mode strength and wind controls; the
    /// separate-identity family writes the four state sound-mode fields.
    pub fn ambient_sound_mode_write(self, mode: SoundMode) -> Result<Vec<u8>, ModelError> {
        match self.sound_mode_controls {
            Some(SoundModeControls::A3004(controls)) => {
                a3004::sound_mode_write(mode, controls).map(|body| body.to_vec())
            }
            Some(SoundModeControls::A3035(controls)) => {
                a3035::sound_mode_write(mode, controls).map(|body| body.to_vec())
            }
            Some(SoundModeControls::A3040(controls)) => {
                a3040::sound_mode_write(mode, controls).map(|body| body.to_vec())
            }
            Some(SoundModeControls::A3062(controls)) => {
                a3062::ambient_sound_mode_write(mode, controls).map(|body| body.to_vec())
            }
            Some(SoundModeControls::A3953(controls)) => {
                a3953::ambient_sound_mode_write(mode, controls).map(|body| body.to_vec())
            }
            Some(SoundModeControls::A3957(controls)) => {
                a3957::ambient_sound_mode_write(mode, controls).map(|body| body.to_vec())
            }
            Some(SoundModeControls::SeparateIdentity(controls)) => match self.model {
                // The A3951 registration exposes its own noise-canceling and
                // transparency sub-modes; the write echoes them unchanged.
                ModelDriver::A3951 => a3951::sound_mode_write(mode, controls),
                _ => separate_identity::ambient_sound_mode_write(self.model, mode, controls),
            },
            _ => Err(ModelError::InvalidSoundModeWrite),
        }
    }

    /// Builds an ambient-mode write from the latest controls of the shared
    /// four-byte sound-mode family (A3027, A3030, A3028, A3029 and A3031).
    pub fn sound_modes_write(self, mode: SoundMode) -> Result<[u8; 4], ModelError> {
        let Some(SoundModeControls::Ambient(controls)) = self.sound_mode_controls else {
            return Err(ModelError::InvalidSoundModeWrite);
        };
        a3028::sound_mode_write(mode, controls)
    }

    /// The four-byte ambient sound-mode block the legacy `SoundModes` encodes.
    ///
    /// The ported write paths echo this block or one field of it; a state that
    /// does not carry the shared block reports nothing.
    pub fn ambient_sound_mode_block(self) -> Option<[u8; 4]> {
        let SoundModeControls::Ambient(controls) = self.sound_mode_controls? else {
            return None;
        };
        let mode = self.sound_mode?;
        Some([mode.wire(), controls[0], controls[1], controls[2]])
    }

    /// The reported noise-canceling sub-mode of the shared four-byte ambient
    /// block, when the byte is one the legacy mode table offers.
    ///
    /// The legacy parser accepts the fourth wire value (`Custom`) as a state
    /// value, but none of these models registers it as a selectable setting, so
    /// it stays unknown and never admits or confirms a write.
    pub fn ambient_noise_canceling_mode(self) -> Option<AmbientNoiseCancelingMode> {
        let SoundModeControls::Ambient([noise_canceling, _, _]) = self.sound_mode_controls? else {
            return None;
        };
        AmbientNoiseCancelingMode::decode(noise_canceling)
    }

    /// Builds the ordered `06 81` bodies for a noise-canceling sub-mode change.
    ///
    /// The legacy modifier temporarily switches the ambient mode to noise
    /// canceling when the requested sub-mode differs from the reported one and
    /// the device is not already in noise canceling; a request for the reported
    /// sub-mode needs no frame because the legacy modifier returns before a
    /// write. The transparency and custom bytes are echoed from the fresh state
    /// (the unexposed custom level keeps the legacy clamp).
    pub fn ambient_noise_canceling_write_steps(
        self,
        target: AmbientNoiseCancelingMode,
    ) -> Result<Vec<[u8; 4]>, ModelError> {
        if !self.model.supports_ambient_noise_canceling_mode(target) {
            return Err(ModelError::InvalidNoiseCancelingModeWrite);
        }
        let Some(SoundModeControls::Ambient(controls)) = self.sound_mode_controls else {
            return Err(ModelError::InvalidNoiseCancelingModeWrite);
        };
        let ambient = self
            .sound_mode
            .ok_or(ModelError::InvalidNoiseCancelingModeWrite)?;
        a3028::ambient_noise_canceling_write_steps(ambient, controls, target)
    }

    /// The reported transparency sub-mode of the shared four-byte ambient block,
    /// when the byte is one the legacy mode table offers.
    ///
    /// The legacy parser rejects a transparency byte outside the two documented
    /// values, so a decoded state always carries a recognized one. Hand-built
    /// states outside the decoder stay unknown instead of defaulting to a known
    /// value.
    pub fn ambient_transparency_mode(self) -> Option<TransparencyMode> {
        let SoundModeControls::Ambient([_, transparency, _]) = self.sound_mode_controls? else {
            return None;
        };
        TransparencyMode::decode(transparency)
    }

    /// Builds the single `06 81` body for a transparency sub-mode change.
    ///
    /// The legacy `SoundModesStateModifier` changes a transparency sub-mode in
    /// one write: the temporary noise-canceling switch is triggered only by a
    /// noise-canceling sub-mode change, so the body keeps the reported ambient
    /// mode and echoes the neighbouring noise-canceling and custom bytes. A
    /// request for the reported sub-mode needs no frame because the legacy
    /// modifier returns before a write. The unexposed custom level keeps the
    /// legacy clamp.
    pub fn ambient_transparency_write_steps(
        self,
        target: TransparencyMode,
    ) -> Result<Vec<[u8; 4]>, ModelError> {
        if !self.model.supports_ambient_transparency_mode(target) {
            return Err(ModelError::InvalidTransparencyModeWrite);
        }
        let Some(SoundModeControls::Ambient([noise_canceling, transparency, custom])) =
            self.sound_mode_controls
        else {
            return Err(ModelError::InvalidTransparencyModeWrite);
        };
        let ambient = self
            .sound_mode
            .ok_or(ModelError::InvalidTransparencyModeWrite)?;
        if ambient == SoundMode::AirplaneMode || noise_canceling > 3 || transparency > 1 {
            return Err(ModelError::InvalidTransparencyModeWrite);
        }
        if transparency == target.wire() {
            return Ok(Vec::new());
        }
        Ok(vec![[
            ambient.wire(),
            noise_canceling,
            target.wire(),
            clamp_custom_noise_canceling(custom),
        ]])
    }

    /// The value a confirmed state reports for one managed sound-mode field.
    ///
    /// `None` means the model's block does not report the field, so the catalog
    /// neither lists it nor admits a write. The packed A3035/A3040/A3062
    /// families report the decoded controls of their sound-mode body; the
    /// D1202 family reports its seven-byte block directly.
    pub fn managed_sound_mode_value(self, field: ManagedSoundModeField) -> Option<u8> {
        match self.sound_mode_controls? {
            SoundModeControls::A3035(controls) => a3035::managed_value(controls, field),
            SoundModeControls::A3040(controls) => a3040::managed_value(controls, field),
            SoundModeControls::A3062(controls) => a3062::managed_value(controls, field),
            SoundModeControls::D1202(controls) => d1202::managed_value(controls, field),
            _ => None,
        }
    }

    /// Builds the `06 81` body that changes one managed sound-mode field.
    ///
    /// The body echoes every field the request does not change from the
    /// confirmed state. A field the block does not report or a value outside the
    /// model's legacy range is a typed refusal before any frame.
    pub fn managed_sound_mode_write(
        self,
        write: ManagedSoundModeWrite,
    ) -> Result<Vec<u8>, ModelError> {
        let mode = self.sound_mode.ok_or(ModelError::InvalidSoundModeWrite)?;
        match self.sound_mode_controls {
            Some(SoundModeControls::A3035(controls)) => {
                Ok(a3035::managed_write(mode, controls, write.field, write.value)?.to_vec())
            }
            Some(SoundModeControls::A3040(controls)) => {
                Ok(a3040::managed_write(mode, controls, write.field, write.value)?.to_vec())
            }
            Some(SoundModeControls::A3062(controls)) => {
                Ok(a3062::managed_write(mode, controls, write.field, write.value)?.to_vec())
            }
            Some(SoundModeControls::D1202(controls)) => {
                Ok(d1202::managed_write(mode, controls, write.field, write.value)?.to_vec())
            }
            _ => Err(ModelError::InvalidSoundModeWrite),
        }
    }

    /// Whether a fresh state reports the requested managed field value.
    pub fn managed_sound_mode_matches(self, write: ManagedSoundModeWrite) -> bool {
        self.managed_sound_mode_value(write.field) == Some(write.value)
    }

    /// The adaptive noise-canceling level a managed model's legacy registration publishes.
    ///
    /// The A3040 registration decodes the adaptive byte but exposes no read-only
    /// information entry for it, so its level is not published even though the
    /// block carries the value.
    pub fn managed_adaptive_noise_canceling_level(self) -> Option<u8> {
        if !matches!(
            self.model,
            ModelDriver::A3035 | ModelDriver::A3062 | ModelDriver::D1202 | ModelDriver::D1202C
        ) {
            return None;
        }
        self.managed_sound_mode_value(ManagedSoundModeField::AdaptiveNoiseCancelingLevel)
    }

    /// The fixed single-press action the packed families report.
    ///
    /// The legacy A3035/A3040/A3062 registration publishes the single press as
    /// the read-only information `AmbientSoundMode`; the state carries only the
    /// double-press action byte, so the constant is the reported value.
    pub fn single_press_action(self) -> Option<&'static str> {
        self.model
            .has_packed_sound_modes()
            .then_some("AmbientSoundMode")
    }

    /// Builds an ambient-mode write from the latest A3959 controls.
    pub fn a3959_sound_mode_write(self, mode: SoundMode) -> Result<[u8; 7], ModelError> {
        let Some(SoundModeControls::A3959(controls)) = self.sound_mode_controls else {
            return Err(ModelError::InvalidSoundModeWrite);
        };
        controls.block(mode)
    }

    /// The decoded A3959 sound-mode block, when the state carries one.
    pub fn a3959_sound_modes(self) -> Option<A3959SoundModes> {
        match self.sound_mode_controls {
            Some(SoundModeControls::A3959(modes)) => Some(modes),
            _ => None,
        }
    }

    /// Builds one A3959 sub-field write from a fresh state.
    ///
    /// The legacy driver changes these fields through the ordered sound-mode
    /// migration. A field whose migration requirement is already met by the
    /// fresh state is a single `06 81` step, which is the write built here; a
    /// field that needs a parent change first is refused with the named missing
    /// step instead of imitating a multi-step sequence. Fields the write does
    /// not change are echoed from the fresh state.
    pub fn a3959_submode_writes(
        self,
        setting: A3959SoundModeSetting,
    ) -> Result<Vec<[u8; 7]>, ModelError> {
        if self.model != ModelDriver::A3959 {
            return Err(ModelError::InvalidSoundModeWrite);
        }
        let modes = self
            .a3959_sound_modes()
            .ok_or(ModelError::InvalidSoundModeWrite)?;
        modes.write_steps(setting)
    }

    /// Builds the last `06 81` step of an A3959 sub-field change.
    ///
    /// This is the frame a migration ends with; the session transmits the whole
    /// ordered sequence through [`Self::a3959_submode_writes`].
    pub fn a3959_submode_write(
        self,
        setting: A3959SoundModeSetting,
    ) -> Result<[u8; 7], ModelError> {
        let mut steps = self.a3959_submode_writes(setting)?;
        match steps.pop() {
            Some(last) => Ok(last),
            None => self
                .a3959_submode_write_target(setting)?
                .ok_or(ModelError::InvalidSoundModeWrite),
        }
    }

    /// Returns the complete final block of an A3959 sub-mode migration.
    pub fn a3959_submode_write_target(
        self,
        setting: A3959SoundModeSetting,
    ) -> Result<Option<[u8; 7]>, ModelError> {
        if self.model != ModelDriver::A3959 {
            return Ok(None);
        }
        let modes = self
            .a3959_sound_modes()
            .ok_or(ModelError::InvalidSoundModeWrite)?;
        modes.write_target(setting).map(Some)
    }

    /// Whether a fresh A3959 state reports the expected writable block.
    pub fn a3959_submode_controls_match(
        self,
        setting: A3959SoundModeSetting,
        expected: [u8; 7],
    ) -> bool {
        self.a3959_sound_modes().is_some_and(|modes| {
            modes.matches(setting) && a3959::writable_controls_match(modes.raw(), expected)
        })
    }

    /// Whether a fresh state reports the requested A3959 sub-field value.
    pub fn a3959_submode_matches(self, setting: A3959SoundModeSetting) -> bool {
        self.a3959_sound_modes()
            .is_some_and(|modes| modes.matches(setting))
    }

    /// The value a fresh state reports for the requested A3959 sub-field.
    pub fn a3959_submode_observed(
        self,
        setting: A3959SoundModeSetting,
    ) -> Option<A3959SoundModeSetting> {
        let modes = self.a3959_sound_modes()?;
        modes.observed(setting)
    }

    /// Builds an ambient-mode write from the captured A3004 controls.
    ///
    /// The model exposes only the ambient mode, so its unexposed control bytes
    /// are echoed unchanged.
    pub fn a3004_sound_mode_write(self, mode: SoundMode) -> Result<[u8; 4], ModelError> {
        let Some(SoundModeControls::A3004(controls)) = self.sound_mode_controls else {
            return Err(ModelError::InvalidSoundModeWrite);
        };
        a3004::sound_mode_write(mode, controls)
    }

    /// Builds a wearing-detection write for a device that reports the flag.
    pub fn wearing_detection_write(self, enabled: bool) -> Result<[u8; 1], ModelError> {
        if !self.model.capabilities().wearing_detection_write || self.wearing_detection.is_none() {
            return Err(ModelError::InvalidWearingDetectionWrite);
        }
        Ok([u8::from(enabled)])
    }

    /// The touch-tone flag the state reports, whichever layout carries it.
    pub const fn touch_tone_enabled(&self) -> Option<bool> {
        match self.touch_tone {
            Some(enabled) => Some(enabled),
            None => match self.paired {
                Some(paired) => paired.touch_tone,
                None => None,
            },
        }
    }

    /// The low-battery-prompt flag the state reports, whichever layout carries it.
    pub const fn low_battery_prompt_enabled(&self) -> Option<bool> {
        match self.settings.low_battery_prompt {
            Some(enabled) => Some(enabled),
            None => match self.paired {
                Some(paired) => paired.low_battery_prompt,
                None => None,
            },
        }
    }

    /// The voice-prompt flag the state reports, whichever layout carries it.
    pub const fn voice_prompt_enabled(&self) -> Option<bool> {
        match self.voice_prompt {
            Some(enabled) => Some(enabled),
            None => match self.settings.voice_prompt {
                Some(enabled) => Some(enabled),
                None => match self.paired {
                    Some(paired) => paired.voice_prompt,
                    None => None,
                },
            },
        }
    }

    /// Builds a touch-tone write for a device that reports the measured flag.
    pub fn touch_tone_write(self, enabled: bool) -> Result<[u8; 1], ModelError> {
        if !self.model.capabilities().touch_tone_write || self.touch_tone_enabled().is_none() {
            return Err(ModelError::InvalidTouchToneWrite);
        }
        Ok([u8::from(enabled)])
    }

    /// Builds the low battery prompt flag write of a model that reports the flag.
    ///
    /// An unrecognized reported flag leaves the setting unknown, so it cannot
    /// admit a write.
    pub fn low_battery_prompt_write(self, enabled: bool) -> Result<[u8; 1], ModelError> {
        if !self.model.capabilities().low_battery_prompt_write
            || self.low_battery_prompt_enabled().is_none()
        {
            return Err(ModelError::InvalidLowBatteryPromptWrite);
        }
        Ok([u8::from(enabled)])
    }

    /// Builds the wearing-tone write only when the fresh state reports its flag.
    pub fn wearing_tone_write(self, enabled: bool) -> Result<[u8; 1], ModelError> {
        if !self.model.capabilities().wearing_tone_write || self.settings.wearing_tone.is_none() {
            return Err(ModelError::InvalidWearingToneWrite);
        }
        Ok([u8::from(enabled)])
    }

    /// Builds the A3953 ambient sound prompt write from a recognized state flag.
    pub fn ambient_sound_prompt_write(self, enabled: bool) -> Result<[u8; 1], ModelError> {
        if !self.model.capabilities().ambient_sound_prompt_write
            || self.settings.ambient_sound_prompt.is_none()
        {
            return Err(ModelError::InvalidAmbientSoundPromptWrite);
        }
        Ok([u8::from(enabled)])
    }

    /// Builds a dual-connections write for a device that reports the flag.
    pub fn dual_connections_write(self, enabled: bool) -> Result<[u8; 1], ModelError> {
        if !self.model.capabilities().dual_connections_write
            || self.dual_connections_enabled().is_none()
        {
            return Err(ModelError::InvalidDualConnectionsWrite);
        }
        Ok([u8::from(enabled)])
    }

    /// Builds an ambient-mode write from the latest extended sound-mode fields.
    ///
    /// The Liberty 4 NC and P40i share the seven-byte `06 81` layout; only the
    /// ambient-mode byte changes and the other measured controls are echoed.
    pub fn extended_sound_mode_write(self, mode: SoundMode) -> Result<[u8; 7], ModelError> {
        if !self.model.capabilities().extended_sound_mode_write
            || !matches!(
                mode,
                SoundMode::NoiseCanceling | SoundMode::Transparency | SoundMode::Normal
            )
        {
            return Err(ModelError::InvalidSoundModeWrite);
        }
        let Some(mut modes) = self.extended_sound_modes else {
            return Err(ModelError::InvalidSoundModeWrite);
        };
        modes.block[0] = mode.wire();
        Ok(modes.block)
    }

    /// Builds one extended sound-mode sub-mode write from a fresh state.
    ///
    /// This is the single-frame path for a sub-mode the migration requirement
    /// already reaches in one step; the session uses
    /// [`Self::extended_submode_writes`] for the ordered sequence. The
    /// dual-battery models report a six-byte block, so their writes are served
    /// by [`Self::extended_submode_writes`] instead.
    pub fn extended_submode_write(
        self,
        setting: ExtendedSoundModeSetting,
    ) -> Result<[u8; 7], ModelError> {
        if self.model.is_dual_sound_mode_layout() {
            return Err(ModelError::InvalidSoundModeWrite);
        }
        if !self.model.supports_extended_sound_mode(setting) {
            return Err(ModelError::InvalidSoundModeWrite);
        }
        let Some(modes) = self.extended_sound_modes else {
            return Err(ModelError::InvalidSoundModeWrite);
        };
        let ambient = self.sound_mode.ok_or(ModelError::InvalidSoundModeWrite)?;
        modes.with_change(self.model, setting, ambient)
    }

    /// Builds every ordered extended sound-mode step from a fresh state.
    ///
    /// Each model contributes its own migration tree and control-block mapping
    /// from its legacy `SoundModes` structure; a control byte the plan would
    /// have to rewrite without a documented value is a typed refusal before any
    /// frame is transmitted.
    pub fn extended_submode_writes(
        self,
        setting: ExtendedSoundModeSetting,
    ) -> Result<Vec<Vec<u8>>, ModelError> {
        match self.model {
            ModelDriver::A3947 => {
                let modes = self
                    .extended_sound_modes
                    .ok_or(ModelError::InvalidSoundModeWrite)?;
                a3947::submode_write_steps(setting, modes.block)
                    .map(|steps| steps.into_iter().map(|step| step.to_vec()).collect())
            }
            ModelDriver::A3955 => {
                let modes = self
                    .extended_sound_modes
                    .ok_or(ModelError::InvalidSoundModeWrite)?;
                a3955::submode_write_steps(setting, modes.block)
                    .map(|steps| steps.into_iter().map(|step| step.to_vec()).collect())
            }
            ModelDriver::A3953 => {
                let ExtendedSoundModeSetting::WindNoiseSuppression(enabled) = setting else {
                    return Err(ModelError::InvalidSoundModeWrite);
                };
                let Some(SoundModeControls::A3953(controls)) = self.sound_mode_controls else {
                    return Err(ModelError::InvalidSoundModeWrite);
                };
                let mode = self.sound_mode.ok_or(ModelError::InvalidSoundModeWrite)?;
                Ok(vec![
                    a3953::wind_noise_write(enabled, mode, controls)?.to_vec(),
                ])
            }
            ModelDriver::A3957 => {
                let Some(SoundModeControls::A3957(controls)) = self.sound_mode_controls else {
                    return Err(ModelError::InvalidSoundModeWrite);
                };
                a3957::submode_write_steps(setting, controls)
                    .map(|steps| steps.into_iter().map(|step| step.to_vec()).collect())
            }
            // The six-byte dual-battery block goes through the same ordered
            // pipeline: the model's layout selects the single measured frame or
            // the A3952 requirement-tree migration.
            ModelDriver::A3936 | ModelDriver::A3952 | ModelDriver::A3968 => {
                let Some(layout) = self.model.dual_sound_mode_layout() else {
                    return Err(ModelError::InvalidSoundModeWrite);
                };
                let Some(block) = self.dual_submode_block() else {
                    return Err(ModelError::InvalidSoundModeWrite);
                };
                dual::submode_write_steps(setting, block, layout)
                    .map(|steps| steps.into_iter().map(|step| step.to_vec()).collect())
            }
            _ => Err(ModelError::InvalidSoundModeWrite),
        }
    }

    /// The measured six-byte sound-mode block, when the state carries one.
    pub const fn dual_submode_block(self) -> Option<[u8; 6]> {
        match self.sound_mode_controls {
            Some(SoundModeControls::Dual(block)) => Some(block),
            _ => None,
        }
    }

    /// Returns the complete final control block of a sub-mode migration.
    pub fn extended_submode_write_target(
        self,
        setting: ExtendedSoundModeSetting,
    ) -> Result<Option<ExtendedSubmodeControls>, ModelError> {
        match self.model {
            ModelDriver::A3947 => {
                let modes = self
                    .extended_sound_modes
                    .ok_or(ModelError::InvalidSoundModeWrite)?;
                a3947::submode_write_target(setting, modes.block)
                    .map(|target| Some(ExtendedSubmodeControls::Seven(target)))
            }
            ModelDriver::A3955 => {
                let modes = self
                    .extended_sound_modes
                    .ok_or(ModelError::InvalidSoundModeWrite)?;
                a3955::submode_write_target(setting, modes.block)
                    .map(|target| Some(ExtendedSubmodeControls::Seven(target)))
            }
            ModelDriver::A3953 => {
                let ExtendedSoundModeSetting::WindNoiseSuppression(enabled) = setting else {
                    return Err(ModelError::InvalidSoundModeWrite);
                };
                let Some(SoundModeControls::A3953(controls)) = self.sound_mode_controls else {
                    return Err(ModelError::InvalidSoundModeWrite);
                };
                let mode = self.sound_mode.ok_or(ModelError::InvalidSoundModeWrite)?;
                a3953::wind_noise_write(enabled, mode, controls)
                    .map(|target| Some(ExtendedSubmodeControls::A3953(target)))
            }
            ModelDriver::A3957 => {
                let Some(SoundModeControls::A3957(controls)) = self.sound_mode_controls else {
                    return Err(ModelError::InvalidSoundModeWrite);
                };
                a3957::submode_write_target(setting, controls)
                    .map(|target| Some(ExtendedSubmodeControls::Seven(target)))
            }
            ModelDriver::A3936 | ModelDriver::A3952 | ModelDriver::A3968 => {
                let Some(layout) = self.model.dual_sound_mode_layout() else {
                    return Err(ModelError::InvalidSoundModeWrite);
                };
                let Some(block) = self.dual_submode_block() else {
                    return Err(ModelError::InvalidSoundModeWrite);
                };
                dual::submode_write_target(setting, block, layout)
                    .map(|target| target.map(ExtendedSubmodeControls::Six))
            }
            _ => Ok(None),
        }
    }

    /// Whether a fresh state reports the expected writable controls.
    pub fn extended_submode_controls_match(self, expected: ExtendedSubmodeControls) -> bool {
        match (self.model, expected) {
            (ModelDriver::A3947, ExtendedSubmodeControls::Seven(expected)) => self
                .extended_sound_modes
                .is_some_and(|modes| a3947::writable_controls_match(modes.block, expected)),
            (ModelDriver::A3955, ExtendedSubmodeControls::Seven(expected)) => self
                .extended_sound_modes
                .is_some_and(|modes| a3955::writable_controls_match(modes.block, expected)),
            (ModelDriver::A3953, ExtendedSubmodeControls::A3953(expected)) => matches!(
                self.sound_mode_controls,
                Some(SoundModeControls::A3953(controls))
                    if a3953::wind_noise_controls_match(controls, expected)
            ),
            (ModelDriver::A3957, ExtendedSubmodeControls::Seven(expected)) => matches!(
                self.sound_mode_controls,
                Some(SoundModeControls::A3957(controls))
                    if a3957::writable_controls_match(controls, expected)
            ),
            (
                ModelDriver::A3936 | ModelDriver::A3952 | ModelDriver::A3968,
                ExtendedSubmodeControls::Six(expected),
            ) => self
                .dual_submode_block()
                .is_some_and(|block| dual::submode_controls_match(block, expected)),
            _ => false,
        }
    }

    /// Whether a fresh state reports the requested extended sub-mode value.
    pub fn extended_submode_matches(self, setting: ExtendedSoundModeSetting) -> bool {
        match self.model {
            ModelDriver::A3947 => self
                .extended_sound_modes
                .is_some_and(|modes| a3947::submode_matches(setting, modes.block)),
            ModelDriver::A3955 => self
                .extended_sound_modes
                .is_some_and(|modes| a3955::submode_matches(setting, modes.block)),
            ModelDriver::A3953 => matches!(
                (setting, self.sound_mode_controls),
                (
                    ExtendedSoundModeSetting::WindNoiseSuppression(enabled),
                    Some(SoundModeControls::A3953(controls))
                ) if a3953::wind_noise_matches(enabled, controls)
            ),
            ModelDriver::A3957 => matches!(
                self.sound_mode_controls,
                Some(SoundModeControls::A3957(controls))
                    if a3957::submode_observed(setting, controls) == Some(setting)
            ),
            ModelDriver::A3936 | ModelDriver::A3952 | ModelDriver::A3968 => self
                .dual_submode_block()
                .is_some_and(|block| dual::submode_observed(setting, block) == Some(setting)),
            _ => false,
        }
    }
    /// The value a fresh state reports for the requested extended sub-mode.
    pub fn extended_submode_observed(
        self,
        setting: ExtendedSoundModeSetting,
    ) -> Option<ExtendedSoundModeSetting> {
        match self.sound_mode_controls {
            Some(SoundModeControls::A3957(controls)) => a3957::submode_observed(setting, controls),
            _ if matches!(
                self.model,
                ModelDriver::A3936 | ModelDriver::A3952 | ModelDriver::A3968
            ) =>
            {
                dual::submode_observed(setting, self.dual_submode_block()?)
            }
            _ => self.extended_sound_modes?.observed(setting),
        }
    }

    /// The reported adaptive ANC level in the extended control layout.
    pub fn extended_adaptive_noise_canceling(self) -> Option<u8> {
        match self.model {
            ModelDriver::A3936 | ModelDriver::A3952 | ModelDriver::A3968 => {
                dual::adaptive_level(self.dual_submode_block()?)
            }
            _ => self.extended_sound_modes?.adaptive_noise_canceling,
        }
    }

    /// The wind-detection bit for models that expose it as a setting.
    pub fn extended_wind_noise_detected(self) -> Option<bool> {
        match self.sound_mode_controls {
            Some(SoundModeControls::A3957(controls)) => Some(a3957::wind_detected(controls)),
            _ if matches!(self.model, ModelDriver::A3936 | ModelDriver::A3968) => {
                Some(dual::wind_detected(self.dual_submode_block()?))
            }
            _ => self.extended_sound_modes?.wind_noise_detected,
        }
    }

    /// Builds the P40i ear-canal ANC write.
    pub fn anc_personalized_to_ear_canal_write(self, enabled: bool) -> Result<[u8; 1], ModelError> {
        if !self
            .model
            .capabilities()
            .anc_personalized_to_ear_canal_write
            || self.anc_personalized_to_ear_canal.is_none()
        {
            return Err(ModelError::InvalidAncPersonalizedWrite);
        }
        Ok([u8::from(enabled)])
    }

    /// Whether a fresh state reports the requested ear-canal ANC flag.
    pub fn anc_personalized_to_ear_canal_matches(self, enabled: bool) -> bool {
        self.anc_personalized_to_ear_canal == Some(enabled)
    }

    /// The action the model reports for one button in the current TWS state.
    ///
    /// A disabled button and an action the legacy table does not offer both
    /// report no action.
    pub fn button_action(self, button: FamilyButton) -> Option<u8> {
        let connected = self.tws_connected?;
        let status = self.family_buttons?.status(button)?;
        let action = status.action(connected);
        if self.model.family_button_ignores_enabled_flag() {
            if action == DISABLED_ACTION {
                return None;
            }
        } else if status.is_disabled(connected) {
            return None;
        }
        self.model
            .family_button_actions(button)
            .is_some_and(|actions| actions.contains(&action))
            .then_some(action)
    }

    /// Whether the state reports the button as enabled, when it carries a flag.
    pub fn button_enabled(self, button: FamilyButton) -> Option<bool> {
        let connected = self.tws_connected?;
        self.family_buttons?.status(button)?.enabled(connected)
    }

    /// Builds a write for an action the state does not report.
    ///
    /// The P40i immersive experience has no readable field, so the session can
    /// only confirm the device's acceptance of this one-byte body.
    pub fn immersive_experience_write(
        self,
        experience: ImmersiveExperience,
    ) -> Result<[u8; 1], ModelError> {
        if !self.model.capabilities().immersive_experience_write {
            return Err(ModelError::InvalidImmersiveExperienceWrite);
        }
        Ok(a3955::immersive_experience_write(experience))
    }

    /// Builds a gaming-mode write for a device that reports the measured flag.
    pub fn gaming_mode_write(self, enabled: bool) -> Result<[u8; 1], ModelError> {
        if !self.model.capabilities().gaming_mode_write || self.gaming_mode.is_none() {
            return Err(ModelError::InvalidGamingModeWrite);
        }
        Ok([u8::from(enabled)])
    }

    /// Builds a volume write for a model that reports its volume.
    pub fn volume_write(self, volume: u8) -> Result<([u8; 2], Vec<u8>), ModelError> {
        if !self.model.capabilities().volume_write || !self.model.volume_is_writable(volume) {
            return Err(ModelError::InvalidVolumeWrite);
        }
        Ok((A3116_VOLUME_COMMAND, a3116::volume_write_body(volume)?))
    }

    /// Builds a voice prompt write for a model that reports the flag.
    ///
    /// The A3116 exposes the flag only through the targeted `01 10` read, so
    /// its write needs the firmware-gated state value. The A3876 reports the
    /// flag in its bulk state (body offset 75) and writes the same `01 90`
    /// command; its result is confirmed by a fresh state response.
    pub fn voice_prompt_write(self, enabled: bool) -> Result<([u8; 2], Vec<u8>), ModelError> {
        if !self.model.capabilities().voice_prompt_write {
            return Err(ModelError::InvalidVoicePromptWrite);
        }
        if self.model == ModelDriver::A3876 {
            if self.paired.and_then(|paired| paired.voice_prompt).is_none() {
                return Err(ModelError::InvalidVoicePromptWrite);
            }
            return Ok((VOICE_PROMPT_FLAG_COMMAND, vec![u8::from(enabled)]));
        }
        if self.voice_prompt.is_none() {
            return Err(ModelError::InvalidVoicePromptWrite);
        }
        Ok((
            A3116_VOICE_PROMPT_COMMAND,
            a3116::voice_prompt_write_body(enabled),
        ))
    }

    /// Builds the power off action request for a model that supports it.
    pub fn power_off_request(self) -> Result<([u8; 2], Vec<u8>), ModelError> {
        if !self.model.capabilities().power_off {
            return Err(ModelError::InvalidPowerOffAction);
        }
        Ok((A3116_POWER_OFF_COMMAND, Vec::new()))
    }

    /// Builds an auto power off write, available only when the state carries
    /// the documented extra fields of a supporting model.
    ///
    /// Disabling keeps the device's previous duration index, matching the
    /// legacy setting handler. The returned expected value is what a fresh
    /// read-back must report.
    pub fn auto_power_off_write(
        self,
        setting: AutoPowerOffSetting,
    ) -> Result<AutoPowerOffWrite, ModelError> {
        if !self.model.capabilities().auto_power_off_write {
            return Err(ModelError::InvalidAutoPowerOffWrite);
        }
        let current = self
            .auto_power_off
            .ok_or(ModelError::InvalidAutoPowerOffWrite)?;
        if self.model == ModelDriver::A3116 {
            return a3116::auto_power_off_write(setting);
        }
        let (body, expected) = match setting {
            AutoPowerOffSetting::Enabled(index)
                if index < self.model.auto_power_off_duration_count() =>
            {
                (
                    vec![1, index],
                    AutoPowerOff {
                        enabled: true,
                        duration: index,
                    },
                )
            }
            AutoPowerOffSetting::Enabled(_) => return Err(ModelError::InvalidAutoPowerOffWrite),
            AutoPowerOffSetting::Disabled
                if current.duration < self.model.auto_power_off_duration_count() =>
            {
                (
                    vec![0, current.duration],
                    AutoPowerOff {
                        enabled: false,
                        duration: current.duration,
                    },
                )
            }
            AutoPowerOffSetting::Disabled => return Err(ModelError::InvalidAutoPowerOffWrite),
        };
        Ok(AutoPowerOffWrite::new(
            self.model.auto_power_off_command(),
            body,
            expected,
        ))
    }

    /// Builds one button action write and the value a read-back must report.
    ///
    /// The legacy `04 81` body is the side, the press button id and the action
    /// byte. The six-entry registrations pack two action ids into that byte: the
    /// write replaces the half the reported TWS status selects and keeps the
    /// neighbouring half as the state reported it.
    ///
    /// A button the state reports disabled is enabled by the legacy
    /// two-frame sequence: the action frame above, then the separate `04 83`
    /// enabled-flag frame. Both frames are one operation and the fresh read-back
    /// must report the new action and the enabled flag.
    ///
    /// `action` is `None` to disable the button: the write carries the legacy
    /// disabled sentinel for the selected half. Only a model whose registration
    /// encodes disabling in the action byte itself accepts it; a model with a
    /// separate enabled flag goes through the legacy
    /// `DisablingOneSideDisablesOther` registration, which changes the other
    /// side in the same user action and is refused as a one-command write.
    pub fn button_write(
        self,
        button: Button,
        gesture: Gesture,
        action: impl Into<Option<u8>>,
    ) -> Result<ButtonWrite, ModelError> {
        let action = action.into();
        if !self.model.capabilities().button_configuration_write
            || !self.model.button_gesture_supported(gesture)
            || action.is_some_and(|action| !self.model.button_action_supported(action))
        {
            return Err(ModelError::InvalidButtonWrite);
        }
        let buttons = self.buttons.ok_or(ModelError::ButtonUnavailable)?;
        let status = buttons
            .status(button, gesture)
            .ok_or(ModelError::InvalidButtonWrite)?;
        let reports_enabled_flag = self.model.button_reports_enabled_flag();
        let enable = if reports_enabled_flag {
            match (status.enabled(), action) {
                // The legacy state modifier sends `04 81` when the action
                // changes and then `04 83` when the enabled flag changes, so
                // enabling a disabled button is the documented two-frame
                // sequence of one write.
                (Some(false), Some(_)) => true,
                // A registration that reports the enabled flag disables through
                // the same frame, but the legacy setting also changes the other
                // side of the press kind, which one command cannot express.
                (_, None) => return Err(ModelError::ButtonUnavailable),
                // An unrecognized flag cannot be confirmed by a read-back.
                (None, _) => return Err(ModelError::ButtonUnavailable),
                (Some(true), Some(_)) => false,
            }
        } else {
            false
        };
        let requested = action.unwrap_or(DISABLED_ACTION);
        let tws_connected = if self.model.button_packs_action_halves(gesture) {
            Some(self.tws_connected.ok_or(ModelError::ButtonUnavailable)?)
        } else {
            None
        };
        // With one A3949 earbud the independent action lives in the disconnected
        // half of the present earbud's entry. The host device is the present
        // earbud: an absent host means the half cannot be confirmed, and a
        // button on the other side would address the absent earbud.
        let host_device = if self.model == ModelDriver::A3949 && tws_connected == Some(false) {
            let host = self.host_device.ok_or(ModelError::ButtonUnavailable)?;
            let side = match host {
                HostDevice::Left => Button::Left,
                HostDevice::Right => Button::Right,
            };
            if side != button {
                return Err(ModelError::ButtonUnavailable);
            }
            Some(host)
        } else {
            None
        };
        let packed = match tws_connected {
            Some(true) => (status.raw_action() & 0xF0) | requested,
            Some(false) => (requested << 4) | (status.raw_action() & 0x0F),
            None => requested,
        };
        Ok(ButtonWrite {
            body: [button.side(), gesture.button_id(), packed],
            // The family's enabled flag is one byte (`EnabledFlagKind::Single`).
            enabled: enable.then(|| [button.side(), gesture.button_id(), 1]),
            expected: ButtonExpectation {
                button,
                gesture,
                tws_connected,
                action: requested,
                enabled: reports_enabled_flag.then_some(true),
                host_device,
            },
        })
    }

    /// Whether a fresh state reports the action a write changed.
    ///
    /// The write selected the changed action half from the TWS status of the
    /// state it was built from, so the read-back compares that saved half rather
    /// than re-selecting one from its own status. A state where the button is
    /// unknown or reports an unrecognized enabled flag does not confirm the
    /// write. The enabled flag is compared only when the write had to change or
    /// keep it: the A3949 ignores its measured flag and reads the action alone.
    pub fn button_write_matches(self, expected: ButtonExpectation) -> bool {
        if !self.model.capabilities().button_configuration_write {
            return false;
        }
        let Some(status) = self
            .buttons
            .and_then(|buttons| buttons.status(expected.button, expected.gesture))
        else {
            return false;
        };
        if expected
            .enabled
            .is_some_and(|enabled| status.enabled() != Some(enabled))
        {
            return false;
        }
        if expected
            .host_device
            .is_some_and(|host| self.host_device != Some(host))
        {
            return false;
        }
        match (status.packed(), expected.tws_connected) {
            (true, Some(tws_connected)) => status.action(tws_connected) == expected.action,
            (true, None) => false,
            (false, _) => status.raw_action() == expected.action,
        }
    }

    /// Builds one button write for the family's shared layout.
    ///
    /// The legacy state modifier updates the half of the action byte that the
    /// current TWS status selects and keeps the other half. A button the fresh
    /// state reports disabled also changes its enabled flag, which the legacy
    /// sends with a second `04 83` frame; the session sends both frames as one
    /// operation and the fresh read-back confirms the action and the flag. The
    /// enabled state comes from the reported flag or, for a layout whose
    /// registration ignores the flag, from the disabled action nibble.
    ///
    /// `action` is `None` to disable the button: a layout whose registration
    /// ignores the enabled flag writes the disabled action sentinel, and a
    /// layout that reports the flag disables through it. The A3945 registration
    /// has no individual disable — its double and long presses are not
    /// disablable and a single press disables the other side in the same user
    /// action — so its one-command disable is refused.
    pub fn family_button_write(
        self,
        button: FamilyButton,
        action: Option<u8>,
    ) -> Result<FamilyButtonWrite, ModelError> {
        if !self.model.capabilities().button_configuration_write {
            return Err(ModelError::InvalidButtonWrite);
        }
        let tws_connected = self.tws_connected.ok_or(ModelError::InvalidButtonWrite)?;
        let Some(actions) = self.model.family_button_actions(button) else {
            return Err(ModelError::InvalidButtonWrite);
        };
        if action.is_some_and(|action| !actions.contains(&action)) {
            return Err(ModelError::InvalidButtonWrite);
        }
        if action.is_none() && self.model == ModelDriver::A3945 {
            return Err(ModelError::ButtonUnavailable);
        }
        let status = self
            .family_buttons
            .and_then(|buttons| buttons.status(button))
            .ok_or(ModelError::InvalidButtonWrite)?;
        // A3953/A3954 ignore the reported enabled flag and use the action
        // nibble `0xF` as the disabled value. A3957 and the D1202 family have no
        // enabled byte at all, so their action write likewise enables or
        // disables the gesture without a second frame. Other layouts retain the
        // legacy `04 83` enable write.
        let ignores_enabled_flag = self.model.family_button_ignores_enabled_flag();
        let disabled = if ignores_enabled_flag {
            status.action(tws_connected) == DISABLED_ACTION
        } else {
            status.is_disabled(tws_connected)
        };
        let mut enabled = None;
        if disabled && !ignores_enabled_flag {
            match status.enabled(tws_connected) {
                Some(false) => {
                    let current = status.tws_enabled.map(|halves| {
                        let mut halves = halves;
                        halves[usize::from(!tws_connected)] = true;
                        halves
                    });
                    let byte = match (current, status.enabled) {
                        (Some(halves), _) => (u8::from(halves[1]) << 4) | u8::from(halves[0]),
                        (None, Some(_)) => 1,
                        (None, None) => return Err(ModelError::ButtonUnavailable),
                    };
                    let wire_id = self
                        .model
                        .button_wire_id(button)
                        .ok_or(ModelError::InvalidButtonWrite)?;
                    enabled = Some([button.side(), wire_id, byte]);
                }
                Some(true) => {}
                // The A3957 and the D1202 family report no enabled flag at all,
                // so the one action frame enables or disables the gesture and no
                // `04 83` follow-up exists.
                None if matches!(
                    self.model,
                    ModelDriver::A3957 | ModelDriver::D1202 | ModelDriver::D1202C
                ) => {}
                None => return Err(ModelError::ButtonUnavailable),
            }
        }
        let requested = action.unwrap_or(DISABLED_ACTION);
        let (connected_action, disconnected_action) = if tws_connected {
            (requested, status.disconnected_action)
        } else {
            (status.connected_action, requested)
        };
        let wire_id = self
            .model
            .button_wire_id(button)
            .ok_or(ModelError::InvalidButtonWrite)?;
        Ok(FamilyButtonWrite {
            body: vec![
                button.side(),
                wire_id,
                (disconnected_action << 4) | connected_action,
            ],
            enabled,
            expected: FamilyButtonExpectation {
                button,
                tws_connected,
                enabled: if ignores_enabled_flag {
                    None
                } else {
                    enabled.map(|_| true).or(status.enabled)
                },
                action: Some(requested),
            },
        })
    }

    /// Whether a fresh state reports the family button's expected action.
    ///
    /// The write resolved the changed action half from the fresh state it was
    /// encoded with, so the read-back compares that saved half. A reply that
    /// reports another TWS status must not select the other half: the two halves
    /// can carry different actions and the untouched one may already match. A
    /// layout that ignores the legacy enabled flag reports no flag, so its
    /// read-back is confirmed by the action alone; a reported flag must still
    /// match.
    pub fn family_button_write_matches(self, expected: FamilyButtonExpectation) -> bool {
        let Some(status) = self
            .family_buttons
            .and_then(|buttons| buttons.status(expected.button))
        else {
            return false;
        };
        expected
            .enabled
            .is_none_or(|enabled| status.enabled(expected.tws_connected) == Some(enabled))
            && expected
                .action
                .is_none_or(|action| status.action(expected.tws_connected) == action)
    }

    /// Checks that the model registers the reset-buttons action and reports the
    /// button state the action resets.
    pub fn button_reset(self) -> Result<(), ModelError> {
        if !self.model.capabilities().button_reset {
            return Err(ModelError::InvalidButtonReset);
        }
        let reports_buttons = self.buttons.is_some()
            || self.family_buttons.is_some()
            || self.dual_buttons.is_some()
            || self.paired.and_then(|paired| paired.buttons).is_some();
        if !reports_buttons {
            return Err(ModelError::InvalidButtonReset);
        }
        Ok(())
    }

    /// Builds the inverted buttons-enabled write of a paired model.
    ///
    /// The legacy setting is inverted: the wire flag disables all buttons. A
    /// model that reports the flag in its bulk state, such as the D1301, keeps
    /// the same wire body.
    pub fn buttons_enabled_write(self, enabled: bool) -> Result<[u8; 1], ModelError> {
        if !self.model.capabilities().buttons_enabled_write || self.buttons_enabled().is_none() {
            return Err(ModelError::InvalidButtonsEnabledWrite);
        }
        Ok([u8::from(!enabled)])
    }

    /// The buttons-enabled flag the state reports, whichever layout carries it.
    ///
    /// The paired layouts report it with the read-only paired settings; the
    /// D1301 reports it in its bulk-state settings snapshot.
    pub fn buttons_enabled(self) -> Option<bool> {
        self.paired
            .and_then(|paired| paired.buttons_enabled)
            .or(self.settings.buttons_enabled)
    }

    /// The LDAC flag the state reports, whichever layout carries it.
    ///
    /// The A3035/A3040 family reports the flag in its settings snapshot and the
    /// paired layouts report it with the paired read-only settings; those stay
    /// the source of truth so a contradicting snapshot cannot be overridden.
    /// The A3930/A3951 read the flag with the separate `01 7F` request and keep
    /// it in [`Self::ldac`].
    pub const fn ldac_enabled(&self) -> Option<bool> {
        match self.paired {
            Some(paired) => paired.ldac,
            None => match self.settings.ldac {
                Some(ldac) => Some(ldac),
                None => self.ldac,
            },
        }
    }

    /// Builds the LDAC flag write of a model that reports the flag it changes.
    pub fn ldac_write(self, enabled: bool) -> Result<[u8; 1], ModelError> {
        if !self.model.capabilities().ldac_write || self.ldac_enabled().is_none() {
            return Err(ModelError::InvalidLdacWrite);
        }
        Ok([u8::from(enabled)])
    }

    /// Whether a fresh read-back can confirm an LDAC write.
    ///
    /// The shared client availability rules report LDAC as read-only with one
    /// earbud, so the flag cannot be changed while the pair reports that they are
    /// not connected to each other. A model that does not report its TWS status is
    /// always available.
    pub fn ldac_write_available(self) -> bool {
        self.model.capabilities().ldac_write
            && match self.model {
                // The dual-battery models report TWS status as a host byte and a
                // connected byte; the write needs a confirmed connected pair.
                ModelDriver::A3936
                | ModelDriver::A3952
                | ModelDriver::A3953
                | ModelDriver::A3954
                | ModelDriver::A3957 => self.tws_connected == Some(true),
                _ => self.tws_connected != Some(false),
            }
    }

    /// Builds one paired-layout button gesture's action write and the half a
    /// read-back must report.
    ///
    /// The action id is packed into the half byte the reported TWS status
    /// selects at build time, keeping the other half as the device reported it.
    /// The state must report the gesture with a known action byte: an unknown
    /// byte refuses the write before any frame is sent. The `0xF` disabled
    /// marker is a known value and is replaced by the requested action, which is
    /// how the legacy action write enables a disabled gesture.
    pub fn paired_button_write(
        self,
        button: Button,
        gesture: Gesture,
        action: u8,
    ) -> Result<PairedButtonWrite, ModelError> {
        if !self
            .model
            .paired_button_action_supported(button, gesture, action)
        {
            return Err(ModelError::InvalidButtonWrite);
        }
        self.paired_button_write_in(PairedButtonTable::Standard, button, gesture, Some(action))
    }

    /// Builds one call-button action write of the A3330.
    ///
    /// The second legacy table lives in the same state response but is written
    /// with its own `04 87` command. The body has the same side, button id and
    /// packed TWS action byte as the main table; the action id must come from
    /// the table, and `None` writes the known `0xF` disabled marker.
    pub fn call_button_write(
        self,
        button: Button,
        gesture: Gesture,
        action: Option<u8>,
    ) -> Result<PairedButtonWrite, ModelError> {
        if !self.model.call_button_supported(button, gesture)
            || action.is_some_and(|action| {
                !self
                    .model
                    .call_button_action_supported(button, gesture, action)
            })
        {
            return Err(ModelError::InvalidButtonWrite);
        }
        self.paired_button_write_in(PairedButtonTable::Call, button, gesture, action)
    }

    /// Builds a paired-layout button write from the reported action byte.
    fn paired_button_write_in(
        self,
        table: PairedButtonTable,
        button: Button,
        gesture: Gesture,
        action: Option<u8>,
    ) -> Result<PairedButtonWrite, ModelError> {
        let status = self
            .paired
            .and_then(|paired| table.configuration(paired))
            .and_then(|buttons| buttons.status(button, gesture))
            .ok_or(ModelError::InvalidButtonWrite)?;
        let tws_connected = self.tws_connected.ok_or(ModelError::InvalidButtonWrite)?;
        let action_byte = action.unwrap_or(DISABLED_ACTION);
        let packed = if tws_connected {
            (status.raw() & 0xF0) | action_byte
        } else {
            (action_byte << 4) | (status.raw() & 0x0F)
        };
        Ok(PairedButtonWrite {
            body: [button.side(), gesture.button_id(), packed],
            expected: PairedButtonExpectation {
                button,
                gesture,
                tws_connected,
                action,
                table,
            },
        })
    }

    /// Whether a fresh paired state reports the action a write changed.
    pub fn paired_button_write_matches(self, expected: PairedButtonExpectation) -> bool {
        self.model.capabilities().button_configuration_write
            && self.paired.is_some()
            && expected.matches(self)
    }

    /// Builds one colorful-light field write from the legacy builder.
    ///
    /// The current state must report the field with a recognized value, and a
    /// brightness or auto-off duration outside the model's scale is refused
    /// instead of being clamped silently.
    pub fn colorful_lights_write(
        self,
        setting: ColorfulLightsSetting,
    ) -> Result<ColorfulLightsWrite, ModelError> {
        if !self.model.capabilities().colorful_lights_write {
            return Err(ModelError::InvalidColorfulLightsWrite);
        }
        let lights = self
            .paired
            .and_then(|paired| paired.colorful_lights)
            .ok_or(ModelError::InvalidColorfulLightsWrite)?;
        let (body, len) = match setting {
            ColorfulLightsSetting::Enabled(enabled) => {
                lights
                    .enabled
                    .ok_or(ModelError::InvalidColorfulLightsWrite)?;
                ([u8::from(enabled), 0, 0], 1)
            }
            ColorfulLightsSetting::Brightness(brightness) => {
                if !(1..=10).contains(&brightness) {
                    return Err(ModelError::InvalidColorfulLightsWrite);
                }
                lights
                    .brightness
                    .ok_or(ModelError::InvalidColorfulLightsWrite)?;
                ([brightness, 0, 0], 1)
            }
            ColorfulLightsSetting::AutoLightsOffMinutes(minutes) => {
                if !(1..=120).contains(&minutes) {
                    return Err(ModelError::InvalidColorfulLightsWrite);
                }
                lights
                    .auto_lights_off_minutes
                    .ok_or(ModelError::InvalidColorfulLightsWrite)?;
                ([minutes, 0, 0], 1)
            }
            ColorfulLightsSetting::Mode(mode) => {
                lights.mode.ok_or(ModelError::InvalidColorfulLightsWrite)?;
                ([mode.wire(), 0, 0], 1)
            }
            ColorfulLightsSetting::Color(color) => ([color.red, color.green, color.blue], 3),
        };
        Ok(ColorfulLightsWrite::new(body, len, setting))
    }

    /// Builds the volume-balance write of the A3876.
    ///
    /// The balance must be inside the legacy six-step range and the current
    /// state must report a recognized byte.
    pub fn volume_balance_write(self, balance: i8) -> Result<VolumeBalanceWrite, ModelError> {
        if !self.model.capabilities().volume_balance_write || !(-6..=6).contains(&balance) {
            return Err(ModelError::InvalidVolumeBalanceWrite);
        }
        self.paired
            .and_then(|paired| paired.volume_balance)
            .ok_or(ModelError::InvalidVolumeBalanceWrite)?;
        Ok(VolumeBalanceWrite {
            body: [u8::try_from(balance + 100).expect("range 94-106 fits in u8")],
            expected: balance,
        })
    }

    /// Builds the six-byte ambient-mode write of a dual-battery model.
    ///
    /// The device receives the whole sound-mode block; only the ambient mode
    /// changes and every other byte keeps the value the device reported.
    pub fn dual_sound_mode_write(self, mode: SoundMode) -> Result<Vec<u8>, ModelError> {
        let Some(SoundModeControls::Dual(block)) = self.sound_mode_controls else {
            return Err(ModelError::InvalidSoundModeWrite);
        };
        let body = match self.model {
            ModelDriver::A3936 => a3936::sound_mode_write(mode, block)?,
            ModelDriver::A3952 => a3952::sound_mode_write(mode, block)?,
            ModelDriver::A3968 => a3968::sound_mode_write(mode, block)?,
            _ => return Err(ModelError::InvalidSoundModeWrite),
        };
        Ok(body.to_vec())
    }

    /// The action the model reports for one dual-battery button in the current
    /// TWS state.
    ///
    /// A disabled button and an action the legacy registration does not offer
    /// both report no action.
    pub fn dual_button_action(self, button: DualButton) -> Option<u8> {
        let tws = self.tws_status?;
        let action = self.dual_buttons?.status(button).reported_action(tws)?;
        self.model
            .dual_button_action_supported(button, action)
            .then_some(action)
    }

    /// Builds the per-button write sequence for the reported TWS state.
    ///
    /// The written action byte preserves the other TWS half. A model whose
    /// legacy registration marks a disabled button with `0x0F` changes only the
    /// action byte; a model that reports per-button enabled bytes changes the
    /// enabled byte with `04 83` as well. Enabling a disabled button and changing
    /// its action at once is the legacy two-frame sequence: the action frame
    /// followed by the enabled-flag frame. A fresh read-back must report the
    /// complete expected status, including the preserved other half.
    pub fn dual_button_write(
        self,
        button: DualButton,
        action: Option<u8>,
    ) -> Result<DualButtonWrite, ModelError> {
        if !self.model.capabilities().button_configuration_write {
            return Err(ModelError::InvalidButtonWrite);
        }
        let tws = self.tws_status.ok_or(ModelError::ButtonUnavailable)?;
        let statuses = self.dual_buttons.ok_or(ModelError::ButtonUnavailable)?;
        let current = statuses.status(button);
        let enabled_flags = self.model.button_enabled_flags();
        let write = match action {
            Some(action) => {
                if !self.model.dual_button_action_supported(button, action) {
                    return Err(ModelError::InvalidButtonWrite);
                }
                let with_action = current.with_current_action(tws, action);
                if !enabled_flags || current.is_enabled(tws) {
                    DualButtonWrite {
                        command: BUTTON_CONFIGURATION_COMMAND,
                        body: [button.side(), button.button_id(), with_action.action_byte()],
                        follow_up: None,
                        expected: with_action,
                    }
                } else {
                    // The legacy sequence writes the action first and enables the
                    // button afterwards.
                    let expected = with_action.with_current_enabled(tws, true);
                    let enabled = expected
                        .enabled_byte()
                        .ok_or(ModelError::InvalidButtonWrite)?;
                    DualButtonWrite {
                        command: BUTTON_CONFIGURATION_COMMAND,
                        body: [button.side(), button.button_id(), expected.action_byte()],
                        follow_up: Some(ButtonWriteFrame {
                            command: BUTTON_ENABLED_COMMAND,
                            body: [button.side(), button.button_id(), enabled],
                        }),
                        expected,
                    }
                }
            }
            None if enabled_flags => {
                // Disabling keeps the action byte and clears only the enabled
                // half of the reported TWS state.
                let expected = current.with_current_enabled(tws, false);
                let enabled = expected
                    .enabled_byte()
                    .ok_or(ModelError::InvalidButtonWrite)?;
                DualButtonWrite {
                    command: BUTTON_ENABLED_COMMAND,
                    body: [button.side(), button.button_id(), enabled],
                    follow_up: None,
                    expected,
                }
            }
            None => {
                let expected = current.with_current_action(tws, ButtonAction::DISABLED);
                DualButtonWrite {
                    command: BUTTON_CONFIGURATION_COMMAND,
                    body: [button.side(), button.button_id(), expected.action_byte()],
                    follow_up: None,
                    expected,
                }
            }
        };
        Ok(write)
    }

    /// Whether a fresh state reports the expected dual-battery button status.
    pub fn dual_button_write_matches(
        self,
        button: DualButton,
        expected: DualButtonStatus,
    ) -> Option<bool> {
        Some(self.dual_buttons?.status(button) == expected)
    }

    /// Builds the ambient sound mode cycle write for the reported TWS state.
    ///
    /// A TWS-variant model changes the cycle of the currently reported TWS
    /// state and preserves the other variant; the shared-variant models carry
    /// one cycle for both TWS states. The expected value is what a fresh
    /// read-back must report.
    pub fn ambient_sound_mode_cycle_write(
        self,
        cycle: AmbientSoundModeCycle,
    ) -> Result<AmbientSoundModeCycleWrite, ModelError> {
        if !self.model.capabilities().ambient_sound_mode_cycle_write {
            return Err(ModelError::InvalidAmbientSoundModeCycleWrite);
        }
        let current = self
            .ambient_sound_mode_cycle
            .ok_or(ModelError::InvalidAmbientSoundModeCycleWrite)?;
        let (body, expected) = match current {
            AmbientSoundModeCycleState::Shared(_) => {
                (cycle.encode(), AmbientSoundModeCycleState::Shared(cycle))
            }
            AmbientSoundModeCycleState::Tws {
                enabled,
                disconnected,
            } => {
                let tws = self
                    .tws_status
                    .ok_or(ModelError::InvalidAmbientSoundModeCycleWrite)?;
                let (enabled, disconnected) = if tws.connected == Some(true) {
                    (cycle, disconnected)
                } else {
                    (enabled, cycle)
                };
                (
                    (disconnected.encode() << 4) | enabled.encode(),
                    AmbientSoundModeCycleState::Tws {
                        enabled,
                        disconnected,
                    },
                )
            }
        };
        Ok(AmbientSoundModeCycleWrite {
            body: [body],
            expected,
        })
    }

    /// Whether a fresh state reports the expected ambient sound mode cycle.
    pub fn ambient_sound_mode_cycle_matches(self, expected: AmbientSoundModeCycleState) -> bool {
        self.ambient_sound_mode_cycle == Some(expected)
    }
}

/// Battery percentages, with absent components represented by `None`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BatteryLevels {
    /// Battery percentage for a device with a single battery.
    pub device: Option<u8>,
    /// Left earbud percentage.
    pub left: Option<u8>,
    /// Right earbud percentage.
    pub right: Option<u8>,
    /// Charging case percentage.
    pub case: Option<u8>,
}

/// Sound mode values reported by the device.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SoundMode {
    /// Active noise canceling.
    NoiseCanceling,
    /// Transparency.
    Transparency,
    /// Normal sound.
    Normal,
    /// Airplane mode.
    AirplaneMode,
}

/// The P40i immersive-experience value.
///
/// The legacy driver records the measured write value and notes that the state
/// update does not report the current experience, so this setting is write-only.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ImmersiveExperience {
    /// Immersive experience disabled.
    Disabled,
    /// Gaming mode.
    GamingMode,
    /// Movie mode.
    MovieMode,
}

impl ImmersiveExperience {
    /// The one-byte wire value of the immersive experience.
    pub const fn wire(self) -> u8 {
        match self {
            Self::Disabled => 0,
            Self::GamingMode => 1,
            Self::MovieMode => 2,
        }
    }

    /// Returns the stable CLI identifier.
    pub const fn code(self) -> &'static str {
        match self {
            Self::Disabled => "Disabled",
            Self::GamingMode => "GamingMode",
            Self::MovieMode => "MovieMode",
        }
    }
}

/// Transparency sub-mode of the measured extended sound modes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TransparencyMode {
    /// Fully transparent.
    FullyTransparent,
    /// Vocal mode.
    VocalMode,
}

impl TransparencyMode {
    /// The wire value of the sub-mode.
    pub const fn wire(self) -> u8 {
        match self {
            Self::FullyTransparent => 0,
            Self::VocalMode => 1,
        }
    }

    /// Returns the stable code.
    pub const fn code(self) -> &'static str {
        match self {
            Self::FullyTransparent => "FullyTransparent",
            Self::VocalMode => "VocalMode",
        }
    }

    fn decode(byte: u8) -> Option<Self> {
        match byte {
            0 => Some(Self::FullyTransparent),
            1 => Some(Self::VocalMode),
            _ => None,
        }
    }
}

/// Noise-canceling sub-mode of the measured extended sound modes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NoiseCancelingMode {
    /// Manual level.
    Manual,
    /// Adaptive level.
    Adaptive,
    /// Transportation scenario selector.
    Transportation,
    /// Multi-scene scenario selector.
    MultiScene,
}

impl NoiseCancelingMode {
    /// The wire value of the sub-mode.
    pub const fn wire(self) -> u8 {
        match self {
            Self::Manual => 0,
            Self::Adaptive => 1,
            Self::Transportation | Self::MultiScene => 2,
        }
    }

    /// Returns the stable code.
    pub const fn code(self) -> &'static str {
        match self {
            Self::Manual => "Manual",
            Self::Adaptive => "Adaptive",
            Self::Transportation => "Transportation",
            Self::MultiScene => "MultiScene",
        }
    }

    fn decode(model: ModelDriver, byte: u8) -> Option<Self> {
        match (model, byte) {
            (
                ModelDriver::A3947
                | ModelDriver::A3955
                | ModelDriver::A3957
                | ModelDriver::A3936
                | ModelDriver::A3952
                | ModelDriver::A3968,
                0,
            ) => Some(Self::Manual),
            (
                ModelDriver::A3947
                | ModelDriver::A3955
                | ModelDriver::A3957
                | ModelDriver::A3936
                | ModelDriver::A3952
                | ModelDriver::A3968,
                1,
            ) => Some(Self::Adaptive),
            (ModelDriver::A3947 | ModelDriver::A3957, 2) => Some(Self::Transportation),
            (ModelDriver::A3955, 2) => Some(Self::MultiScene),
            _ => None,
        }
    }
}

/// Transportation scenario of the Liberty 4 NC noise-canceling sub-mode.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TransportationMode {
    /// Plane.
    Plane,
    /// Train.
    Train,
    /// Bus.
    Bus,
    /// Car.
    Car,
}

impl TransportationMode {
    /// The wire value of the scenario.
    pub const fn wire(self) -> u8 {
        match self {
            Self::Plane => 0,
            Self::Train => 1,
            Self::Bus => 2,
            Self::Car => 3,
        }
    }

    /// Returns the stable code.
    pub const fn code(self) -> &'static str {
        match self {
            Self::Plane => "Plane",
            Self::Train => "Train",
            Self::Bus => "Bus",
            Self::Car => "Car",
        }
    }

    fn decode(byte: u8) -> Option<Self> {
        match byte {
            0 => Some(Self::Plane),
            1 => Some(Self::Train),
            2 => Some(Self::Bus),
            3 => Some(Self::Car),
            _ => None,
        }
    }
}

/// Multi-scene scenario of the P40i noise-canceling sub-mode.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MultiSceneNoiseCanceling {
    /// Transport.
    Transport,
    /// Outdoor.
    Outdoor,
    /// Indoor.
    Indoor,
    /// The legacy parser accepts the value but the setting table does not offer it.
    Custom,
}

impl MultiSceneNoiseCanceling {
    /// The wire value of the scenario.
    pub const fn wire(self) -> u8 {
        match self {
            Self::Transport => 0,
            Self::Outdoor => 1,
            Self::Indoor => 2,
            Self::Custom => 3,
        }
    }

    /// Whether the legacy setting table offers the scenario for a write.
    pub const fn is_selectable(self) -> bool {
        !matches!(self, Self::Custom)
    }

    /// Returns the stable code.
    pub const fn code(self) -> &'static str {
        match self {
            Self::Transport => "Transport",
            Self::Outdoor => "Outdoor",
            Self::Indoor => "Indoor",
            Self::Custom => "Custom",
        }
    }

    fn decode(byte: u8) -> Option<Self> {
        match byte {
            0 => Some(Self::Transport),
            1 => Some(Self::Outdoor),
            2 => Some(Self::Indoor),
            3 => Some(Self::Custom),
            _ => None,
        }
    }
}

/// Noise-canceling sub-mode of the shared four-byte ambient sound-mode block.
///
/// The values are the legacy `NoiseCancelingMode` byte order. The A3027, A3030,
/// A3028, A3029 and A3031 register the `Transport`, `Indoor` and `Outdoor`
/// entries; the fourth parser value (`Custom`) is not a selectable setting and
/// is represented only as an unknown state byte.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AmbientNoiseCancelingMode {
    /// Transport scenario.
    Transport,
    /// Outdoor scenario.
    Outdoor,
    /// Indoor scenario.
    Indoor,
}

impl AmbientNoiseCancelingMode {
    /// The wire value of the sub-mode.
    pub const fn wire(self) -> u8 {
        match self {
            Self::Transport => 0,
            Self::Outdoor => 1,
            Self::Indoor => 2,
        }
    }

    /// Returns the stable CLI identifier.
    pub const fn code(self) -> &'static str {
        match self {
            Self::Transport => "Transport",
            Self::Outdoor => "Outdoor",
            Self::Indoor => "Indoor",
        }
    }

    /// Decodes a selectable mode; the parser's fourth value stays unknown.
    fn decode(byte: u8) -> Option<Self> {
        match byte {
            0 => Some(Self::Transport),
            1 => Some(Self::Outdoor),
            2 => Some(Self::Indoor),
            _ => None,
        }
    }
}

/// One extended sound-mode field the session can write on its own step.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExtendedSoundModeSetting {
    /// Transparency sub-mode.
    Transparency(TransparencyMode),
    /// Noise-canceling sub-mode.
    NoiseCanceling(NoiseCancelingMode),
    /// Manual noise-canceling level on the device's one-to-five scale.
    ManualNoiseCanceling(u8),
    /// Transportation scenario.
    Transportation(TransportationMode),
    /// Multi-scene scenario.
    MultiScene(MultiSceneNoiseCanceling),
    /// Wind-noise suppression flag.
    WindNoiseSuppression(bool),
    /// Environment detection flag.
    EnvironmentDetection(bool),
}

impl ExtendedSoundModeSetting {
    /// The field name used in the typed migration refusal and in diagnostics.
    pub const fn code(self) -> &'static str {
        match self {
            Self::Transparency(_) => "transparency mode",
            Self::NoiseCanceling(_) => "noise canceling mode",
            Self::ManualNoiseCanceling(_) => "manual noise canceling",
            Self::Transportation(_) => "transportation mode",
            Self::MultiScene(_) => "multi-scene noise canceling",
            Self::WindNoiseSuppression(_) => "wind noise suppression",
            Self::EnvironmentDetection(_) => "environment detection",
        }
    }
}

/// The complete final control block a read-back must report for a sub-mode write.
///
/// The Liberty models report a seven-byte block and the six-button dual-battery
/// models the shared six-byte block; the session keeps one expectation and one
/// dispatch path for both widths.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExtendedSubmodeControls {
    /// The seven-byte control block of the A3947, A3955 and A3957.
    Seven([u8; 7]),
    /// The shared six-byte block of the A3936, A3952 and A3968.
    Six([u8; 6]),
    /// The six-byte sound-mode block of the A3953.
    A3953([u8; 6]),
}

/// The decoded seven-byte extended sound-mode block of the Liberty 4 NC and P40i.
///
/// Every field the legacy parser accepts is decoded into a value; a byte outside
/// the documented set decodes as `None`, never as a known default. The raw block
/// is kept so a sub-mode write can echo the fields it does not change.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ExtendedSoundModes {
    block: [u8; 7],
    /// Manual noise-canceling level, when the state reports a documented value.
    pub manual_noise_canceling: Option<u8>,
    /// Adaptive noise-canceling level, when the state reports a documented value.
    pub adaptive_noise_canceling: Option<u8>,
    /// Transparency sub-mode.
    pub transparency_mode: Option<TransparencyMode>,
    /// Noise-canceling sub-mode.
    pub noise_canceling_mode: Option<NoiseCancelingMode>,
    /// Wind-noise suppression flag.
    pub wind_noise_suppression: Option<bool>,
    /// Wind-noise detection flag.
    pub wind_noise_detected: Option<bool>,
    /// Environment-detection flag of the Liberty 4 NC.
    pub environment_detection: Option<bool>,
    /// Transportation scenario of the Liberty 4 NC.
    pub transportation_mode: Option<TransportationMode>,
    /// Multi-scene scenario of the P40i.
    pub multi_scene_noise_canceling: Option<MultiSceneNoiseCanceling>,
    /// Adaptive-sensitivity byte of the P40i, read-only for the pilot.
    pub adaptive_sensitivity_level: Option<u8>,
}

impl ExtendedSoundModes {
    /// Builds the single-step write for one sub-mode from a fresh block.
    fn with_change(
        self,
        model: ModelDriver,
        setting: ExtendedSoundModeSetting,
        ambient: SoundMode,
    ) -> Result<[u8; 7], ModelError> {
        let mut block = self.block;
        match setting {
            ExtendedSoundModeSetting::Transparency(value) => {
                if ambient != SoundMode::Transparency {
                    return Err(ModelError::AncSubmodeMigration(setting.code()));
                }
                block[2] = value.wire();
            }
            ExtendedSoundModeSetting::NoiseCanceling(value) => {
                if !model.supports_extended_sound_mode(setting) {
                    return Err(ModelError::InvalidSoundModeWrite);
                }
                if ambient != SoundMode::NoiseCanceling {
                    return Err(ModelError::AncSubmodeMigration(setting.code()));
                }
                block[3] = value.wire();
            }
            ExtendedSoundModeSetting::ManualNoiseCanceling(level) => {
                if !(1..=5).contains(&level) {
                    return Err(ModelError::InvalidSoundModeWrite);
                }
                if ambient != SoundMode::NoiseCanceling {
                    return Err(ModelError::AncSubmodeMigration(setting.code()));
                }
                match self.noise_canceling_mode {
                    Some(NoiseCancelingMode::Manual) => {}
                    Some(_) => return Err(ModelError::AncSubmodeMigration(setting.code())),
                    None => {
                        return Err(ModelError::UnknownSoundModeField("noise canceling mode"));
                    }
                }
                block[1] = (level << 4) | (block[1] & 0x0f);
            }
            ExtendedSoundModeSetting::Transportation(value) => {
                if model != ModelDriver::A3947 {
                    return Err(ModelError::InvalidSoundModeWrite);
                }
                match self.noise_canceling_mode {
                    Some(NoiseCancelingMode::Transportation) => {}
                    Some(_) => return Err(ModelError::AncSubmodeMigration(setting.code())),
                    None => {
                        return Err(ModelError::UnknownSoundModeField("noise canceling mode"));
                    }
                }
                block[6] = value.wire();
            }
            ExtendedSoundModeSetting::MultiScene(value) => {
                if model != ModelDriver::A3955 || !value.is_selectable() {
                    return Err(ModelError::InvalidSoundModeWrite);
                }
                match self.noise_canceling_mode {
                    Some(NoiseCancelingMode::MultiScene) => {}
                    Some(_) => return Err(ModelError::AncSubmodeMigration(setting.code())),
                    None => {
                        return Err(ModelError::UnknownSoundModeField("noise canceling mode"));
                    }
                }
                block[6] = value.wire();
            }
            ExtendedSoundModeSetting::WindNoiseSuppression(enabled) => {
                if !matches!(ambient, SoundMode::NoiseCanceling | SoundMode::Transparency) {
                    return Err(ModelError::AncSubmodeMigration(setting.code()));
                }
                block[4] = (block[4] & !1) | u8::from(enabled);
            }
            ExtendedSoundModeSetting::EnvironmentDetection(enabled) => {
                if model != ModelDriver::A3947 {
                    return Err(ModelError::InvalidSoundModeWrite);
                }
                match self.noise_canceling_mode {
                    Some(NoiseCancelingMode::Adaptive) => {}
                    Some(_) => return Err(ModelError::AncSubmodeMigration(setting.code())),
                    None => {
                        return Err(ModelError::UnknownSoundModeField("noise canceling mode"));
                    }
                }
                block[5] = u8::from(enabled);
            }
        }
        Ok(block)
    }

    /// The sub-mode value the fresh block reports for the requested field.
    pub fn observed(self, setting: ExtendedSoundModeSetting) -> Option<ExtendedSoundModeSetting> {
        match setting {
            ExtendedSoundModeSetting::Transparency(_) => self
                .transparency_mode
                .map(ExtendedSoundModeSetting::Transparency),
            ExtendedSoundModeSetting::NoiseCanceling(_) => self
                .noise_canceling_mode
                .map(ExtendedSoundModeSetting::NoiseCanceling),
            ExtendedSoundModeSetting::ManualNoiseCanceling(_) => self
                .manual_noise_canceling
                .map(ExtendedSoundModeSetting::ManualNoiseCanceling),
            ExtendedSoundModeSetting::Transportation(_) => self
                .transportation_mode
                .map(ExtendedSoundModeSetting::Transportation),
            ExtendedSoundModeSetting::MultiScene(_) => self
                .multi_scene_noise_canceling
                .map(ExtendedSoundModeSetting::MultiScene),
            ExtendedSoundModeSetting::WindNoiseSuppression(_) => self
                .wind_noise_suppression
                .map(ExtendedSoundModeSetting::WindNoiseSuppression),
            ExtendedSoundModeSetting::EnvironmentDetection(_) => self
                .environment_detection
                .map(ExtendedSoundModeSetting::EnvironmentDetection),
        }
    }
}

impl SoundMode {
    fn decode(byte: u8) -> Result<Self, ModelError> {
        match byte {
            0 => Ok(Self::NoiseCanceling),
            1 => Ok(Self::Transparency),
            2 => Ok(Self::Normal),
            3 => Ok(Self::AirplaneMode),
            _ => Err(ModelError::UnknownSoundMode),
        }
    }

    /// The wire value of the ambient sound mode.
    pub const fn wire(self) -> u8 {
        match self {
            Self::NoiseCanceling => 0,
            Self::Transparency => 1,
            Self::Normal => 2,
            Self::AirplaneMode => 3,
        }
    }

    /// Returns the stable CLI identifier.
    pub const fn code(self) -> &'static str {
        match self {
            Self::NoiseCanceling => "NoiseCanceling",
            Self::Transparency => "Transparency",
            Self::Normal => "Normal",
            Self::AirplaneMode => "AirplaneMode",
        }
    }
}

/// Sound mode and position of an A3954 snapshot or write.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SoundModeSetting {
    /// Ambient sound mode.
    pub mode: SoundMode,
    /// Position on the device's sound-mode scale.
    pub position: u8,
}

impl SoundModeSetting {
    /// The measured normal-mode position.
    pub const NORMAL: Self = Self {
        mode: SoundMode::Normal,
        position: 6,
    };
    /// Noise canceling at the highest measured position.
    pub const NOISE_CANCELING: Self = Self {
        mode: SoundMode::NoiseCanceling,
        position: 11,
    };

    fn is_writable(self) -> bool {
        matches!(
            (self.mode, self.position),
            (SoundMode::Normal, 6)
                | (SoundMode::NoiseCanceling, 7..=11)
                | (SoundMode::Transparency, 1..=5)
        )
    }
}

/// Playback mode of the spatial-audio stage.
///
/// The enum is the shared spelling of the setting, not a wire format: the
/// A3953 offers `Music` and `Movie`, the A3954 offers the whole measured set,
/// and each driver accepts only the values its legacy registration exposes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SpatialAudioMode {
    /// Music.
    Music,
    /// Podcast.
    Podcast,
    /// Movie.
    Movie,
    /// Gaming.
    Gaming,
}

impl SpatialAudioMode {
    /// Returns the stable CLI identifier.
    pub const fn code(self) -> &'static str {
        match self {
            Self::Music => "Music",
            Self::Podcast => "Podcast",
            Self::Movie => "Movie",
            Self::Gaming => "Gaming",
        }
    }
}

/// The stage variant of the spatial-audio controls.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SpatialAudioMusicMode {
    /// The stage stays fixed to the head.
    Fixed,
    /// The stage follows head movement.
    HeadTracking,
}

impl SpatialAudioMusicMode {
    /// Returns the stable CLI identifier.
    pub const fn code(self) -> &'static str {
        match self {
            Self::Fixed => "Fixed",
            Self::HeadTracking => "HeadTracking",
        }
    }

    pub(crate) const fn wire(self) -> u8 {
        match self {
            Self::Fixed => 1,
            Self::HeadTracking => 2,
        }
    }
}

/// Spatial-audio controls carried by a model's state and write.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SpatialAudioState {
    /// Whether spatial audio is enabled.
    pub enabled: bool,
    /// The playback mode the stage is tuned for.
    pub mode: SpatialAudioMode,
    /// The stage variant: fixed or head tracking.
    ///
    /// `None` when the model's spatial-audio setting carries no stage variant
    /// (the D1202 family): the value is absent rather than defaulted, so an
    /// unknown stage can never confirm a tracking request.
    pub music_mode: Option<SpatialAudioMusicMode>,
}

/// Shared spatial-audio request accepted by the session for every model.
///
/// The request names only the controls it changes: a field left `None` keeps
/// the value of the fresh confirmed state, so a request never substitutes a
/// default for a control the caller did not ask to change.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SpatialAudioWrite {
    /// Whether spatial audio is enabled.
    pub enabled: bool,
    /// The requested playback mode, or none to keep the confirmed one.
    pub mode: Option<SpatialAudioMode>,
    /// The requested stage variant, or none to keep the confirmed one.
    pub music_mode: Option<SpatialAudioMusicMode>,
}

/// One resolved spatial-audio request and the controls its read-back must report.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SpatialAudioCommand {
    command: [u8; 2],
    body: Vec<u8>,
    expected: SpatialAudioState,
}

impl SpatialAudioCommand {
    pub(crate) fn new(command: [u8; 2], body: Vec<u8>, expected: SpatialAudioState) -> Self {
        Self {
            command,
            body,
            expected,
        }
    }

    /// The wire command the driver selected for this request.
    pub const fn command(&self) -> [u8; 2] {
        self.command
    }

    /// The command body the driver encoded.
    pub fn body(&self) -> &[u8] {
        &self.body
    }

    /// The controls a fresh state response must report after the request.
    pub const fn expected(&self) -> SpatialAudioState {
        self.expected
    }
}

/// Four-byte A3954 sound-mode write.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SoundModeWrite {
    setting: SoundModeSetting,
    airplane_mode: u8,
    wind_noise_suppression: bool,
}

impl SoundModeWrite {
    fn new(
        setting: SoundModeSetting,
        airplane_mode: u8,
        wind_noise_suppression: bool,
    ) -> Result<Self, ModelError> {
        if airplane_mode > 1 || !setting.is_writable() {
            return Err(ModelError::InvalidSoundModeWrite);
        }
        Ok(Self {
            setting,
            airplane_mode,
            wind_noise_suppression,
        })
    }

    /// Parses the command body as received by the virtual A3954.
    pub fn decode(body: &[u8]) -> Result<Self, ModelError> {
        let [mode, position, airplane_mode, wind @ 0..=1] = body else {
            return Err(ModelError::InvalidSoundModeWrite);
        };
        Self::new(
            SoundModeSetting {
                mode: SoundMode::decode(*mode)?,
                position: *position,
            },
            *airplane_mode,
            *wind != 0,
        )
    }

    /// Encodes the four controls accepted by the device.
    pub const fn bytes(self) -> [u8; 4] {
        [
            self.setting.mode.wire(),
            self.setting.position,
            self.airplane_mode,
            self.wind_noise_suppression as u8,
        ]
    }

    /// Applies the command to a virtual A3954's state payload.
    pub fn apply_to_state(self, body: &mut [u8]) -> Result<(), ModelError> {
        if body.len() < A3954_STATE_LENGTH {
            return Err(ModelError::IncompleteState);
        }
        body[A3954_SOUND_MODE] = self.setting.mode.wire();
        body[A3954_SOUND_MODE + 1] = self.setting.position;
        body[A3954_SOUND_MODE + 2] = self.airplane_mode;
        let wind = &mut body[A3954_SOUND_MODE + 3];
        *wind = (*wind & !1) | u8::from(self.wind_noise_suppression);
        Ok(())
    }
}

/// Number of equalizer band gains in the measured models' curves.
pub const EQUALIZER_BANDS: usize = 10;

/// Lowest measured band gain, in tenths of a decibel.
pub const EQUALIZER_MIN_GAIN: i16 = -120;

/// Highest measured band gain, in tenths of a decibel.
pub const EQUALIZER_MAX_GAIN: i16 = 134;

/// An equalizer curve: the preset it belongs to and the gain of every band.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EqualizerSetting {
    /// The preset the curve belongs to, such as the custom profile marker.
    pub preset_id: u16,
    /// Band gains from the lowest band, in tenths of a decibel.
    pub volume_adjustments: [i16; EQUALIZER_BANDS],
}

impl EqualizerSetting {
    /// Whether every band gain can be sent without changing its value.
    pub fn is_writable(self) -> bool {
        self.volume_adjustments
            .iter()
            .all(|gain| (EQUALIZER_MIN_GAIN..=EQUALIZER_MAX_GAIN).contains(gain))
    }

    /// Encodes one band gain in the measured wire scale.
    pub(crate) fn band_byte(gain: i16) -> u8 {
        band_byte(gain)
    }

    /// Decodes one band gain from the measured wire scale.
    pub(crate) fn band_gain(byte: u8) -> i16 {
        band_gain(byte)
    }
}

/// One earbud side whose button is configured.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Button {
    /// The left earbud's button.
    Left,
    /// The right earbud's button.
    Right,
}

impl Button {
    /// The legacy side byte of the per-button write: zero for the left earbud.
    pub const fn side(self) -> u8 {
        match self {
            Self::Left => 0,
            Self::Right => 1,
        }
    }

    /// The stable CLI identifier.
    pub const fn code(self) -> &'static str {
        match self {
            Self::Left => "Left",
            Self::Right => "Right",
        }
    }
}

/// One press gesture of a button.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Gesture {
    /// A single press.
    Single,
    /// A double press.
    Double,
    /// A triple press.
    Triple,
    /// A long press.
    Long,
}

impl Gesture {
    /// The legacy button id byte of the per-button write.
    pub const fn button_id(self) -> u8 {
        match self {
            Self::Double => 0,
            Self::Long => 1,
            Self::Single => 2,
            Self::Triple => 5,
        }
    }

    /// The stable CLI identifier.
    pub const fn code(self) -> &'static str {
        match self {
            Self::Single => "Single",
            Self::Double => "Double",
            Self::Triple => "Triple",
            Self::Long => "Long",
        }
    }
}

/// Reported state of one modeled button entry.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ButtonStatus {
    enabled: Option<bool>,
    action: u8,
    packed: bool,
}

impl ButtonStatus {
    /// Builds one entry from the state layout.
    ///
    /// `enabled` is `None` when the flag byte is not recognized; `packed` tells
    /// whether the action byte holds the connected and disconnected halves.
    pub(crate) const fn new(enabled: Option<bool>, action: u8, packed: bool) -> Self {
        Self {
            enabled,
            action,
            packed,
        }
    }

    /// The reported enabled flag, or `None` when the state does not report one
    /// or carries an unrecognized value.
    pub const fn enabled(self) -> Option<bool> {
        self.enabled
    }

    /// Whether the action byte packs both TWS halves.
    pub const fn packed(self) -> bool {
        self.packed
    }

    /// The action id for the reported TWS status.
    ///
    /// A single-action entry returns its one id; a packed entry returns the
    /// selected half.
    pub const fn action(self, tws_connected: bool) -> u8 {
        if !self.packed {
            return self.action;
        }
        if tws_connected {
            self.action & 0x0F
        } else {
            self.action >> 4
        }
    }

    /// The reported action byte before the TWS halves are split.
    pub const fn raw_action(self) -> u8 {
        self.action
    }
}

/// The button entries a family state reports, in the legacy press order.
///
/// The order is left double, left long, right double, right long, then left and
/// right single. The A3909 state carries only the first four entries.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ButtonConfiguration {
    statuses: [Option<ButtonStatus>; BUTTON_COUNT],
}

impl ButtonConfiguration {
    /// An empty configuration; a model's decoder fills the entries it reports.
    pub(crate) const fn empty() -> Self {
        Self {
            statuses: [None; BUTTON_COUNT],
        }
    }

    /// Records one reported button entry.
    pub(crate) fn set(&mut self, button: Button, gesture: Gesture, status: ButtonStatus) {
        if let Some(index) = gesture.index(button) {
            self.statuses[index] = Some(status);
        }
    }

    /// The reported status of one button gesture.
    ///
    /// A gesture the six-entry family layout does not carry, such as the triple
    /// press of the paired layouts, reports no entry.
    pub const fn status(self, button: Button, gesture: Gesture) -> Option<ButtonStatus> {
        match gesture.index(button) {
            Some(index) => self.statuses[index],
            None => None,
        }
    }

    /// Whether the reported enabled flag of one button gesture is on.
    ///
    /// `None` means the state does not report a recognized enabled flag.
    pub fn enabled(self, button: Button, gesture: Gesture) -> Option<bool> {
        self.status(button, gesture)?.enabled()
    }

    /// The action id the device reports for one button gesture.
    ///
    /// The selected half follows the given TWS state for gestures whose legacy
    /// byte carries both halves. `None` means the state does not report a
    /// recognized action for it.
    pub fn action(self, button: Button, gesture: Gesture, tws_connected: bool) -> Option<u8> {
        let status = self.status(button, gesture)?;
        if status.enabled() == Some(false) {
            return None;
        }
        Some(status.action(tws_connected))
    }
}

impl Gesture {
    /// The entry index of this gesture in the legacy press order.
    ///
    /// The six-entry family layout has no triple press, so that gesture has no
    /// index in this order.
    pub(crate) const fn index(self, button: Button) -> Option<usize> {
        Some(match (button, self) {
            (Button::Left, Self::Double) => 0,
            (Button::Left, Self::Long) => 1,
            (Button::Right, Self::Double) => 2,
            (Button::Right, Self::Long) => 3,
            (Button::Left, Self::Single) => 4,
            (Button::Right, Self::Single) => 5,
            (_, Self::Triple) => return None,
        })
    }
}

/// A resolved button action write and the value a read-back must report.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ButtonWrite {
    body: [u8; 3],
    enabled: Option<[u8; 3]>,
    expected: ButtonExpectation,
}

impl ButtonWrite {
    /// The `04 81` body: the side, the button id and the action byte.
    pub const fn body(self) -> [u8; 3] {
        self.body
    }

    /// The `04 83` body that enables a disabled button after the action frame.
    ///
    /// The legacy state modifier sends the enabled flag as its own frame only
    /// when the reported flag has to change, so enabling a disabled button is
    /// this second frame and a write of an enabled button has none.
    pub const fn enabled(self) -> Option<[u8; 3]> {
        self.enabled
    }

    /// The value a fresh state response must report for this write.
    pub const fn expected(self) -> ButtonExpectation {
        self.expected
    }
}

/// The value a fresh read-back must report for a button action write.
///
/// The TWS status is the one that selected the changed action half when the
/// write was built; the read-back never re-selects a half from its own status.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ButtonExpectation {
    button: Button,
    gesture: Gesture,
    tws_connected: Option<bool>,
    action: u8,
    enabled: Option<bool>,
    /// The present earbud whose disconnected half was written, when the
    /// registration packs both halves and only one earbud is present.
    host_device: Option<HostDevice>,
}

impl ButtonExpectation {
    /// The button the write changed.
    pub const fn button(self) -> Button {
        self.button
    }

    /// The press gesture the write changed.
    pub const fn gesture(self) -> Gesture {
        self.gesture
    }

    /// The TWS status that selected the changed half, if the entry packs halves.
    pub const fn tws_connected(self) -> Option<bool> {
        self.tws_connected
    }

    /// The action id the changed half must report.
    pub const fn action(self) -> u8 {
        self.action
    }

    /// The enabled flag the read-back must report, when the write depends on it.
    ///
    /// `None` for a registration whose entries carry no enabled flag; the
    /// action byte alone then confirms the write.
    pub const fn enabled(self) -> Option<bool> {
        self.enabled
    }

    /// The action id a state reports in the changed half, if it reports it.
    pub fn observed_action(self, state: DeviceState) -> Option<u8> {
        let status = state.buttons?.status(self.button, self.gesture)?;
        Some(match self.tws_connected {
            Some(tws_connected) => status.action(tws_connected),
            None => status.raw_action(),
        })
    }

    /// Whether the state reports the requested action in the changed half.
    ///
    /// Only the half selected when the write was built is compared, matching
    /// the legacy read-back of the button the user changed.
    pub fn matches(self, state: DeviceState) -> bool {
        state.button_write_matches(self)
    }
}

/// The equalizer channels a write is confirmed against.
///
/// A driver that reports its channels separately requires every channel to match
/// the requested curve; a driver with one reported curve leaves the second
/// channel `None` and confirms through [`DeviceState::equalizer`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StereoEqualizer {
    /// The curve the first equalizer channel must report, when it is confirmed.
    pub left: Option<EqualizerSetting>,
    /// The curve the second equalizer channel must report, when it is confirmed.
    pub right: Option<EqualizerSetting>,
}

/// One physical button of the family's shared layout whose action can be
/// reassigned.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FamilyButton {
    /// Left single press.
    LeftSinglePress,
    /// Right single press.
    RightSinglePress,
    /// Left double press.
    LeftDoublePress,
    /// Right double press.
    RightDoublePress,
    /// Left triple press.
    LeftTriplePress,
    /// Right triple press.
    RightTriplePress,
    /// Left long press.
    LeftLongPress,
    /// Right long press.
    RightLongPress,
    /// Left slide up, a gesture of the A3954 layout.
    LeftSlideUp,
    /// Right slide up, a gesture of the A3954 layout.
    RightSlideUp,
    /// Left slide down, a gesture of the A3954 layout.
    LeftSlideDown,
    /// Right slide down, a gesture of the A3954 layout.
    RightSlideDown,
}

impl FamilyButton {
    /// Position of this button in the canonical state order.
    pub const fn index(self) -> usize {
        match self {
            Self::LeftSinglePress => 0,
            Self::RightSinglePress => 1,
            Self::LeftDoublePress => 2,
            Self::RightDoublePress => 3,
            Self::LeftTriplePress => 4,
            Self::RightTriplePress => 5,
            Self::LeftLongPress => 6,
            Self::RightLongPress => 7,
            Self::LeftSlideUp => 8,
            Self::RightSlideUp => 9,
            Self::LeftSlideDown => 10,
            Self::RightSlideDown => 11,
        }
    }

    /// The wire side byte: left is zero and right is one.
    pub const fn side(self) -> u8 {
        match self {
            Self::LeftSinglePress
            | Self::LeftDoublePress
            | Self::LeftTriplePress
            | Self::LeftLongPress
            | Self::LeftSlideUp
            | Self::LeftSlideDown => 0,
            Self::RightSinglePress
            | Self::RightDoublePress
            | Self::RightTriplePress
            | Self::RightLongPress
            | Self::RightSlideUp
            | Self::RightSlideDown => 1,
        }
    }

    /// The stable CLI identifier.
    pub const fn code(self) -> &'static str {
        match self {
            Self::LeftSinglePress => "LeftSinglePress",
            Self::RightSinglePress => "RightSinglePress",
            Self::LeftDoublePress => "LeftDoublePress",
            Self::RightDoublePress => "RightDoublePress",
            Self::LeftTriplePress => "LeftTriplePress",
            Self::RightTriplePress => "RightTriplePress",
            Self::LeftLongPress => "LeftLongPress",
            Self::RightLongPress => "RightLongPress",
            Self::LeftSlideUp => "LeftSlideUp",
            Self::RightSlideUp => "RightSlideUp",
            Self::LeftSlideDown => "LeftSlideDown",
            Self::RightSlideDown => "RightSlideDown",
        }
    }
}

/// One button entry reported by the family's shared state layout.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FamilyButtonStatus {
    /// The reported enabled flag of a layout that carries one flag per entry.
    pub enabled: Option<bool>,
    /// The per-TWS-half enabled flags of a layout that packs them, as the A3947
    /// and dual-battery registrations do.
    pub tws_enabled: Option<[bool; 2]>,
    /// The action id used while both earbuds are connected.
    pub connected_action: u8,
    /// The action id used while the earbuds are not connected together.
    pub disconnected_action: u8,
}

impl FamilyButtonStatus {
    /// Splits a TWS low-bits action byte into its two halves.
    pub(crate) const fn tws_low_bits(enabled: Option<bool>, byte: u8) -> Self {
        Self {
            enabled,
            tws_enabled: None,
            connected_action: byte & 0x0F,
            disconnected_action: byte >> 4,
        }
    }

    /// Builds an entry whose layout packs the enabled flags of both TWS halves
    /// into one byte, as the measured A3947 registration does.
    pub(crate) const fn tws_low_bits_with_flags(enabled: u8, byte: u8) -> Self {
        Self {
            enabled: None,
            tws_enabled: Some([enabled & 0x0F == 1, enabled >> 4 == 1]),
            connected_action: byte & 0x0F,
            disconnected_action: byte >> 4,
        }
    }

    /// The enabled flag the layout reports for the given TWS status.
    ///
    /// A layout that packs both halves answers for the selected half; a layout
    /// with one flag reports it unchanged; a layout that reports no flag leaves
    /// the flag unknown.
    pub const fn enabled(self, tws_connected: bool) -> Option<bool> {
        match (self.enabled, self.tws_enabled) {
            (Some(enabled), _) => Some(enabled),
            (None, Some(halves)) => Some(if tws_connected { halves[0] } else { halves[1] }),
            (None, None) => None,
        }
    }

    /// The action id the layout reports while both earbuds are connected, or
    /// while they are not connected together.
    pub const fn action(self, tws_connected: bool) -> u8 {
        if tws_connected {
            self.connected_action
        } else {
            self.disconnected_action
        }
    }

    /// Whether the entry reports the button as disabled.
    ///
    /// A layout with an enabled flag reports the disabled state there. A layout
    /// whose legacy registration ignores the flag encodes the disabled state in
    /// the action nibble instead: the measured disabled action id.
    pub const fn is_disabled(self, tws_connected: bool) -> bool {
        match self.enabled(tws_connected) {
            Some(enabled) => !enabled,
            None => self.action(tws_connected) == DISABLED_ACTION,
        }
    }
}

/// The family button entries a model's state reports, in canonical
/// [`FamilyButton`] order.
/// Number of button entries the canonical family layout can carry.
///
/// The shared layout lists the eight press kinds; the A3954 adds the two slide
/// gestures of each earbud, so the container has a slot for every button.
pub const FAMILY_BUTTON_COUNT: usize = 12;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FamilyButtonConfiguration {
    statuses: [Option<FamilyButtonStatus>; FAMILY_BUTTON_COUNT],
}

impl FamilyButtonConfiguration {
    /// An empty configuration; a model's decoder fills the entries it reports.
    pub(crate) fn new() -> Self {
        Self {
            statuses: [None; FAMILY_BUTTON_COUNT],
        }
    }

    /// Records one reported button entry.
    pub(crate) fn set(&mut self, button: FamilyButton, status: FamilyButtonStatus) {
        self.statuses[button.index()] = Some(status);
    }

    /// The reported status of one button.
    pub const fn status(self, button: FamilyButton) -> Option<FamilyButtonStatus> {
        self.statuses[button.index()]
    }
}

/// The value a fresh read-back must report for a family button write.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FamilyButtonExpectation {
    /// The button the write changed.
    pub button: FamilyButton,
    /// The TWS status that selected the changed action half when the write was
    /// resolved. A read-back does not re-select the half from its own status.
    pub tws_connected: bool,
    /// The enabled flag the read-back must report for the changed TWS half, or
    /// `None` when the model's layout reports no flag. A write that enables a
    /// disabled button also carries the second `04 83` frame.
    pub enabled: Option<bool>,
    /// The expected action id in the half the write changed.
    pub action: Option<u8>,
}

/// A resolved family button write: its wire body and the value that confirms it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FamilyButtonWrite {
    body: Vec<u8>,
    enabled: Option<[u8; 3]>,
    expected: FamilyButtonExpectation,
}

impl FamilyButtonWrite {
    /// The `04 81` body.
    pub fn body(&self) -> &[u8] {
        &self.body
    }

    /// The optional three-byte `04 83` enabled body a layout with enabled flags
    /// needs after the action frame.
    pub const fn enabled(&self) -> Option<[u8; 3]> {
        self.enabled
    }

    /// The value a fresh state response must report for this write.
    pub const fn expected(&self) -> FamilyButtonExpectation {
        self.expected
    }
}

/// One control button of a dual-battery model.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DualButton {
    /// Left earbud single press.
    LeftSinglePress,
    /// Right earbud single press.
    RightSinglePress,
    /// Left earbud double press.
    LeftDoublePress,
    /// Right earbud double press.
    RightDoublePress,
    /// Left earbud long press.
    LeftLongPress,
    /// Right earbud long press.
    RightLongPress,
}

impl DualButton {
    /// Every button in the order the state block stores them.
    pub const ALL: [Self; 6] = [
        Self::LeftSinglePress,
        Self::RightSinglePress,
        Self::LeftDoublePress,
        Self::RightDoublePress,
        Self::LeftLongPress,
        Self::RightLongPress,
    ];

    /// The button id the legacy per-button write carries.
    pub const fn button_id(self) -> u8 {
        match self {
            Self::LeftSinglePress | Self::RightSinglePress => 2,
            Self::LeftDoublePress | Self::RightDoublePress => 0,
            Self::LeftLongPress | Self::RightLongPress => 1,
        }
    }

    /// The legacy side byte: zero for the left earbud.
    pub const fn side(self) -> u8 {
        match self {
            Self::LeftSinglePress | Self::LeftDoublePress | Self::LeftLongPress => 0,
            Self::RightSinglePress | Self::RightDoublePress | Self::RightLongPress => 1,
        }
    }

    /// Whether this button reacts to a single press.
    pub const fn is_single_press(self) -> bool {
        matches!(self, Self::LeftSinglePress | Self::RightSinglePress)
    }

    pub(crate) const fn index(self) -> usize {
        match self {
            Self::LeftSinglePress => 0,
            Self::RightSinglePress => 1,
            Self::LeftDoublePress => 2,
            Self::RightDoublePress => 3,
            Self::LeftLongPress => 4,
            Self::RightLongPress => 5,
        }
    }
}

/// The TWS-aware enabled state and action ids of one dual-battery button.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DualButtonStatus {
    /// Enabled flags for the connected and disconnected earbuds, when reported.
    enabled: Option<[bool; 2]>,
    /// Action ids for the connected and disconnected earbuds.
    actions: [u8; 2],
}

impl DualButtonStatus {
    pub(crate) fn decode(enabled: Option<u8>, action: u8) -> Self {
        Self {
            enabled: enabled.map(|byte| [byte & 0x0f == 1, byte >> 4 == 1]),
            actions: [action & 0x0f, action >> 4],
        }
    }

    /// The per-button write byte: the disconnected action in the high nibble.
    pub(crate) fn action_byte(self) -> u8 {
        (self.actions[1] << 4) | self.actions[0]
    }

    /// The action id for the reported TWS state.
    pub fn action(self, tws: TwsStatus) -> u8 {
        self.actions[Self::half(tws)]
    }

    /// Whether the button reacts in the reported TWS state.
    pub fn is_enabled(self, tws: TwsStatus) -> bool {
        self.enabled
            .map_or(self.action(tws) != ButtonAction::DISABLED, |enabled| {
                enabled[Self::half(tws)]
            })
    }

    /// The action the legacy reader reports, or `None` for a disabled button.
    pub fn reported_action(self, tws: TwsStatus) -> Option<u8> {
        self.is_enabled(tws)
            .then_some(self.action(tws))
            .filter(|action| *action != ButtonAction::DISABLED)
    }

    /// Sets the action for the reported TWS state, preserving the other half.
    pub(crate) fn with_current_action(self, tws: TwsStatus, action: u8) -> Self {
        let mut actions = self.actions;
        actions[Self::half(tws)] = action;
        Self { actions, ..self }
    }

    /// Sets the enabled flag for the reported TWS state, preserving the other half.
    pub(crate) fn with_current_enabled(self, tws: TwsStatus, enabled: bool) -> Self {
        let enabled_flags = self.enabled.map(|mut flags| {
            flags[Self::half(tws)] = enabled;
            flags
        });
        Self {
            enabled: enabled_flags,
            ..self
        }
    }

    /// The enabled byte the `04 83` command carries, when the model reports one.
    pub(crate) fn enabled_byte(self) -> Option<u8> {
        self.enabled
            .map(|enabled| ((enabled[1] as u8) << 4) | u8::from(enabled[0]))
    }

    fn half(tws: TwsStatus) -> usize {
        usize::from(tws.connected == Some(false))
    }
}

/// The TWS-aware button block of a dual-battery model, as decoded from its state.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DualButtonConfiguration {
    /// The recorded bytes: enabled/action pairs or action bytes only.
    bytes: [u8; 12],
    /// Whether each button carries an enabled byte before its action byte.
    enabled_flags: bool,
}

impl DualButtonConfiguration {
    pub(crate) fn new(bytes: [u8; 12], enabled_flags: bool) -> Self {
        Self {
            bytes,
            enabled_flags,
        }
    }

    /// The decoded status of one button.
    pub fn status(self, button: DualButton) -> DualButtonStatus {
        let width = if self.enabled_flags { 2 } else { 1 };
        let bytes = &self.bytes[button.index() * width..][..width];
        if self.enabled_flags {
            DualButtonStatus::decode(Some(bytes[0]), bytes[1])
        } else {
            DualButtonStatus::decode(None, bytes[0])
        }
    }
}

/// One frame of a per-button write: the command and its three-byte body.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ButtonWriteFrame {
    /// The wire command that carries the body.
    pub command: [u8; 2],
    /// The three-byte body of the legacy per-button command.
    pub body: [u8; 3],
}

/// A per-button write of a dual-battery model and the status its read-back must
/// report.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DualButtonWrite {
    /// The wire command that carries the first body.
    pub command: [u8; 2],
    /// The three-byte body of the first legacy per-button command.
    pub body: [u8; 3],
    /// The enabled-flag frame that follows the action frame, when the change
    /// also enables a disabled button.
    pub follow_up: Option<ButtonWriteFrame>,
    /// The complete button status, including the preserved other TWS half.
    pub expected: DualButtonStatus,
}

/// An ambient sound mode cycle write body and the value its read-back reports.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AmbientSoundModeCycleWrite {
    /// The one-byte body of the legacy cycle command.
    pub body: [u8; 1],
    /// The complete cycle, including the preserved other TWS variant.
    pub expected: AmbientSoundModeCycleState,
}

/// How a dual-battery model stores its ambient sound mode cycle.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AmbientSoundModeCycleState {
    /// One cycle shared by both TWS states.
    Shared(AmbientSoundModeCycle),
    /// Separate cycles for connected and disconnected earbuds.
    Tws {
        /// The cycle used while both earbuds are connected.
        enabled: AmbientSoundModeCycle,
        /// The cycle used while the earbuds are disconnected from each other.
        disconnected: AmbientSoundModeCycle,
    },
}

/// Encodes one band gain in the measured wire scale.
pub(crate) fn band_byte(gain: i16) -> u8 {
    (gain - EQUALIZER_MIN_GAIN) as u8
}

/// Decodes one band gain from the measured wire scale.
pub(crate) fn band_gain(byte: u8) -> i16 {
    i16::from(byte) + EQUALIZER_MIN_GAIN
}

/// Applies the A3035/A3040 dynamic range compression to a requested curve.
///
/// The legacy write sends the same curve through the compression before the
/// device applies it; the last two hidden bands keep the family defaults.
pub(crate) fn apply_drc(gains: [i16; EQUALIZER_BANDS]) -> [i16; EQUALIZER_BANDS] {
    const SMALLER_COEFFICIENT: f64 = 0.85;
    const LARGER_COEFFICIENT: f64 = 0.95;
    const BAND_COEFFICIENTS: [[f64; 8]; 8] = [
        [
            1.26,
            -0.71 * SMALLER_COEFFICIENT,
            0.177,
            -0.0494,
            0.0345,
            -0.0197,
            0.0075,
            -0.00217,
        ],
        [
            -0.71 * SMALLER_COEFFICIENT,
            1.73 * LARGER_COEFFICIENT,
            0.0,
            0.204,
            -0.068,
            0.045,
            -0.0235,
            0.0075,
        ],
        [
            0.177,
            -0.81 * SMALLER_COEFFICIENT,
            1.73 * LARGER_COEFFICIENT,
            -0.81 * SMALLER_COEFFICIENT,
            0.208,
            -0.07,
            0.045,
            -0.0197,
        ],
        [
            -0.0494,
            0.204,
            0.0,
            1.73 * LARGER_COEFFICIENT,
            -0.82 * SMALLER_COEFFICIENT,
            0.208,
            -0.068,
            0.0345,
        ],
        [
            0.0345,
            -0.068,
            0.208,
            -0.82 * SMALLER_COEFFICIENT,
            1.73 * LARGER_COEFFICIENT,
            0.0,
            0.204,
            -0.0494,
        ],
        [
            -0.0197,
            0.045,
            -0.07,
            0.208,
            -0.81 * SMALLER_COEFFICIENT,
            1.73 * LARGER_COEFFICIENT,
            -0.81 * SMALLER_COEFFICIENT,
            0.177,
        ],
        [
            0.0075,
            -0.0235,
            0.045,
            -0.068,
            0.204,
            0.0,
            1.83 * LARGER_COEFFICIENT,
            -0.71 * SMALLER_COEFFICIENT,
        ],
        [
            -0.00217,
            0.0075,
            -0.0197,
            0.0345,
            -0.0494,
            0.177,
            -0.71 * SMALLER_COEFFICIENT,
            1.5,
        ],
    ];

    // The legacy curve keeps one fractional digit, so its integers are tenths
    // of a decibel and the matrix expects decibels.
    let adjustments = gains.map(|gain| f64::from(gain) / 10.0);
    let lows_subtraction = adjustments[2] * 0.81 * SMALLER_COEFFICIENT;
    let highs_subtraction = adjustments[5] * 0.81 * SMALLER_COEFFICIENT;
    let compressed: [f64; 8] = std::array::from_fn(|coefficient_index| {
        let coefficients = BAND_COEFFICIENTS[coefficient_index];
        let value = adjustments
            .iter()
            .take(8)
            .enumerate()
            .fold(0.0, |sum, (index, adjustment)| {
                if (coefficient_index == 1 || coefficient_index == 3) && index == 2 {
                    sum - lows_subtraction
                } else if (coefficient_index == 4 || coefficient_index == 6) && index == 5 {
                    sum - highs_subtraction
                } else {
                    sum + adjustment * coefficients[index]
                }
            });
        value / 10.0
    });
    let mut result = [0_i16; EQUALIZER_BANDS];
    for (index, band) in compressed.iter().enumerate() {
        let tenths = (band * 10.0).round() as i16;
        result[index] = tenths.clamp(EQUALIZER_MIN_GAIN, EQUALIZER_MAX_GAIN);
    }
    // The compression only affects the first eight bands; the two hidden bands
    // keep their family defaults.
    result[EQUALIZER_BANDS - 2] = 0;
    result[EQUALIZER_BANDS - 1] = -120;
    result
}

/// The double-press action a model exposes in its button configuration.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ButtonAction {
    /// BassUp, the only action the family's state parser recognizes.
    BassUp,
}

impl ButtonAction {
    /// The wire value of an explicitly disabled action.
    pub const DISABLED: u8 = 0x0f;

    /// The action's wire value.
    pub const fn wire(self) -> u8 {
        match self {
            Self::BassUp => 7,
        }
    }

    /// Reads a known action from its wire value; the disabled marker is not an
    /// action, and an unrecognized byte is not reported as a confirmed value.
    pub fn decode(byte: u8) -> Option<Self> {
        match byte {
            7 => Some(Self::BassUp),
            _ => None,
        }
    }
}

/// The double-press button configuration reported by a model's measured state.
///
/// The explicit disabled marker and a recognized action are distinct values, so
/// only the marker confirms a disable request. An unknown byte is reported as
/// `None`, like a model that does not report the field at all; a write is
/// admitted only from a recognized configuration.
///
/// This is the single-byte double-press action of the A3035/A3040 family; it is
/// kept distinct from [`ButtonConfiguration`], the multi-entry per-button state
/// of the separate-identity family.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DoublePressConfiguration {
    /// The action is explicitly disabled with the model's absent marker.
    Disabled,
    /// A recognized press action.
    Action(ButtonAction),
}

impl DoublePressConfiguration {
    /// Reads a configuration from the model's single configuration byte.
    pub fn decode(byte: u8) -> Option<Self> {
        if byte == ButtonAction::DISABLED {
            Some(Self::Disabled)
        } else {
            ButtonAction::decode(byte).map(Self::Action)
        }
    }
}

/// Which modes the device's ambient-mode cycle includes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AmbientSoundModeCycle {
    /// Whether the cycle includes noise canceling.
    pub noise_canceling: bool,
    /// Whether the cycle includes transparency.
    pub transparency: bool,
    /// Whether the cycle includes normal sound.
    pub normal: bool,
}

impl AmbientSoundModeCycle {
    /// Reads the model's flag byte.
    pub const fn decode(byte: u8) -> Self {
        Self {
            noise_canceling: byte & 1 != 0,
            transparency: byte & 2 != 0,
            normal: byte & 4 != 0,
        }
    }

    /// Encodes the model's flag byte.
    pub const fn encode(self) -> u8 {
        (self.noise_canceling as u8) | ((self.transparency as u8) << 1) | ((self.normal as u8) << 2)
    }
}

/// How often the high-volume limiter refreshes its level reading.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VolumeLimitRefreshRate {
    /// Every reading.
    RealTime,
    /// Every ten seconds.
    TenSeconds,
    /// Every minute.
    OneMinute,
}

impl VolumeLimitRefreshRate {
    /// Returns the stable CLI identifier.
    pub const fn code(self) -> &'static str {
        match self {
            Self::RealTime => "RealTime",
            Self::TenSeconds => "10s",
            Self::OneMinute => "1m",
        }
    }

    /// Reads the model's wire value.
    ///
    /// Only the documented `0`, `1` and `2` values decode. Any other byte is
    /// not a rate, so it reports no confirmed value instead of falling back to
    /// `RealTime`: such a byte can neither prove a write nor admit one.
    pub const fn decode(byte: u8) -> Option<Self> {
        match byte {
            0 => Some(Self::RealTime),
            1 => Some(Self::TenSeconds),
            2 => Some(Self::OneMinute),
            _ => None,
        }
    }

    /// Encodes the model's wire value.
    pub const fn encode(self) -> u8 {
        match self {
            Self::RealTime => 0,
            Self::TenSeconds => 1,
            Self::OneMinute => 2,
        }
    }
}

/// The high-volume limiter setting reported by the state.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LimitHighVolume {
    /// Whether the limiter is enabled.
    pub enabled: bool,
    /// The limit in decibels, on the model's five-decibel grid.
    pub db_limit: u8,
    /// How often the level reading refreshes.
    pub refresh_rate: VolumeLimitRefreshRate,
}

/// Additional settings decoded from a model's measured state.
///
/// A field is `None` when the model's state does not report that setting or
/// reports a value outside the documented set, so a write is admitted only for
/// values the device can confirm. A boolean flag therefore never decodes an
/// unknown byte as a disable.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SettingsSnapshot {
    /// The double-press button configuration, when the state reports a recognized value.
    pub button_double_press: Option<DoublePressConfiguration>,
    /// The ambient sound mode cycle flags, when the state reports them.
    pub ambient_sound_mode_cycle: Option<AmbientSoundModeCycle>,
    /// The high-volume limiter, when the state reports it.
    pub limit_high_volume: Option<LimitHighVolume>,
    /// Whether two simultaneous connections are enabled.
    pub dual_connections: Option<bool>,
    /// Whether LDAC is enabled.
    pub ldac: Option<bool>,
    /// Whether auto play/pause is enabled.
    pub auto_play_pause: Option<bool>,
    /// Whether the battery notice prompt is enabled.
    pub battery_alert: Option<bool>,
    /// Whether the voice prompt is enabled.
    pub voice_prompt: Option<bool>,
    /// Whether the low battery prompt is enabled.
    pub low_battery_prompt: Option<bool>,
    /// Whether the wearing tone is enabled.
    pub wearing_tone: Option<bool>,
    /// Whether the A3953 ambient sound mode prompt is enabled.
    pub ambient_sound_prompt: Option<bool>,
    /// Whether the A3953 wind-noise suppression flag is enabled.
    pub wind_noise_suppression: Option<bool>,
    /// Whether the Dolby Audio flag is enabled.
    pub dolby_audio: Option<bool>,
    /// Whether every button is enabled, when the model reports the flag in its
    /// bulk state. The D1301 wire flag is inverted: one disables the controls.
    pub buttons_enabled: Option<bool>,
    /// Whether the D1301 listening-mode prompt is enabled.
    pub listening_mode_prompt: Option<bool>,
    /// Whether the D1301 noise-canceling prompt is enabled.
    pub noise_canceling_prompt: Option<bool>,
    /// Whether the D1301 incoming-calls-during-Bluetooth-mode prompt is enabled.
    pub incoming_calls_during_bluetooth_mode: Option<bool>,
    /// Whether the D1301 auto-power-off prompt is enabled.
    pub auto_power_off_prompt: Option<bool>,
    /// Whether the shared surround-sound flag is enabled.
    pub surround_sound: Option<bool>,
}

/// Re-encodes raw band bytes through the measured gain scale.
///
/// The legacy structures clamp out-of-range raw values when they parse a curve,
/// so echoing a state must echo the clamped value.
pub(crate) fn canonical_band_bytes(bytes: &[u8]) -> [u8; EQUALIZER_BANDS] {
    let mut canonical = [0; EQUALIZER_BANDS];
    for (byte, raw) in canonical.iter_mut().zip(bytes) {
        let gain = EqualizerSetting::band_gain(*raw).clamp(EQUALIZER_MIN_GAIN, EQUALIZER_MAX_GAIN);
        *byte = EqualizerSetting::band_byte(gain);
    }
    canonical
}

/// Encodes the driver-compensated curve carried by a Liberty equalizer write.
///
/// The transform is a transcription of the legacy `VolumeAdjustments::apply_drc`
/// for the ten-tenths scale (the decompiled application's `HearId2Utils.b`).
/// The two invisible bands take that function's own defaults, not the requested
/// curve, matching the driver byte for byte.
pub(crate) fn drc_band_bytes(volume_adjustments: [i16; EQUALIZER_BANDS]) -> [u8; EQUALIZER_BANDS] {
    const SMALLER_COEFFICIENT: f64 = 0.85;
    const LARGER_COEFFICIENT: f64 = 0.95;
    const BAND_COEFFICIENTS: [[f64; 8]; 8] = [
        [
            1.26,
            -0.71 * SMALLER_COEFFICIENT,
            0.177,
            -0.0494,
            0.0345,
            -0.0197,
            0.0075,
            -0.00217,
        ],
        [
            -0.71 * SMALLER_COEFFICIENT,
            1.73 * LARGER_COEFFICIENT,
            0.0,
            0.204,
            -0.068,
            0.045,
            -0.0235,
            0.0075,
        ],
        [
            0.177,
            -0.81 * SMALLER_COEFFICIENT,
            1.73 * LARGER_COEFFICIENT,
            -0.81 * SMALLER_COEFFICIENT,
            0.208,
            -0.07,
            0.045,
            -0.0197,
        ],
        [
            -0.0494,
            0.204,
            0.0,
            1.73 * LARGER_COEFFICIENT,
            -0.82 * SMALLER_COEFFICIENT,
            0.208,
            -0.068,
            0.0345,
        ],
        [
            0.0345,
            -0.068,
            0.208,
            -0.82 * SMALLER_COEFFICIENT,
            1.73 * LARGER_COEFFICIENT,
            0.0,
            0.204,
            -0.0494,
        ],
        [
            -0.0197,
            0.045,
            -0.07,
            0.208,
            -0.81 * SMALLER_COEFFICIENT,
            1.73 * LARGER_COEFFICIENT,
            -0.81 * SMALLER_COEFFICIENT,
            0.177,
        ],
        [
            0.0075,
            -0.0235,
            0.045,
            -0.068,
            0.204,
            0.0,
            1.83 * LARGER_COEFFICIENT,
            -0.71 * SMALLER_COEFFICIENT,
        ],
        [
            -0.00217,
            0.0075,
            -0.0197,
            0.0345,
            -0.0494,
            0.177,
            -0.71 * SMALLER_COEFFICIENT,
            1.5,
        ],
    ];
    let adjustments = volume_adjustments.map(|gain| f64::from(gain) / 10.0);
    let lows_subtraction = adjustments[2] * 0.81 * SMALLER_COEFFICIENT;
    let highs_subtraction = adjustments[5] * 0.81 * SMALLER_COEFFICIENT;
    let compensated: [f64; 8] = std::array::from_fn(|band| {
        BAND_COEFFICIENTS[band]
            .iter()
            .take(8)
            .enumerate()
            .fold(0.0, |acc, (index, coefficient)| {
                if (band == 1 || band == 3) && index == 2 {
                    acc - lows_subtraction
                } else if (band == 4 || band == 6) && index == 5 {
                    acc - highs_subtraction
                } else {
                    acc + adjustments[index] * coefficient
                }
            })
    });
    // The transform itself is a ten-band curve with the invisible bands at its
    // own defaults, so they are written as 0 dB and the minimum gain.
    const BAND_DEFAULTS: [i16; EQUALIZER_BANDS] = [0, 0, 0, 0, 0, 0, 0, 0, 0, EQUALIZER_MIN_GAIN];
    let gains: [i16; EQUALIZER_BANDS] = std::array::from_fn(|band| {
        compensated
            .get(band)
            .map_or(BAND_DEFAULTS[band], |adjustment| {
                (adjustment / 10.0 * 10.0).round() as i16
            })
    });
    gains
        .map(|gain| EqualizerSetting::band_byte(gain.clamp(EQUALIZER_MIN_GAIN, EQUALIZER_MAX_GAIN)))
}

/// Auto power off value reported by the optional extra fields of the A3028
/// family or by the A3116 duration byte.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AutoPowerOff {
    /// Whether the device powers off after the selected idle duration.
    pub enabled: bool,
    /// Index into the model's duration table.
    pub duration: u8,
}

/// A requested auto power off change.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AutoPowerOffSetting {
    /// Enable auto power off with an index into the model's duration table.
    Enabled(u8),
    /// Disable auto power off and keep the device's previous duration index.
    Disabled,
}

/// The wire request and the value that confirms an auto power off write.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AutoPowerOffWrite {
    command: [u8; 2],
    body: Vec<u8>,
    expected: AutoPowerOff,
}

impl AutoPowerOffWrite {
    /// Creates a resolved write for the model's auto power off command.
    pub fn new(command: [u8; 2], body: Vec<u8>, expected: AutoPowerOff) -> Self {
        Self {
            command,
            body,
            expected,
        }
    }

    /// The command that carries the write.
    pub const fn command(&self) -> [u8; 2] {
        self.command
    }

    /// The command body.
    pub fn body(&self) -> &[u8] {
        &self.body
    }

    /// The value a fresh state response must report for this write.
    pub const fn expected(&self) -> AutoPowerOff {
        self.expected
    }
}

/// Reads a documented on/off flag byte.
///
/// Only `0` and `1` are known values. Any other byte reports no confirmed flag,
/// so it can neither confirm an enable nor a disable.
pub(crate) fn decode_flag(byte: u8) -> Option<bool> {
    match byte {
        0 => Some(false),
        1 => Some(true),
        _ => None,
    }
}

/// Reads the two-byte auto power off fields shared by the supporting models.
///
/// The legacy registrations of the A3028 family and of the A3035/A3040 use the
/// same half-hour duration table with [`AUTO_POWER_OFF_DURATION_COUNT`] entries.
/// Only a recognized enabled flag and an index inside that table produce a
/// confirmed value, so a disable never repeats an unchecked index.
pub(crate) fn auto_power_off_fields(fields: &[u8]) -> Option<AutoPowerOff> {
    let [enabled, duration]: [u8; 2] = fields.try_into().ok()?;
    let enabled = decode_flag(enabled)?;
    if duration >= AUTO_POWER_OFF_DURATION_COUNT {
        return None;
    }
    Some(AutoPowerOff { enabled, duration })
}

/// Validates the unexposed ambient-sound-mode control bytes shared by the
/// four-byte families.
///
/// The legacy `SoundModes` structure accepts the documented noise-canceling and
/// transparency values and clamps the custom noise-canceling field, keeping
/// `255` as its unset marker.
pub(crate) fn ambient_sound_mode_controls(
    noise_canceling: u8,
    transparency: u8,
    custom: u8,
) -> Result<[u8; 3], ModelError> {
    if noise_canceling > 3 || transparency > 1 {
        return Err(ModelError::UnknownSoundMode);
    }
    Ok([
        noise_canceling,
        transparency,
        clamp_custom_noise_canceling(custom),
    ])
}

pub(crate) fn clamp_custom_noise_canceling(value: u8) -> u8 {
    if value == u8::MAX {
        value
    } else {
        value.min(10)
    }
}

/// Builds the four-byte ambient sound-mode write shared by the A3028, A3029,
/// A3931, A3933, A3935 and A3939 families.
pub(crate) fn ambient_sound_mode_write_body(
    mode: SoundMode,
    controls: [u8; 3],
) -> Result<[u8; 4], ModelError> {
    let [noise_canceling @ 0..=3, transparency @ 0..=1, custom] = controls else {
        return Err(ModelError::InvalidSoundModeWrite);
    };
    if mode == SoundMode::AirplaneMode {
        return Err(ModelError::InvalidSoundModeWrite);
    }
    // The legacy structure clamps this unexposed field; echo its effective value.
    Ok([
        mode.wire(),
        noise_canceling,
        transparency,
        clamp_custom_noise_canceling(custom),
    ])
}

/// A validated firmware version in the device's two-part decimal format.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct FirmwareVersion {
    major: u8,
    minor: u8,
}

impl FirmwareVersion {
    /// Creates a version for comparison with the reported firmware.
    pub const fn new(major: u8, minor: u8) -> Self {
        Self { major, minor }
    }

    /// Whether this version is at or above the given two-part decimal version.
    pub(crate) const fn at_least(self, major: u8, minor: u8) -> bool {
        self.major > major || (self.major == major && self.minor >= minor)
    }

    pub(crate) fn parse(bytes: &[u8]) -> Result<Option<Self>, ModelError> {
        if matches!(bytes, [0, 0, 0, 0, 0] | [255, 255, 255, 255, 255]) {
            return Ok(None);
        }
        match bytes {
            [
                a @ b'0'..=b'9',
                b @ b'0'..=b'9',
                b'.',
                c @ b'0'..=b'9',
                d @ b'0'..=b'9',
            ] => Ok(Some(Self {
                major: (a - b'0') * 10 + (b - b'0'),
                minor: (c - b'0') * 10 + (d - b'0'),
            })),
            _ => Err(ModelError::InvalidFirmware),
        }
    }
}

impl fmt::Display for FirmwareVersion {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:02}.{:02}", self.major, self.minor)
    }
}

/// A model probe or state response that cannot be used by the pilot.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum ModelError {
    /// The identity payload does not have the supported wire layout.
    #[error("invalid device identity response")]
    InvalidIdentity,
    /// The serial names a model family whose public code needs a discriminating
    /// feature this probe does not carry, so the session stays read-only.
    #[error("ambiguous device model")]
    AmbiguousModel,
    /// The serial prefix is outside the supported registry.
    #[error("unknown device model")]
    UnknownModel,
    /// The state payload does not contain the model's measured fields.
    #[error("incomplete device state response")]
    IncompleteState,
    /// A battery level is outside its model scale.
    #[error("invalid device battery level")]
    InvalidBattery,
    /// The device returned an unrecognized mode.
    #[error("unknown device sound mode")]
    UnknownSoundMode,
    /// The selected mode or its controls do not match the measured write format.
    #[error("unsupported device sound mode write")]
    InvalidSoundModeWrite,
    /// The device changed sound mode before a strength-only write.
    #[error(
        "sound mode changed before the strength write (expected {expected:?}, observed {observed:?})"
    )]
    SoundModeChanged {
        /// Mode whose strength the caller changed.
        expected: SoundMode,
        /// Mode reported by the fresh device state.
        observed: Option<SoundMode>,
    },
    /// The selected curve does not match the measured equalizer write format.
    #[error("unsupported device equalizer write")]
    InvalidEqualizerWrite,
    /// The equalizer is unavailable in the confirmed TWS state.
    #[error("device equalizer is unavailable in the current TWS state")]
    EqualizerUnavailable,
    /// The selected button gesture, action or layout is not writable.
    #[error("unsupported device button action write")]
    InvalidButtonWrite,
    /// The confirmed state cannot support a single-frame button action write.
    ///
    /// A disabled button, an unrecognized enabled flag or an unrecognized TWS
    /// status would need the separate `04 83` frame to express the change.
    #[error("device button state is unavailable for a single-frame change")]
    ButtonUnavailable,
    /// The fresh state selects a different button-action half from the caller.
    #[error("TWS changed before the gesture write (expected {expected}, observed {observed:?})")]
    ButtonTwsChanged {
        /// TWS state from the snapshot that selected the action half.
        expected: bool,
        /// TWS state in the response immediately before the write.
        observed: Option<bool>,
    },
    /// The device does not register the reset-buttons action.
    #[error("unsupported device button reset")]
    InvalidButtonReset,
    /// The device does not report a writable gaming-mode flag.
    #[error("unsupported device gaming mode write")]
    InvalidGamingModeWrite,
    /// The device does not report a writable auto power off value.
    #[error("unsupported device auto power off write")]
    InvalidAutoPowerOffWrite,
    /// The device does not support the write-only immersive experience.
    #[error("unsupported device immersive experience write")]
    InvalidImmersiveExperienceWrite,
    /// The state does not report a recognized value for a field the write needs.
    #[error("the {0} field is not a recognized device value")]
    UnknownSoundModeField(&'static str),
    /// The device does not support the P40i ear-canal ANC write.
    #[error("unsupported device ear-canal ANC write")]
    InvalidAncPersonalizedWrite,
    /// The device does not report writable spatial-audio controls.
    #[error("unsupported device spatial audio write")]
    InvalidSpatialAudioWrite,
    /// The device does not report a writable spatial-audio content profile.
    #[error("unsupported device spatial audio content write")]
    InvalidSpatialAudioContentWrite,
    /// The device does not report writable case-feature toggles.
    #[error("unsupported device case features write")]
    InvalidCaseFeaturesWrite,
    /// The device does not report a writable sound leak compensation flag.
    #[error("unsupported device sound leak compensation write")]
    InvalidSoundLeakCompensationWrite,
    /// The device does not report a writable case language.
    #[error("unsupported device case language write")]
    InvalidCaseLanguageWrite,
    /// The device does not report a writable Easy Chat value, or the confirmed
    /// state does not carry recognized values for the field a one-field change
    /// has to preserve.
    #[error("unsupported device Easy Chat write")]
    InvalidEasyChatWrite,
    /// The requested press sensitivity is outside the documented scale.
    #[error("unsupported device press sensitivity write")]
    InvalidPressSensitivityWrite,
    /// The device does not report a writable wearing-detection flag.
    #[error("unsupported device wearing detection write")]
    InvalidWearingDetectionWrite,
    /// The device does not register the requested noise-canceling sub-mode, or
    /// the confirmed state does not carry the shared ambient block.
    #[error("unsupported device noise-canceling sub-mode write")]
    InvalidNoiseCancelingModeWrite,
    /// The device does not register the requested transparency sub-mode, or the
    /// confirmed state does not carry the shared ambient block.
    #[error("unsupported device transparency sub-mode write")]
    InvalidTransparencyModeWrite,
    /// The device does not report a writable touch-tone flag.
    #[error("unsupported device touch tone write")]
    InvalidTouchToneWrite,
    /// The TWS status fields do not match the supported wire values.
    #[error("invalid device TWS status")]
    InvalidTwsStatus,
    /// The sub-mode needs the ordered legacy sound-mode migration sequence,
    /// which the one-command session contract cannot express.
    #[error("the {0} change needs the legacy ordered sound-mode migration")]
    AncSubmodeMigration(&'static str),
    /// The device does not report a writable volume or the value is out of range.
    #[error("unsupported device volume write")]
    InvalidVolumeWrite,
    /// The device does not report a writable voice prompt flag.
    #[error("unsupported device voice prompt write")]
    InvalidVoicePromptWrite,
    /// The model does not implement the power off action.
    #[error("unsupported device power off action")]
    InvalidPowerOffAction,
    /// The separately reported LDAC response does not carry a flag.
    #[error("invalid device LDAC state response")]
    InvalidLdacState,
    /// The device does not report a writable button configuration.
    #[error("unsupported device button configuration write")]
    InvalidButtonConfigurationWrite,
    /// The device does not report a writable ambient sound mode cycle.
    #[error("unsupported device ambient sound mode cycle write")]
    InvalidAmbientSoundModeCycleWrite,
    /// The device does not report a writable high-volume limiter.
    #[error("unsupported device high-volume limiter write")]
    InvalidLimitHighVolumeWrite,
    /// The device does not report a writable dual-connections flag.
    #[error("unsupported device dual connections write")]
    InvalidDualConnectionsWrite,
    /// A peer-list page does not follow the measured container layout.
    #[error("invalid device dual connections peer page")]
    InvalidDualConnectionsPage,
    /// The device cannot address the requested peer position.
    #[error("invalid device dual connections peer")]
    InvalidDualConnectionsPeer,
    /// The device does not report a writable LDAC flag.
    #[error("unsupported device LDAC write")]
    InvalidLdacWrite,
    /// The device does not report a writable auto play/pause flag.
    #[error("unsupported device auto play/pause write")]
    InvalidAutoPlayPauseWrite,
    /// The device does not report a writable battery notice flag.
    #[error("unsupported device battery notice write")]
    InvalidBatteryAlertWrite,
    /// The device does not report a writable low battery prompt flag.
    #[error("unsupported device low battery prompt write")]
    InvalidLowBatteryPromptWrite,
    /// The device does not report a writable wearing-tone flag.
    #[error("unsupported device wearing tone write")]
    InvalidWearingToneWrite,
    /// The device does not report a writable ambient sound mode prompt flag.
    #[error("unsupported device ambient sound prompt write")]
    InvalidAmbientSoundPromptWrite,
    /// The device does not report a writable Dolby Audio flag.
    #[error("unsupported device Dolby Audio write")]
    InvalidDolbyAudioWrite,
    /// The device does not report a writable side tone flag.
    #[error("unsupported device side tone write")]
    InvalidSideToneWrite,
    /// The device does not report a writable surround sound flag.
    #[error("unsupported device surround sound write")]
    InvalidSurroundSoundWrite,
    /// The device does not report a writable touch lock flag.
    #[error("unsupported device touch lock write")]
    InvalidTouchLockWrite,
    /// The device does not report a writable buttons-enabled flag.
    #[error("unsupported device buttons write")]
    InvalidButtonsEnabledWrite,
    /// The selected colorful-light field or its state is not writable.
    #[error("unsupported device colorful lights write")]
    InvalidColorfulLightsWrite,
    /// The selected volume balance or its state is not writable.
    #[error("unsupported device volume balance write")]
    InvalidVolumeBalanceWrite,
    /// The confirmed state cannot support an LDAC write because only one earbud
    /// is connected.
    #[error("device LDAC state is unavailable for a write")]
    LdacUnavailable,
    /// A state field carries an unrecognized value.
    #[error("invalid device state value")]
    InvalidStateValue,
    /// The selected D1301 sleep setting does not match the measured write format.
    #[error("unsupported device sleep setting write")]
    InvalidSleepSettingWrite,
    /// The selected timer, alarm or post-sleep operation is not supported here.
    #[error("unsupported device sleep operation")]
    InvalidSleepOperation,
    /// A `15 85` body is neither a confirmed timer write nor a confirmed action write.
    #[error("invalid device sleep control write")]
    InvalidSleepControl,
    /// The requested alarm record is outside the measured write format.
    #[error("unsupported device alarm write")]
    InvalidAlarmWrite,
    /// An auto-stop timer reply or requested value is outside the measured format.
    #[error("invalid device auto stop timer")]
    InvalidAutoStopTimer,
    /// An alarm list does not consist of whole measured records.
    #[error("invalid device alarm list")]
    InvalidAlarmList,
    /// A firmware string does not follow the reported version format.
    #[error("invalid device firmware version")]
    InvalidFirmware,
}

/// Decodes the seven extended sound-mode fields and their ambient mode.
///
/// A byte outside the documented set decodes as `None` where the field is
/// readable, never as a known default: such a value does not confirm a write and
/// cannot satisfy a sub-mode migration requirement. The raw block is retained so
/// a single-step write can echo the fields it does not change. An unrecognized
/// ambient byte leaves the whole state unusable, matching the existing decoder.
fn decode_extended_sound_modes(
    model: ModelDriver,
    body: &[u8],
) -> Result<(SoundMode, ExtendedSoundModes), ModelError> {
    let fields = match model {
        ModelDriver::A3947 => A3947_SOUND_MODE_FIELDS,
        ModelDriver::A3955 => A3955_SOUND_MODE_FIELDS,
        _ => return Err(ModelError::UnknownModel),
    };
    let block: [u8; 7] = body
        .get(fields)
        .and_then(|controls| controls.try_into().ok())
        .ok_or(ModelError::IncompleteState)?;
    let mode = match block[0] {
        0 => SoundMode::NoiseCanceling,
        1 => SoundMode::Transparency,
        2 => SoundMode::Normal,
        _ => return Err(ModelError::UnknownSoundMode),
    };
    let (manual_noise_canceling, adaptive_noise_canceling) = match model {
        ModelDriver::A3947 => (
            Some(block[1] >> 4).filter(|level| *level <= 5),
            Some(block[1] & 0x0f).filter(|level| *level <= 5),
        ),
        ModelDriver::A3955 => (
            Some(block[1] >> 4).filter(|level| (1..=5).contains(level)),
            Some(block[1] & 0x0f).filter(|level| (1..=3).contains(level)),
        ),
        _ => (None, None),
    };
    let (environment_detection, transportation_mode, multi_scene, adaptive_sensitivity_level) =
        match model {
            ModelDriver::A3947 => (
                match block[5] {
                    0 => Some(false),
                    1 => Some(true),
                    _ => None,
                },
                TransportationMode::decode(block[6]),
                None,
                None,
            ),
            ModelDriver::A3955 => (
                None,
                None,
                MultiSceneNoiseCanceling::decode(block[6]),
                Some(block[5]),
            ),
            _ => (None, None, None, None),
        };
    Ok((
        mode,
        ExtendedSoundModes {
            block,
            manual_noise_canceling,
            adaptive_noise_canceling,
            transparency_mode: TransparencyMode::decode(block[2]),
            noise_canceling_mode: NoiseCancelingMode::decode(model, block[3]),
            wind_noise_suppression: Some(block[4] & 1 != 0),
            wind_noise_detected: Some(block[4] & 2 != 0),
            environment_detection,
            transportation_mode,
            multi_scene_noise_canceling: multi_scene,
            adaptive_sensitivity_level,
        },
    ))
}

/// Reads both measured A3954 equalizer channels. A channel that starts with the
/// absent marker is unknown; the preset is shared by the two channels.
pub(crate) fn a3954_equalizer_channels(
    body: &[u8],
) -> (Option<EqualizerSetting>, Option<EqualizerSetting>) {
    let Some(preset_id) = a3954_equalizer_preset(body) else {
        return (None, None);
    };
    (
        a3954_equalizer_channel(body, A3954_EQUALIZER_BANDS, preset_id),
        a3954_equalizer_channel(body, A3954_EQUALIZER_BANDS_SECOND, preset_id),
    )
}

fn a3954_equalizer_preset(body: &[u8]) -> Option<u16> {
    let preset_id: [u8; 2] = body.get(A3954_EQUALIZER_PRESET)?.try_into().ok()?;
    Some(u16::from_le_bytes(preset_id))
}

fn a3954_equalizer_channel(
    body: &[u8],
    range: std::ops::Range<usize>,
    preset_id: u16,
) -> Option<EqualizerSetting> {
    let bands: [u8; 10] = body.get(range)?.try_into().ok()?;
    if bands[0] == u8::MAX {
        return None;
    }
    Some(EqualizerSetting {
        preset_id,
        volume_adjustments: bands.map(EqualizerSetting::band_gain),
    })
}

/// Reads the A3954 auto power off value. An unrecognized flag or duration index
/// is not reported as a confirmed value.
fn a3954_auto_power_off(body: &[u8]) -> Option<AutoPowerOff> {
    let [enabled, duration] = body.get(A3954_AUTO_POWER_OFF)?.try_into().ok()?;
    let enabled = optional_bool(enabled)?;
    (duration < a3028::AUTO_POWER_OFF_DURATION_COUNT).then_some(AutoPowerOff { enabled, duration })
}

/// Reads the A3954 high-volume limiter without treating unknown flags as false.
fn a3954_limit_high_volume(body: &[u8]) -> Option<LimitHighVolume> {
    let [enabled, db_limit, refresh_rate] = body.get(A3954_LIMIT_HIGH_VOLUME)?.try_into().ok()?;
    Some(LimitHighVolume {
        enabled: optional_bool(enabled)?,
        db_limit,
        refresh_rate: VolumeLimitRefreshRate::decode(refresh_rate)?,
    })
}

/// The mode byte of the measured A3954 spatial-audio controls.
pub(crate) const fn a3954_spatial_audio_mode_wire(mode: SpatialAudioMode) -> u8 {
    match mode {
        SpatialAudioMode::Music => 0,
        SpatialAudioMode::Podcast => 1,
        SpatialAudioMode::Movie => 2,
        SpatialAudioMode::Gaming => 3,
    }
}

const fn a3954_spatial_audio_mode(byte: u8) -> Option<SpatialAudioMode> {
    match byte {
        0 => Some(SpatialAudioMode::Music),
        1 => Some(SpatialAudioMode::Podcast),
        2 => Some(SpatialAudioMode::Movie),
        3 => Some(SpatialAudioMode::Gaming),
        _ => None,
    }
}

/// The A3954 music (stage) byte. The captured state reports zero while spatial
/// audio is off; the legacy parser normalizes that byte to its default `Fixed`,
/// so zero is a known encoding of the fixed mode.
const fn a3954_spatial_audio_music_mode(byte: u8) -> Option<SpatialAudioMusicMode> {
    match byte {
        0 | 1 => Some(SpatialAudioMusicMode::Fixed),
        2 => Some(SpatialAudioMusicMode::HeadTracking),
        _ => None,
    }
}

/// Reads the three A3954 spatial-audio controls when every field is measured.
fn a3954_spatial_audio(body: &[u8]) -> Option<SpatialAudioState> {
    let bytes: [u8; 3] = body.get(A3954_SPATIAL_AUDIO)?.try_into().ok()?;
    Some(SpatialAudioState {
        enabled: optional_bool(bytes[0])?,
        mode: a3954_spatial_audio_mode(bytes[2])?,
        music_mode: Some(a3954_spatial_audio_music_mode(bytes[1])?),
    })
}

/// Encodes the `10 81` enable body from the requested measured controls.
fn a3954_spatial_audio_enable_command(controls: SpatialAudioState) -> SpatialAudioCommand {
    SpatialAudioCommand::new(
        SPATIAL_AUDIO_COMMAND,
        vec![
            u8::from(controls.enabled),
            controls.music_mode.map_or(0, SpatialAudioMusicMode::wire),
            a3954_spatial_audio_mode_wire(controls.mode),
        ],
        controls,
    )
}

const LIBERTY_PRESS_BUTTONS: [FamilyButton; 8] = [
    FamilyButton::LeftSinglePress,
    FamilyButton::RightSinglePress,
    FamilyButton::LeftDoublePress,
    FamilyButton::RightDoublePress,
    FamilyButton::LeftTriplePress,
    FamilyButton::RightTriplePress,
    FamilyButton::LeftLongPress,
    FamilyButton::RightLongPress,
];

/// Reads Liberty 4's six configurable `[enabled, action]` entries.
///
/// Single and double press occupy body 104..112, four non-configurable
/// long-press bytes follow, and triple press occupies body 116..120. The
/// registration ignores the enabled flags for availability but preserves them
/// in the decoded status. Unknown actions hide only their own gesture.
fn a3953_buttons(body: &[u8]) -> Option<FamilyButtonConfiguration> {
    let bytes = body.get(104..120)?;
    let mut buttons = FamilyButtonConfiguration::new();
    for (index, button) in LIBERTY_PRESS_BUTTONS[..6].iter().copied().enumerate() {
        let offset = if index < 4 { index * 2 } else { index * 2 + 4 };
        let status = FamilyButtonStatus::tws_low_bits_with_flags(bytes[offset], bytes[offset + 1]);
        if [status.connected_action, status.disconnected_action]
            .into_iter()
            .all(|action| action == DISABLED_ACTION || COMMON_BUTTON_ACTIONS.contains(&action))
        {
            buttons.set(button, status);
        }
    }
    Some(buttons)
}

/// Reads Liberty 5's eight one-byte action entries at body 110..118.
///
/// This layout has no enabled bytes. Each byte packs the connected action into
/// the low nibble and preserves the separated action in the high nibble.
fn a3957_buttons(body: &[u8]) -> Option<FamilyButtonConfiguration> {
    let bytes = body.get(110..118)?;
    let mut buttons = FamilyButtonConfiguration::new();
    for (button, byte) in LIBERTY_PRESS_BUTTONS.into_iter().zip(bytes) {
        let status = FamilyButtonStatus::tws_low_bits(None, *byte);
        if [status.connected_action, status.disconnected_action]
            .into_iter()
            .all(|action| action == DISABLED_ACTION || COMMON_BUTTON_ACTIONS.contains(&action))
        {
            buttons.set(button, status);
        }
    }
    Some(buttons)
}

/// The action ids the A3954 registration offers for one button.
fn a3954_button_actions(button: FamilyButton) -> &'static [u8] {
    match button {
        FamilyButton::LeftSlideUp | FamilyButton::RightSlideUp => A3954_SLIDE_UP_ACTIONS,
        FamilyButton::LeftSlideDown | FamilyButton::RightSlideDown => A3954_SLIDE_DOWN_ACTIONS,
        _ => A3954_BUTTON_ACTIONS,
    }
}

/// Reads the twelve A3954 button action bytes.
///
/// Each byte packs the action used while both earbuds are connected into the
/// low nibble and the action used while they are separated into the high
/// nibble. A half that is neither an assignable action of that button nor the
/// disabled sentinel cannot confirm a write, so only that button is reported
/// as unknown: the other buttons stay readable and writable.
fn a3954_buttons(body: &[u8]) -> Option<FamilyButtonConfiguration> {
    let main = body.get(A3954_BUTTONS_MAIN)?;
    let slide = body.get(A3954_BUTTONS_SLIDE)?;
    let mut buttons = FamilyButtonConfiguration::new();
    for (index, button) in A3954_BUTTONS.into_iter().enumerate() {
        let byte = if index < main.len() {
            main[index]
        } else {
            slide[index - main.len()]
        };
        let status = FamilyButtonStatus::tws_low_bits(None, byte);
        let known = |action: u8| {
            action == DISABLED_ACTION || a3954_button_actions(button).contains(&action)
        };
        if known(status.connected_action) && known(status.disconnected_action) {
            buttons.set(button, status);
        }
    }
    Some(buttons)
}

/// Builds the measured A3954 equalizer write from the current state.
///
/// The write repeats the requested curve on both channels, carries the state's
/// hear-id fields with hear-id disabled so the curve takes effect, and ends with
/// the active curve interleaved with zeroes. Both earbuds must be connected for
/// the legacy driver to expose the curve, so a state that reports only one
/// earbud rejects the write before transmission.
fn a3954_equalizer_write_body(
    setting: EqualizerSetting,
    state: &[u8],
) -> Result<Vec<u8>, ModelError> {
    if !setting.is_writable() {
        return Err(ModelError::InvalidEqualizerWrite);
    }
    if state.len() < A3954_STATE_LENGTH {
        return Err(ModelError::IncompleteState);
    }
    if state[A3954_TWS_CONNECTED] != 1 {
        return Err(ModelError::InvalidEqualizerWrite);
    }
    let bands = setting.volume_adjustments.map(EqualizerSetting::band_byte);
    let mut body = Vec::with_capacity(A3954_EQUALIZER_WRITE_LENGTH);
    body.extend_from_slice(&setting.preset_id.to_le_bytes());
    // The favorite music genre precedes the curve on the write.
    body.extend_from_slice(&state[A3954_HEAR_ID_GENRE]);
    body.extend_from_slice(&bands);
    body.extend_from_slice(&bands);
    body.extend_from_slice(&[0, 0]);
    // The measured write disables hear id so the requested curve is in effect.
    body.push(0);
    body.extend_from_slice(&state[A3954_HEAR_ID_VOLUME]);
    body.extend_from_slice(&state[A3954_HEAR_ID_TIME]);
    body.push(state[A3954_HEAR_ID_TYPE]);
    body.extend_from_slice(&state[A3954_HEAR_ID_CUSTOM]);
    // The active curve repeats as interleaved gain/zero pairs after the hear-id fields.
    for _ in 0..2 {
        for band in bands {
            body.push(band);
            body.push(0);
        }
    }
    body.extend_from_slice(&[0, 0]);
    debug_assert_eq!(body.len(), A3954_EQUALIZER_WRITE_LENGTH);
    Ok(body)
}

/// Builds the measured A3954 spatial-audio disable body from the current state.
///
/// The legacy `handle_spatial_audio` turns spatial audio off by resending the
/// current equalizer configuration unchanged (`03 87`): the state's preset and
/// genre, both measured channel curves (an absent channel stays `FF`), the
/// hear-id block with its enable flag, and the curve the enabled hear id makes
/// effective interleaved with zeroes. The common equalizer writer cannot be
/// used because it disables hear id and duplicates the requested curve.
fn a3954_spatial_audio_disable_body(state: &[u8]) -> Result<Vec<u8>, ModelError> {
    if state.len() < A3954_STATE_LENGTH {
        return Err(ModelError::IncompleteState);
    }
    // The legacy decoder reads the flag as `byte == 1` and normalizes an
    // unrecognized hear-id type to its default.
    let hear_id_enabled = state[A3954_HEAR_ID_ENABLED] == 1;
    let hear_id_type = match state[A3954_HEAR_ID_TYPE] {
        0 | A3954_HEAR_ID_TYPE_CUSTOM | 2 => state[A3954_HEAR_ID_TYPE],
        _ => 0,
    };
    let active: &[u8] = if hear_id_enabled {
        if hear_id_type == A3954_HEAR_ID_TYPE_CUSTOM {
            &state[A3954_HEAR_ID_CUSTOM]
        } else {
            &state[A3954_HEAR_ID_VOLUME]
        }
    } else {
        &state[A3954_EQUALIZER_BANDS.start..A3954_EQUALIZER_BANDS_SECOND.end]
    };
    let mut body = Vec::with_capacity(A3954_EQUALIZER_WRITE_LENGTH);
    body.extend_from_slice(&state[A3954_EQUALIZER_PRESET]);
    body.extend_from_slice(&state[A3954_HEAR_ID_GENRE]);
    body.extend_from_slice(&state[A3954_EQUALIZER_BANDS]);
    body.extend_from_slice(&state[A3954_EQUALIZER_BANDS_SECOND]);
    body.extend_from_slice(&[0, 0]);
    body.push(u8::from(hear_id_enabled));
    body.extend_from_slice(&state[A3954_HEAR_ID_VOLUME]);
    body.extend_from_slice(&state[A3954_HEAR_ID_TIME]);
    body.push(hear_id_type);
    body.extend_from_slice(&state[A3954_HEAR_ID_CUSTOM]);
    for byte in active {
        body.push(*byte);
        body.push(0);
    }
    body.extend_from_slice(&[0, 0]);
    debug_assert_eq!(body.len(), A3954_EQUALIZER_WRITE_LENGTH);
    Ok(body)
}

fn a3954_state_serial_is_recognized(body: &[u8]) -> bool {
    let Some(serial) = body.get(16..32) else {
        return false;
    };
    // The published capture keeps the serial as ASCII zeroes.
    serial.iter().all(|byte| *byte == b'0')
        || RedactedSerial::parse(serial).is_ok_and(|serial| serial.identifies(ModelDriver::A3954))
}

struct RedactedSerial<'a>(&'a [u8; 16]);

impl<'a> RedactedSerial<'a> {
    fn parse(bytes: &'a [u8]) -> Result<Self, ModelError> {
        let bytes: &[u8; 16] = bytes.try_into().map_err(|_| ModelError::InvalidIdentity)?;
        if !bytes.iter().all(u8::is_ascii_alphanumeric) {
            return Err(ModelError::InvalidIdentity);
        }
        Ok(Self(bytes))
    }

    fn identifies(&self, model: ModelDriver) -> bool {
        let code = model.code().as_bytes();
        self.0.starts_with(code) || self.0.starts_with(&code[1..])
    }

    /// Whether the serial starts with an ASCII prefix.
    fn starts_with(&self, prefix: &[u8]) -> bool {
        self.0.starts_with(prefix)
    }
}

impl fmt::Display for RedactedSerial<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("<redacted-serial>")
    }
}

impl fmt::Debug for RedactedSerial<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(self, f)
    }
}

/// Reads one measured flag byte only when it is one of the measured values.
///
/// The legacy parsers treat every non-one byte as `false`; an unrecognized value
/// is not a confirmed setting for a write, so it stays unknown instead.
pub(crate) fn optional_bool(byte: u8) -> Option<bool> {
    match byte {
        0 => Some(false),
        1 => Some(true),
        _ => None,
    }
}

/// Reads a battery charging byte the way the legacy `IsBatteryCharging` parser
/// does: only the value one is charging, and every other value is not charging.
///
/// The legacy setting handler publishes this flag as information, never as a
/// write, so the measured mapping is the reported value rather than an unknown
/// byte: a device that reports a non-one charging byte reports "not charging".
pub(crate) const fn battery_charging(byte: u8) -> bool {
    byte == 1
}

/// Reads the leading TWS host-device byte the legacy `HostDevice` parser decodes.
///
/// A byte outside the two measured sides stays unknown instead of naming a host
/// the device did not report; the legacy parser would reject the whole state,
/// while the modular core keeps the rest of the confirmed state readable.
pub(crate) fn host_device(body: &[u8]) -> Option<HostDevice> {
    match body.first().copied() {
        Some(0) => Some(HostDevice::Left),
        Some(1) => Some(HostDevice::Right),
        _ => None,
    }
}

fn battery_percent(raw: u8, scale: u8, offset: u8) -> Result<Option<u8>, ModelError> {
    if raw == u8::MAX {
        return Ok(None);
    }
    let step = raw.checked_add(offset).ok_or(ModelError::InvalidBattery)?;
    if step > scale {
        return Err(ModelError::InvalidBattery);
    }
    Ok(Some((u16::from(step) * 100 / u16::from(scale)) as u8))
}

#[cfg(test)]
mod tests {
    use super::*;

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
    fn a3954_equalizer_write_expects_both_channels() {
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
                right: Some(curve),
            })
        );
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

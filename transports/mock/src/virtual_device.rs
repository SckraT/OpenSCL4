use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use bytes::{Bytes, BytesMut};
use openscl4_models::{
    A3004_EQUALIZER_BANDS, A3004_EQUALIZER_PRESET, A3004_SOUND_MODE_FIELDS, A3005_AUTO_POWER_OFF,
    A3005_DUAL_CONNECTIONS, A3005_EQUALIZER_BANDS, A3005_EQUALIZER_PRESET, A3027_WEARING_DETECTION,
    A3028_AUTO_POWER_OFF, A3028_EQUALIZER_BANDS, A3028_EQUALIZER_COMMAND, A3028_EQUALIZER_PRESET,
    A3028_SOUND_MODE_FIELDS, A3031_AUTO_POWER_OFF, A3031_EQUALIZER_CHANNEL_1,
    A3031_EQUALIZER_CHANNEL_2, A3031_EQUALIZER_PRESET, A3031_SOUND_MODE_FIELDS, A3031_TOUCH_TONE,
    A3031_TWS_CONNECTED, A3033_EQUALIZER_BANDS, A3033_EQUALIZER_PRESET, A3033_WEARING_DETECTION,
    A3035_AUTO_PLAY_PAUSE, A3035_AUTO_POWER_OFF, A3035_BATTERY_ALERT, A3035_BUTTON_CONFIGURATION,
    A3035_DUAL_CONNECTIONS, A3035_EQUALIZER_BANDS, A3035_EQUALIZER_PRESET, A3035_LDAC,
    A3035_LIMIT_HIGH_VOLUME, A3035_SOUND_MODE_CYCLE, A3035_SOUND_MODE_FIELDS, A3035_VOICE_PROMPT,
    A3040_AUTO_POWER_OFF, A3040_BUTTON_CONFIGURATION, A3040_DUAL_CONNECTIONS,
    A3040_EQUALIZER_BANDS, A3040_EQUALIZER_PRESET, A3040_LDAC, A3040_LIMIT_HIGH_VOLUME,
    A3040_LOW_BATTERY_PROMPT, A3040_SOUND_MODE_CYCLE, A3040_SOUND_MODE_FIELDS, A3040_VOICE_PROMPT,
    A3062_AUTO_POWER_OFF, A3062_BUTTON_CONFIGURATION, A3062_DOLBY_AUDIO, A3062_DUAL_CONNECTIONS,
    A3062_EQUALIZER_BANDS, A3062_EQUALIZER_PRESET, A3062_LDAC, A3062_LIMIT_HIGH_VOLUME,
    A3062_LOW_BATTERY_PROMPT, A3062_LOW_BATTERY_PROMPT_COMMAND, A3062_SIDE_TONE,
    A3062_SOUND_MODE_CYCLE, A3062_SOUND_MODE_FIELDS, A3062_VOICE_PROMPT,
    A3116_AUTO_POWER_OFF_COMMAND, A3116_AUTO_POWER_OFF_FIELD, A3116_EQUALIZER_BANDS,
    A3116_EQUALIZER_BANDS_COMMAND, A3116_EQUALIZER_PRESET, A3116_EQUALIZER_PRESET_COMMAND,
    A3116_POWER_OFF_COMMAND, A3116_VOICE_PROMPT_COMMAND, A3116_VOICE_PROMPT_READ_COMMAND,
    A3116_VOLUME_COMMAND, A3116_VOLUME_FIELD, A3926_BUTTONS, A3930_A3951_BUTTONS,
    A3931_AUTO_POWER_OFF, A3931_BUTTON_CONFIGURATION, A3931_EQUALIZER_CHANNEL_1,
    A3931_EQUALIZER_CHANNEL_2, A3931_EQUALIZER_COMMAND, A3931_EQUALIZER_PRESET,
    A3931_SOUND_MODE_FIELDS, A3931_STATE_LENGTH, A3931_TOUCH_TONE, A3933_BUTTON_CONFIGURATION,
    A3933_EQUALIZER_CHANNEL_1, A3933_EQUALIZER_CHANNEL_2, A3933_EQUALIZER_COMMAND,
    A3933_EQUALIZER_PRESET, A3933_GAMING_MODE, A3933_SOUND_MODE_FIELDS, A3933_STATE_LENGTH,
    A3933_TOUCH_TONE, A3936_AUTO_POWER_OFF, A3936_BUTTONS, A3936_DUAL_CONNECTIONS,
    A3936_GAMING_MODE, A3936_LDAC, A3936_SOUND_MODE_FIELDS, A3936_TOUCH_TONE,
    A3944_EQUALIZER_BANDS, A3944_EQUALIZER_PRESET, A3945_BUTTONS, A3945_EQUALIZER_LEFT_BANDS,
    A3945_EQUALIZER_PRESET, A3945_EQUALIZER_RIGHT_BANDS, A3945_GAMING_MODE,
    A3945_WEARING_DETECTION, A3947_AUTO_PLAY_PAUSE, A3947_EQUALIZER_BANDS, A3947_EQUALIZER_PRESET,
    A3947_GAMING_MODE, A3947_LIMIT_HIGH_VOLUME, A3947_LOW_BATTERY_PROMPT,
    A3947_SOUND_LEAK_COMPENSATION_COMMAND, A3947_SOUND_MODE_FIELDS, A3947_SURROUND_SOUND,
    A3947_TOUCH_LOCK_COMMAND, A3947_TOUCH_TONE, A3947_WEARING_TONE, A3948_EQUALIZER_BANDS,
    A3948_EQUALIZER_PRESET, A3949_BUTTON_COMMAND, A3949_BUTTONS, A3949_EQUALIZER_BANDS,
    A3949_EQUALIZER_COMMAND, A3949_EQUALIZER_PRESET, A3949_EQUALIZER_WRITE_BANDS,
    A3949_EQUALIZER_WRITE_PRESET, A3949_GAMING_MODE, A3949_RESET_BUTTONS_COMMAND, A3949_TOUCH_TONE,
    A3949_TOUCH_TONE_COMMAND, A3951_TOUCH_TONE, A3951_WEARING_DETECTION, A3952_AUTO_POWER_OFF,
    A3952_BUTTONS, A3952_LDAC, A3952_SOUND_MODE_FIELDS, A3952_TOUCH_TONE, A3952_WEARING_DETECTION,
    A3952_WEARING_TONE, A3953_AMBIENT_SOUND_MODE_CYCLE, A3953_AMBIENT_SOUND_PROMPT,
    A3953_AUTO_POWER_OFF, A3953_DUAL_CONNECTIONS, A3953_EQUALIZER_BANDS, A3953_EQUALIZER_PRESET,
    A3953_EQUALIZER_RIGHT_BANDS, A3953_LDAC, A3953_LOW_BATTERY_PROMPT, A3953_PRESS_SENSITIVITY,
    A3953_SOUND_MODE_FIELDS, A3953_SPATIAL_AUDIO, A3953_WEARING_DETECTION, A3953_WEARING_TONE,
    A3954_AMBIENT_SOUND_MODE_CYCLE, A3954_AUTO_POWER_OFF, A3954_BUTTONS, A3954_BUTTONS_MAIN,
    A3954_BUTTONS_SLIDE, A3954_CASE_FEATURES, A3954_CASE_LANGUAGE, A3954_DUAL_CONNECTIONS,
    A3954_EASY_CHAT_ENABLED, A3954_EASY_CHAT_WAIT_TIME, A3954_EQUALIZER_BANDS,
    A3954_EQUALIZER_BANDS_SECOND, A3954_EQUALIZER_PRESET, A3954_EQUALIZER_WRITE_BANDS,
    A3954_EQUALIZER_WRITE_HEAR_ID_ENABLED, A3954_EQUALIZER_WRITE_PRESET, A3954_HEAR_ID_ENABLED,
    A3954_LDAC, A3954_LIMIT_HIGH_VOLUME, A3954_LOW_BATTERY_PROMPT, A3954_SOUND_LEAK_COMPENSATION,
    A3954_SOUND_MODE, A3954_SPATIAL_AUDIO, A3954_WEARING_DETECTION, A3955_AMBIENT_SOUND_MODE_CYCLE,
    A3955_ANC_PERSONALIZED_TO_EAR_CANAL, A3955_DUAL_CONNECTIONS, A3955_EQUALIZER_BANDS,
    A3955_EQUALIZER_PRESET, A3955_LIMIT_HIGH_VOLUME, A3955_LOW_BATTERY_PROMPT,
    A3955_SOUND_MODE_FIELDS, A3955_TOUCH_TONE, A3957_AMBIENT_SOUND_MODE_CYCLE,
    A3957_AUTO_POWER_OFF, A3957_DUAL_CONNECTIONS, A3957_EQUALIZER_BANDS, A3957_EQUALIZER_PRESET,
    A3957_EQUALIZER_RIGHT_BANDS, A3957_GAMING_MODE, A3957_LDAC, A3957_LIMIT_HIGH_VOLUME,
    A3957_LOW_BATTERY_PROMPT, A3957_SOUND_LEAK_COMPENSATION, A3957_SOUND_LEAK_COMPENSATION_COMMAND,
    A3957_SOUND_MODE_FIELDS, A3957_TOUCH_TONE, A3957_WEARING_DETECTION, A3957_WEARING_TONE,
    A3959_AMBIENT_SOUND_MODE_CYCLE, A3959_AUTO_POWER_OFF, A3959_DUAL_CONNECTIONS,
    A3959_EQUALIZER_BANDS, A3959_EQUALIZER_PRESET, A3959_GAMING_MODE, A3959_LOW_BATTERY_PROMPT,
    A3959_SOUND_MODE_FIELDS, A3959_SURROUND_SOUND, A3968_AUTO_POWER_OFF, A3968_BUTTONS,
    A3968_DUAL_CONNECTIONS, A3968_SOUND_MODE_FIELDS, A3968_SURROUND_SOUND, A3968_TOUCH_TONE,
    AMBIENT_SOUND_PROMPT_COMMAND, ANC_PERSONALIZED_TO_EAR_CANAL_COMMAND, AUTO_PLAY_PAUSE_COMMAND,
    AUTO_POWER_OFF_COMMAND, BATTERY_PROMPT_COMMAND, BUTTON_CONFIGURATION_COMMAND,
    BUTTON_ENABLED_COMMAND, BUTTON_RESET_COMMAND, BUTTONS_ENABLED_COMMAND,
    CALL_BUTTON_CONFIGURATION_COMMAND, CASE_FEATURES_COMMAND, CASE_LANGUAGE_COMMAND,
    COLORFUL_LIGHTS_AUTO_OFF_COMMAND, COLORFUL_LIGHTS_BRIGHTNESS_COMMAND,
    COLORFUL_LIGHTS_COLOR_COMMAND, COLORFUL_LIGHTS_ENABLED_COMMAND, COLORFUL_LIGHTS_MODE_COMMAND,
    D1202_AUTO_POWER_OFF, D1202_BUTTONS, D1202_BUTTONS_OFFSETS, D1202_DUAL_CONNECTIONS,
    D1202_EQUALIZER_BANDS, D1202_EQUALIZER_COMMAND, D1202_EQUALIZER_PRESET,
    D1202_EQUALIZER_RIGHT_BANDS, D1202_LDAC, D1202_LIMIT_HIGH_VOLUME, D1202_LOW_BATTERY_PROMPT,
    D1202_SOUND_MODE_FIELDS, D1202_SPATIAL_AUDIO, D1202_TOUCH_TONE, DISABLED_ACTION,
    DOLBY_AUDIO_COMMAND, DUAL_CONNECTIONS_COMMAND, DUAL_CONNECTIONS_CONNECT_COMMAND,
    DUAL_CONNECTIONS_DISCONNECT_COMMAND, DUAL_CONNECTIONS_FORGET_COMMAND, DualButton,
    EASY_CHAT_COMMAND, EQUALIZER_COMMAND, EQUALIZER_PRESET, EQUALIZER_WITH_DRC_COMMAND,
    FamilyButton, GAMING_MODE_COMMAND, IDENTITY_COMMAND, IMMERSIVE_EXPERIENCE_COMMAND,
    LDAC_COMMAND, LDAC_STATE_COMMAND, LIMIT_HIGH_VOLUME_COMMAND,
    LIMIT_HIGH_VOLUME_REFRESH_RATE_COMMAND, ModelDriver, PRESS_SENSITIVITY_COMMAND,
    SEPARATE_IDENTITY_EQUALIZER_BANDS, SIDE_TONE_COMMAND, SOUND_LEAK_COMPENSATION_COMMAND,
    SOUND_MODE_COMMAND, SOUND_MODE_CYCLE_COMMAND, SOUND_MODES, SPATIAL_AUDIO_COMMAND,
    STATE_COMMAND, SURROUND_SOUND_COMMAND, SoundMode, SoundModeSetting, SoundModeWrite,
    TOUCH_TONE_COMMAND, VOICE_PROMPT_COMMAND, VOICE_PROMPT_FLAG_COMMAND, VOLUME_BALANCE_COMMAND,
    WEARING_DETECTION_COMMAND, button_entries, call_button_entries, d1301, paired_layout,
};
use openscl4_protocol::{Direction, Frame, FrameDecoder, encode_frame, encode_frame_with};
use openscl4_transport::{ConnectTarget, TransportError, TransportLink, TransportProvider};

use crate::{MockDisconnect, WithoutSoundModeAck, open_link};

const A3954_IDENTITY_REPLY: &[u8] =
    b"\x09\xff\0\0\x01\x01\x05\x24\x0004.2904.29A3954DEMO0000000\xb8";
/// The measured P31i and R60i NC state bodies of the D1202 family.
const D1202_STATE_REPLY: &[u8] = include_bytes!("../../../core/data/d1202-pilot-state.bin");
const D1202C_STATE_REPLY: &[u8] = include_bytes!("../../../core/data/d1202c-pilot-state.bin");
/// The measured A3953 state body with the synthetic model-prefixed serial.
const A3953_STATE_REPLY: &[u8] = include_bytes!("../../../core/data/a3953-pilot-state.bin");
/// The measured A3957 state body with the synthetic model-prefixed serial.
const A3957_STATE_REPLY: &[u8] = include_bytes!("../../../core/data/a3957-pilot-state.bin");
/// The shared `01 05` identity layout: both firmware versions and the masked serial.
const A3953_IDENTITY_REPLY: &[u8] =
    b"\x09\xff\0\0\x01\x01\x05\x24\x0003.2303.233953TEST00000000\xb3";
const A3957_IDENTITY_REPLY: &[u8] =
    b"\x09\xff\0\0\x01\x01\x05\x24\x0003.9003.903957TEST00000000\xbf";
const A3004_STATE_REPLY: &[u8] = include_bytes!("../../../core/data/a3004-pilot-state.bin");
const A3005_STATE_REPLY: &[u8] = include_bytes!("../../../core/data/a3005-pilot-state.bin");
const A3033_STATE_REPLY: &[u8] = include_bytes!("../../../core/data/a3033-pilot-state.bin");
const A3035_STATE_REPLY: &[u8] = include_bytes!("../../../core/data/a3035-state-reference.bin");
const A3040_STATE_REPLY: &[u8] = include_bytes!("../../../core/data/a3040-state-reference.bin");
const A3949_STATE_REPLY: &[u8] = include_bytes!("../../../core/data/a3949-pilot-state.bin");
/// The measured Liberty 4 NC and P40i states used by the virtual devices.
const A3947_STATE_REPLY: &[u8] = include_bytes!("../../../core/data/a3947-pilot-state.bin");
const A3955_STATE_REPLY: &[u8] = include_bytes!("../../../core/data/a3955-pilot-state.bin");
const A3936_STATE_REPLY: &[u8] = include_bytes!("../../../core/data/a3936-pilot-state.bin");
const A3952_STATE_REPLY: &[u8] = include_bytes!("../../../core/data/a3952-pilot-state.bin");
const A3968_STATE_REPLY: &[u8] = include_bytes!("../../../core/data/a3968-pilot-state.bin");
/// The family's dual-state reference bodies. A3944 keeps a trailing block the
/// legacy parser ignores; the complete measured response is used as its state.
const A3944_STATE_REPLY: &[u8] = include_bytes!("../../../core/data/a3944-pilot-state.bin");
const A3945_STATE_REPLY: &[u8] = include_bytes!("../../../core/data/a3945-pilot-state.bin");
const A3948_STATE_REPLY: &[u8] = include_bytes!("../../../core/data/a3948-pilot-state.bin");
const A3959_STATE_REPLY: &[u8] = include_bytes!("../../../core/data/a3959-pilot-state.bin");
const A3959_GAMING_UNAVAILABLE_STATE_REPLY: &[u8] =
    include_bytes!("../../../core/data/a3959-gaming-unavailable-state.bin");
/// The two fixed A3005 peer-list pages from `core/data`.
const A3005_PEER_PAGES: [&[u8]; 2] = [
    include_bytes!("../../../core/data/a3005-peers-page-1.bin"),
    include_bytes!("../../../core/data/a3005-peers-page-2.bin"),
];
const A3949_GAMING_REPLIES: [&[u8]; 2] = [
    include_bytes!("../../../core/data/a3949-gaming-off.bin"),
    include_bytes!("../../../core/data/a3949-gaming-on.bin"),
];
const A3954_STATE_REPLY: &[u8] = include_bytes!("../../../core/data/a3954-pilot-state.bin");
/// A captured D1301 sleep state: post-sleep audio enabled and set to pause.
const D1301_STATE_REPLY: &[u8] = include_bytes!("../../../core/data/d1301-post-sleep-pause.bin");
/// The published D1301 targeted replies for the values outside `01 01`.
const D1301_AUTO_STOP_TIMER_REPLY: &[u8] =
    include_bytes!("../../../core/data/d1301-auto-stop-timer.bin");
const D1301_ALARMS_FILLED_REPLY: &[u8] =
    include_bytes!("../../../core/data/d1301-alarms-filled.bin");
/// The fixed masked peer-list pages the virtual A3954 replays. The record
/// layout is the A3954 capture in the legacy parser test; identifiers are
/// synthetic and the two-page container exercises page collection.
const A3954_PEER_PAGES: [&[u8]; 2] = [
    include_bytes!("../../../core/data/a3954-peers-page-1.bin"),
    include_bytes!("../../../core/data/a3954-peers-page-2.bin"),
];
/// Paired `dualWithPeers` state responses from `core/data`. The serial at body
/// offsets 14-29 is a synthetic model-specific value and the checksum is
/// recomputed; see `core/data/README.md`.
const A3330_STATE_REPLY: &[u8] = include_bytes!("../../../core/data/a3330-paired-state.bin");
const A3388_STATE_REPLY: &[u8] = include_bytes!("../../../core/data/a3388-paired-state.bin");
const A3876_STATE_REPLY: &[u8] = include_bytes!("../../../core/data/a3876-paired-state.bin");
const D1101_STATE_REPLY: &[u8] = include_bytes!("../../../core/data/d1101-paired-state.bin");
const A3062_MODE_REPLIES: [&[u8]; 3] = [
    include_bytes!("../../../core/data/a3062-mode-noise-canceling.bin"),
    include_bytes!("../../../core/data/a3062-mode-transparency.bin"),
    include_bytes!("../../../core/data/a3062-mode-normal.bin"),
];
/// The masked `0B 01` capture from `core/data/a3062-dual-connections.bin`.
const A3062_PEERS_REPLY: &[u8] = include_bytes!("../../../core/data/a3062-dual-connections.bin");

/// The documented third A3062 peer-record placeholder.
///
/// The masked capture holds two records; the third follows the same `0x28`
/// record layout with the next synthetic address and the name pattern the
/// session tests use. It stands in for a remembered peer the capture does not
/// hold, so a scripted list can show that a position now holds another
/// identity.
fn third_a3062_peer_record() -> Vec<u8> {
    let mut record = vec![0x28, 0];
    record.extend_from_slice(&[0x02, 0x00, 0x00, 0x00, 0x00, 0x03]);
    record.extend_from_slice(b"Tablet");
    record.resize(40, 0);
    record
}

/// A3116 state responses derived from the legacy driver fixture. The frames
/// carry no checksum, and the firmware variant decides whether the targeted
/// voice prompt read is available.
const A3116_STATE_REPLY: &[u8] = include_bytes!("../../../core/data/a3116-pilot-state.bin");
const A3116_OLD_FIRMWARE_STATE_REPLY: &[u8] =
    include_bytes!("../../../core/data/a3116-old-firmware-state.bin");
/// Separate-identity fixtures from `core/data/README.md`. A3909 keeps the
/// captured state body with a trailing byte that the legacy parser leaves
/// unread. The other three bodies are derived from the legacy state layout
/// because no physical capture exists. Every serial is synthetic and masked.
const A3909_IDENTITY_REPLY: &[u8] = include_bytes!("../../../core/data/a3909-identity.bin");
const A3909_STATE_REPLY: &[u8] = include_bytes!("../../../core/data/a3909-state.bin");
const A3926_IDENTITY_REPLY: &[u8] = include_bytes!("../../../core/data/a3926-identity.bin");
const A3926_STATE_REPLY: &[u8] = include_bytes!("../../../core/data/a3926-state.bin");
const A3930_IDENTITY_REPLY: &[u8] = include_bytes!("../../../core/data/a3930-identity.bin");
const A3930_STATE_REPLY: &[u8] = include_bytes!("../../../core/data/a3930-state.bin");
const A3930_LDAC_REPLY: &[u8] = include_bytes!("../../../core/data/a3930-ldac.bin");
const A3951_IDENTITY_REPLY: &[u8] = include_bytes!("../../../core/data/a3951-identity.bin");
const A3951_STATE_REPLY: &[u8] = include_bytes!("../../../core/data/a3951-state.bin");
const A3951_LDAC_REPLY: &[u8] = include_bytes!("../../../core/data/a3951-ldac.bin");
/// A3028 and A3029 state bodies from `core/data/a3028-a3029-mode-reference.json`.
/// The reference starts from one legacy example with an A3029 serial prefix and
/// replaces the full serial at body offsets 44–59 with the synthetic
/// model-specific value `3028TEST00000000` or `3029TEST00000000`, then
/// recomputes the checksum. Neither body carries the optional extra fields.
const A3028_STATE_BODY: &[u8] = &[
    0x05, 0x00, 0xfe, 0xfe, 0x3c, 0xb4, 0x8f, 0xa0, 0x8e, 0xb4, 0x74, 0x88, 0x00, 0x00, 0x00, 0x00,
    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x00, 0x00, 0x00, 0x02, 0x00, 0x01, 0x00, 0x30, 0x32, 0x2e, 0x33, 0x30, 0x33, 0x30, 0x32, 0x38,
    0x54, 0x45, 0x53, 0x54, 0x30, 0x30, 0x30, 0x30, 0x30, 0x30, 0x30, 0x30,
];
const A3029_STATE_BODY: &[u8] = &[
    0x05, 0x00, 0xfe, 0xfe, 0x3c, 0xb4, 0x8f, 0xa0, 0x8e, 0xb4, 0x74, 0x88, 0x00, 0x00, 0x00, 0x00,
    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x00, 0x00, 0x00, 0x02, 0x00, 0x01, 0x00, 0x30, 0x32, 0x2e, 0x33, 0x30, 0x33, 0x30, 0x32, 0x39,
    0x54, 0x45, 0x53, 0x54, 0x30, 0x30, 0x30, 0x30, 0x30, 0x30, 0x30, 0x30,
];
/// A3027 and A3030 state frames built from the legacy state-update layout with
/// synthetic `3027TEST00000000` and `3030TEST00000000` serials. No physical
/// capture exists for the pair; see `core/data/README.md`.
const A3027_STATE_REPLY: &[u8] = include_bytes!("../../../core/data/a3027-state.bin");
const A3030_STATE_REPLY: &[u8] = include_bytes!("../../../core/data/a3030-state.bin");
/// The A3031 state frame and its separate `01 05` identity response.
const A3031_STATE_REPLY: &[u8] = include_bytes!("../../../core/data/a3031-state.bin");
const A3031_IDENTITY_REPLY: &[u8] = include_bytes!("../../../core/data/a3031-identity.bin");
/// The documented extra fields appended to the same state body: unknown1, touch
/// control, dual connections, auto power off (enabled, duration index 1) and the
/// ambient and battery alert prompt tones. The matrix lists this block as
/// derived from the known layout, not a separate capture.
const AUTO_POWER_OFF_EXTRA_FIELDS: [u8; 7] = [0x00, 0x00, 0x00, 0x01, 0x01, 0x01, 0x01];
/// A3931 and A3935 state body from `core/data/a3931-a3935-state-reference.json`.
/// The inherited device-faker config carries a synthetic MAC and no serial in
/// its `01 01` state, so both public codes share the body.
const A3931_STATE_BODY: &[u8] = &[
    0x00, 0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78,
    0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x00, 0x00,
];
/// The faker `01 05` identity body with the synthetic A3931 serial.
const A3931_IDENTITY_BODY: &[u8] = &[
    0x30, 0x30, 0x2e, 0x30, 0x30, 0x30, 0x30, 0x2e, 0x30, 0x30, 0x33, 0x39, 0x33, 0x31, 0x54, 0x45,
    0x53, 0x54, 0x30, 0x30, 0x30, 0x30, 0x30, 0x30, 0x30, 0x30,
];
/// The same identity body with the synthetic A3935 serial.
const A3935_IDENTITY_BODY: &[u8] = &[
    0x30, 0x30, 0x2e, 0x30, 0x30, 0x30, 0x30, 0x2e, 0x30, 0x30, 0x33, 0x39, 0x33, 0x35, 0x54, 0x45,
    0x53, 0x54, 0x30, 0x30, 0x30, 0x30, 0x30, 0x30, 0x30, 0x30,
];
/// The A3933 state body from `core/data/a3933-a3939-state-reference.json` with
/// the synthetic A3933 serial.
const A3933_STATE_BODY: &[u8] = &[
    0x00, 0x01, 0x00, 0x00, 0x00, 0x00, 0x30, 0x30, 0x2e, 0x30, 0x30, 0x30, 0x30, 0x2e, 0x30, 0x30,
    0x33, 0x39, 0x33, 0x33, 0x54, 0x45, 0x53, 0x54, 0x30, 0x30, 0x30, 0x30, 0x30, 0x30, 0x30, 0x30,
    0xfe, 0xfe, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78,
    0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x00, 0x00, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78,
    0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x00, 0x00, 0x00, 0x00,
    0x00, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78,
    0x78, 0x78, 0x78, 0x78, 0x78, 0x00, 0x00, 0x01, 0x00, 0x01, 0x00, 0x01, 0x00, 0x01, 0x00, 0x01,
    0x00, 0x01, 0x00, 0x07, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x00, 0x00, 0x00, 0x00,
];
/// The same faker body with the synthetic A3939 serial.
const A3939_STATE_BODY: &[u8] = &[
    0x00, 0x01, 0x00, 0x00, 0x00, 0x00, 0x30, 0x30, 0x2e, 0x30, 0x30, 0x30, 0x30, 0x2e, 0x30, 0x30,
    0x33, 0x39, 0x33, 0x39, 0x54, 0x45, 0x53, 0x54, 0x30, 0x30, 0x30, 0x30, 0x30, 0x30, 0x30, 0x30,
    0xfe, 0xfe, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78,
    0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x00, 0x00, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78,
    0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x00, 0x00, 0x00, 0x00,
    0x00, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78,
    0x78, 0x78, 0x78, 0x78, 0x78, 0x00, 0x00, 0x01, 0x00, 0x01, 0x00, 0x01, 0x00, 0x01, 0x00, 0x01,
    0x00, 0x01, 0x00, 0x07, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x00, 0x00, 0x00, 0x00,
];
const DUAL_CONNECTIONS_READ_COMMAND: [u8; 2] = [0x0b, 0x01];
/// Fixed inbound `0B 01` pages replayed for the A3035/A3040 multipoint list.
/// The records and flags come from the A3035 legacy two-peer list; identifiers
/// are synthetic. See `core/data/README.md`.
const A3035_A3040_PEERS_PAGE_1: &[u8] =
    include_bytes!("../../../core/data/a3035-a3040-peers-page-1.bin");
const A3035_A3040_PEERS_PAGE_2: &[u8] =
    include_bytes!("../../../core/data/a3035-a3040-peers-page-2.bin");
const A3035_A3040_PEERS_AFTER_FORGET: &[u8] =
    include_bytes!("../../../core/data/a3035-a3040-peers-after-forget.bin");
/// The synthetic peer address the virtual forget command removes: peer two of
/// the fixed list.
const A3035_A3040_FORGOTTEN_PEER: [u8; 6] = [0x02, 0x11, 0x22, 0x33, 0x44, 0x66];
const SOUND_MODE_ACK: &[u8] = b"\x09\xff\0\0\x01\x06\x81\x0a\0\x9a";

/// A virtual Soundcore Liberty 4 Pro with per-connection sound-mode state.
pub struct VirtualSoundcoreDevice;

impl VirtualSoundcoreDevice {
    /// Applies writes and answers state requests while withholding the write ACK.
    pub fn without_sound_mode_ack() -> impl TransportProvider {
        WithoutSoundModeAck
    }

    /// Acknowledges sound-mode writes but never applies them.
    ///
    /// The write gets a device acknowledgement, but the state response keeps
    /// reporting the previous sound mode, so the session reports it as
    /// unconfirmed after its confirmation deadline while the link stays up.
    /// Later writes on the same connection apply normally.
    pub fn with_first_sound_mode_mismatch(
        initial: SoundModeSetting,
        reported: SoundModeSetting,
    ) -> impl TransportProvider {
        SoundModeMismatch { initial, reported }
    }

    /// Acknowledges the first sound-mode write but keeps the previous A3954
    /// airplane-update mode in the confirming state response.
    ///
    /// The request's other three control bytes are applied; the mismatch is
    /// specifically the airplane byte, so the read-back still reports the old
    /// selection. Later writes apply normally.
    pub fn with_first_airplane_mode_mismatch(reported_automatic: bool) -> impl TransportProvider {
        AirplaneModeMismatch { reported_automatic }
    }

    /// A virtual A3954 whose measured sound-mode control block starts with
    /// these four explicit bytes (mode, position, airplane, wind bits).
    ///
    /// Writes still apply to the virtual state; tests use this to give the
    /// four-byte write golden nonzero neighbouring fields.
    pub fn with_a3954_sound_mode_controls(controls: [u8; 4]) -> impl TransportProvider {
        let state = initial_state(ModelDriver::A3954);
        state.lock().expect("virtual state lock")[A3954_SOUND_MODE..A3954_SOUND_MODE + 4]
            .copy_from_slice(&controls);
        A3954SoundModeControls { state }
    }

    /// Creates a virtual device that retains its settings across links.
    pub fn with_shared_state() -> SharedVirtualSoundcoreDevice {
        SharedVirtualSoundcoreDevice {
            state: initial_state(ModelDriver::A3954),
        }
    }

    /// Serves the same masked remembered list with only its first peer active.
    pub fn with_one_connected_peer() -> impl TransportProvider {
        OneConnectedPeer
    }
}

/// A virtual Liberty 4 Pro that reports one sound mode and answers the first
/// sound-mode write with an acknowledgement but a different confirmed mode.
///
/// The requested write is not applied: the state response reports `reported`
/// instead, so the session's fresh read-back disagrees with the request while
/// the link stays up. Later sound-mode writes on the same connection apply
/// normally, so a confirmation after the mismatch can be exercised too.
struct SoundModeMismatch {
    initial: SoundModeSetting,
    reported: SoundModeSetting,
}

struct AirplaneModeMismatch {
    reported_automatic: bool,
}

struct A3954SoundModeControls {
    state: Arc<Mutex<Vec<u8>>>,
}

#[async_trait]
impl TransportProvider for A3954SoundModeControls {
    async fn connect(
        &self,
        _target: &ConnectTarget,
    ) -> Result<Box<dyn TransportLink>, TransportError> {
        let model = ModelDriver::A3954;
        let responder = Responder::with_state(
            model,
            ResponderOptions {
                acknowledge_writes: true,
                apply_equalizer: false,
            },
            Arc::clone(&self.state),
        );
        Ok(open_link(Some(responder)).0)
    }
}

#[async_trait]
impl TransportProvider for AirplaneModeMismatch {
    async fn connect(
        &self,
        _target: &ConnectTarget,
    ) -> Result<Box<dyn TransportLink>, TransportError> {
        let model = ModelDriver::A3954;
        let mut responder = Responder::with_state(
            model,
            ResponderOptions {
                acknowledge_writes: true,
                apply_equalizer: false,
            },
            initial_state(model),
        );
        let ResponderKind::Device(device) = &mut responder.inner else {
            unreachable!("the virtual A3954 always has a device responder")
        };
        device.airplane_mode_mismatch = Some(self.reported_automatic);
        Ok(open_link(Some(responder)).0)
    }
}

#[async_trait]
impl TransportProvider for SoundModeMismatch {
    async fn connect(
        &self,
        _target: &ConnectTarget,
    ) -> Result<Box<dyn TransportLink>, TransportError> {
        let model = ModelDriver::A3954;
        let mut responder = Responder::with_state(
            model,
            ResponderOptions {
                acknowledge_writes: true,
                apply_equalizer: false,
            },
            initial_state(model),
        );
        let ResponderKind::Device(device) = &mut responder.inner else {
            unreachable!("the virtual A3954 always has a device responder")
        };
        device.set_sound_mode(self.initial);
        device.sound_mode_mismatch = Some(self.reported);
        Ok(open_link(Some(responder)).0)
    }
}

struct OneConnectedPeer;

#[async_trait]
impl TransportProvider for OneConnectedPeer {
    async fn connect(
        &self,
        _target: &ConnectTarget,
    ) -> Result<Box<dyn TransportLink>, TransportError> {
        let mut responder = Responder::new(true);
        let ResponderKind::Device(device) = &mut responder.inner else {
            unreachable!("the virtual A3954 always has a device responder")
        };
        device.peers[1][1] = 0;
        Ok(open_link(Some(responder)).0)
    }
}

/// A virtual Space One Pro that responds with independently captured state frames.
pub struct VirtualA3062;

impl VirtualA3062 {
    /// Continues to answer state reads while ignoring equalizer writes.
    pub fn without_equalizer_write() -> impl TransportProvider {
        WithoutEqualizerWrite
    }

    /// Serves the captured peer list once, then the same remembered peers in
    /// reverse order.
    ///
    /// The remembered peers keep their identities while the positions move, so
    /// a caller that selected a peer by position and addresses it by identity
    /// still reaches the same peer after the reorder.
    pub fn with_reordered_peers() -> impl TransportProvider {
        A3062PeerListChange(A3062PeerList::Reordered)
    }

    /// Replaces the second remembered peer after the first peer-list read.
    ///
    /// The record at the selected position still exists, but it is a different
    /// remembered device: a caller must report the identity change instead of
    /// acting on the peer that moved into the position.
    pub fn replacing_the_selected_peer() -> impl TransportProvider {
        A3062PeerListChange(A3062PeerList::ReplacedSecond)
    }

    /// Answers the startup peer list and the action pre-read, then never
    /// completes another peer-list read.
    ///
    /// This is the observed hardware confirmation-failure shape: the pre-read
    /// settles the action, the peer frame goes out, and the confirmation read
    /// receives no complete list before the shared deadline.
    pub fn without_peer_list_confirmation() -> impl TransportProvider {
        A3062PeerListChange(A3062PeerList::SilentAfterPreRead)
    }
}

/// Opens a virtual A3062 link with the given responder options.
fn a3062_link(options: ResponderOptions) -> Box<dyn TransportLink> {
    a3062_link_with(options, |_| {})
}

/// Opens a virtual A3062 link and adjusts its peer-list behavior before use.
fn a3062_link_with(
    options: ResponderOptions,
    configure: impl FnOnce(&mut DeviceResponder),
) -> Box<dyn TransportLink> {
    let model = ModelDriver::A3062;
    let mut responder = Responder::with_state(model, options, initial_state(model));
    let ResponderKind::Device(device) = &mut responder.inner else {
        unreachable!("the virtual A3062 always has a device responder")
    };
    configure(device);
    open_link(Some(responder)).0
}

/// A virtual A3062 that serves a scripted peer-list change.
struct A3062PeerListChange(A3062PeerList);

#[async_trait]
impl TransportProvider for A3062PeerListChange {
    async fn connect(
        &self,
        _target: &ConnectTarget,
    ) -> Result<Box<dyn TransportLink>, TransportError> {
        Ok(a3062_link_with(
            ResponderOptions {
                acknowledge_writes: true,
                apply_equalizer: true,
            },
            |device| device.a3062_peer_list = self.0,
        ))
    }
}

#[async_trait]
impl TransportProvider for VirtualA3062 {
    async fn connect(
        &self,
        _target: &ConnectTarget,
    ) -> Result<Box<dyn TransportLink>, TransportError> {
        Ok(a3062_link(ResponderOptions {
            acknowledge_writes: true,
            apply_equalizer: true,
        }))
    }
}

/// A virtual Space One Pro that never applies an equalizer write.
struct WithoutEqualizerWrite;

#[async_trait]
impl TransportProvider for WithoutEqualizerWrite {
    async fn connect(
        &self,
        _target: &ConnectTarget,
    ) -> Result<Box<dyn TransportLink>, TransportError> {
        Ok(a3062_link(ResponderOptions {
            acknowledge_writes: true,
            apply_equalizer: false,
        }))
    }
}

/// A virtual A3116 speaker whose frames carry no checksum.
pub struct VirtualA3116;

impl VirtualA3116 {
    /// Opens a link with a handle for simulating the link loss after power off.
    pub fn connect_with_disconnect(&self) -> (Box<dyn TransportLink>, MockDisconnect) {
        a3116_link(A3116_STATE_REPLY)
    }

    /// Serves firmware 00.99, which does not expose the voice prompt flag.
    pub fn with_old_firmware() -> impl TransportProvider {
        A3116OldFirmware
    }
}

fn a3116_link(state: &[u8]) -> (Box<dyn TransportLink>, MockDisconnect) {
    open_link(Some(Responder::with_state(
        ModelDriver::A3116,
        ResponderOptions {
            acknowledge_writes: true,
            apply_equalizer: true,
        },
        Arc::new(Mutex::new(fixture_body(ModelDriver::A3116, state))),
    )))
}

#[async_trait]
impl TransportProvider for VirtualA3116 {
    async fn connect(
        &self,
        _target: &ConnectTarget,
    ) -> Result<Box<dyn TransportLink>, TransportError> {
        Ok(a3116_link(A3116_STATE_REPLY).0)
    }
}

struct A3116OldFirmware;

#[async_trait]
impl TransportProvider for A3116OldFirmware {
    async fn connect(
        &self,
        _target: &ConnectTarget,
    ) -> Result<Box<dyn TransportLink>, TransportError> {
        Ok(a3116_link(A3116_OLD_FIRMWARE_STATE_REPLY).0)
    }
}

/// A virtual Liberty 4 NC with the measured extended sound-mode fields.
pub struct VirtualA3947;

/// A virtual P40i with the measured extended sound-mode and ear-canal fields.
pub struct VirtualA3955;

/// A virtual P20i with a gaming-mode flag backed by measured responses.
pub struct VirtualA3949;

/// A virtual P31i that answers state reads from the measured family capture.
pub struct VirtualD1202;

/// A virtual R60i NC that answers state reads from the measured family capture.
pub struct VirtualD1202C;

fn d1202_link(model: ModelDriver) -> Box<dyn TransportLink> {
    open_link(Some(Responder::with_state(
        model,
        ResponderOptions {
            acknowledge_writes: true,
            apply_equalizer: true,
        },
        initial_state(model),
    )))
    .0
}

#[async_trait]
impl TransportProvider for VirtualD1202 {
    async fn connect(
        &self,
        _target: &ConnectTarget,
    ) -> Result<Box<dyn TransportLink>, TransportError> {
        Ok(d1202_link(ModelDriver::D1202))
    }
}

#[async_trait]
impl TransportProvider for VirtualD1202C {
    async fn connect(
        &self,
        _target: &ConnectTarget,
    ) -> Result<Box<dyn TransportLink>, TransportError> {
        Ok(d1202_link(ModelDriver::D1202C))
    }
}

/// A virtual Sleep A30 that answers state reads from a captured sleep state.
pub struct VirtualD1301;

/// A virtual Liberty 4 that answers identity and state from the masked capture.
pub struct VirtualA3953;

/// A virtual Liberty 5 that answers identity and state from the masked capture.
pub struct VirtualA3957;

/// A virtual Space A40 that answers state reads from its recorded layout.
pub struct VirtualA3936;

/// A virtual Liberty 3 Pro that answers state reads from its recorded layout.
pub struct VirtualA3952;

/// A virtual Sport X20 that answers state reads from its recorded layout.
pub struct VirtualA3968;

/// A virtual Q20i that answers state reads from the captured reference.
pub struct VirtualA3004;

/// A virtual Q11i that answers state reads from the captured reference.
pub struct VirtualA3005;

/// A virtual Life 2 Neo that answers state reads from the derived reference.
pub struct VirtualA3033;

fn single_battery_link(model: ModelDriver) -> Box<dyn TransportLink> {
    open_link(Some(Responder::with_state(
        model,
        ResponderOptions {
            acknowledge_writes: true,
            apply_equalizer: true,
        },
        initial_state(model),
    )))
    .0
}

#[async_trait]
impl TransportProvider for VirtualA3004 {
    async fn connect(
        &self,
        _target: &ConnectTarget,
    ) -> Result<Box<dyn TransportLink>, TransportError> {
        Ok(single_battery_link(ModelDriver::A3004))
    }
}

#[async_trait]
impl TransportProvider for VirtualA3005 {
    async fn connect(
        &self,
        _target: &ConnectTarget,
    ) -> Result<Box<dyn TransportLink>, TransportError> {
        Ok(single_battery_link(ModelDriver::A3005))
    }
}

#[async_trait]
impl TransportProvider for VirtualA3033 {
    async fn connect(
        &self,
        _target: &ConnectTarget,
    ) -> Result<Box<dyn TransportLink>, TransportError> {
        Ok(single_battery_link(ModelDriver::A3033))
    }
}

/// A virtual C30i that answers state reads from the paired reference.
pub struct VirtualA3330;

/// A virtual AeroClip that answers state reads from the paired reference.
pub struct VirtualA3388;

/// A virtual V20i that answers state reads from the paired reference.
pub struct VirtualA3876;

/// A virtual C50i that answers state reads from the paired reference.
pub struct VirtualD1101;

/// A virtual C30i whose measured TWS connection byte is outside the values the
/// state parser accepts.
pub struct VirtualUnknownTws;

#[async_trait]
impl TransportProvider for VirtualUnknownTws {
    async fn connect(
        &self,
        _target: &ConnectTarget,
    ) -> Result<Box<dyn TransportLink>, TransportError> {
        let model = ModelDriver::A3330;
        let mut state = fixture_body(model, A3330_STATE_REPLY);
        // Body offset 1 is the measured TWS connection flag. The legacy parser
        // accepts only 0 and 1, so this byte is an unknown value, not a
        // confirmed disconnection.
        state[1] = 0x02;
        Ok(model_link_with_state(model, Arc::new(Mutex::new(state))))
    }
}

#[async_trait]
impl TransportProvider for VirtualA3330 {
    async fn connect(
        &self,
        _target: &ConnectTarget,
    ) -> Result<Box<dyn TransportLink>, TransportError> {
        Ok(model_link(ModelDriver::A3330, A3330_STATE_REPLY))
    }
}

#[async_trait]
impl TransportProvider for VirtualA3388 {
    async fn connect(
        &self,
        _target: &ConnectTarget,
    ) -> Result<Box<dyn TransportLink>, TransportError> {
        Ok(model_link(ModelDriver::A3388, A3388_STATE_REPLY))
    }
}

#[async_trait]
impl TransportProvider for VirtualA3876 {
    async fn connect(
        &self,
        _target: &ConnectTarget,
    ) -> Result<Box<dyn TransportLink>, TransportError> {
        Ok(model_link(ModelDriver::A3876, A3876_STATE_REPLY))
    }
}

#[async_trait]
impl TransportProvider for VirtualD1101 {
    async fn connect(
        &self,
        _target: &ConnectTarget,
    ) -> Result<Box<dyn TransportLink>, TransportError> {
        Ok(model_link(ModelDriver::D1101, D1101_STATE_REPLY))
    }
}

#[async_trait]
impl TransportProvider for VirtualD1301 {
    async fn connect(
        &self,
        _target: &ConnectTarget,
    ) -> Result<Box<dyn TransportLink>, TransportError> {
        let model = ModelDriver::D1301;
        Ok(open_link(Some(Responder::with_state(
            model,
            ResponderOptions {
                acknowledge_writes: true,
                apply_equalizer: false,
            },
            initial_state(model),
        )))
        .0)
    }
}

/// A virtual A3028 that answers state reads from the family reference.
pub struct VirtualA3028;

impl VirtualA3028 {
    /// Serves the same state with the documented auto power off extra fields.
    pub fn with_auto_power_off() -> impl TransportProvider {
        FamilyWithAutoPowerOff(ModelDriver::A3028)
    }

    /// Serves the reference state with the given confirmed ambient mode.
    ///
    /// The legacy temporary-ANC workaround for a noise-canceling sub-mode change
    /// only runs when the device reports Normal or Transparency, so the
    /// multi-frame session tests need a state in each starting mode. Only the
    /// documented ambient-mode byte changes; every other state field keeps its
    /// reference value.
    pub fn with_ambient_mode(mode: SoundMode) -> impl TransportProvider {
        AmbientModeVariant {
            model: ModelDriver::A3028,
            mode,
        }
    }
}

/// A virtual A3029 that answers state reads from the family reference.
pub struct VirtualA3029;

impl VirtualA3029 {
    /// Serves the same state with the documented auto power off extra fields.
    pub fn with_auto_power_off() -> impl TransportProvider {
        FamilyWithAutoPowerOff(ModelDriver::A3029)
    }

    /// Serves the reference state with the given confirmed ambient mode.
    pub fn with_ambient_mode(mode: SoundMode) -> impl TransportProvider {
        AmbientModeVariant {
            model: ModelDriver::A3029,
            mode,
        }
    }
}

/// A virtual Liberty 2 Pro (A3909) that answers the separate identity and state
/// reads from the legacy capture.
pub struct VirtualA3909;

/// A virtual Life Dot 2S (A3926) that answers the separate identity and state
/// reads from the derived legacy layout.
pub struct VirtualA3926;

/// A virtual Liberty 2 Pro+ (A3930) that answers the separate identity, LDAC and
/// state reads from the derived legacy layout.
pub struct VirtualA3930;

/// A virtual Liberty Air 2 Pro (A3951) that answers the separate identity, LDAC
/// and state reads from the derived legacy layout.
pub struct VirtualA3951;

fn a3028_family_link(model: ModelDriver) -> Box<dyn TransportLink> {
    a3028_family_link_with_state(model, initial_state(model))
}

fn a3028_family_link_with_state(
    model: ModelDriver,
    state: Arc<Mutex<Vec<u8>>>,
) -> Box<dyn TransportLink> {
    open_link(Some(Responder::with_state(
        model,
        ResponderOptions {
            acknowledge_writes: true,
            apply_equalizer: true,
        },
        state,
    )))
    .0
}

fn separate_identity_link(model: ModelDriver) -> Box<dyn TransportLink> {
    separate_identity_link_with_state(model, initial_state(model))
}

fn separate_identity_link_with_state(
    model: ModelDriver,
    state: Arc<Mutex<Vec<u8>>>,
) -> Box<dyn TransportLink> {
    open_link(Some(Responder::with_state(
        model,
        ResponderOptions {
            acknowledge_writes: true,
            apply_equalizer: true,
        },
        state,
    )))
    .0
}

/// Serves the family state with the reported ambient mode replaced.
///
/// The legacy temporary-ANC workaround for a noise-canceling sub-mode change
/// only runs when the device reports Normal or Transparency, so the multi-frame
/// session tests need a state in each starting mode. Every other state field
/// keeps its reference value.
struct AmbientModeVariant {
    model: ModelDriver,
    mode: SoundMode,
}

#[async_trait]
impl TransportProvider for AmbientModeVariant {
    async fn connect(
        &self,
        _target: &ConnectTarget,
    ) -> Result<Box<dyn TransportLink>, TransportError> {
        let mut body = initial_state(self.model)
            .lock()
            .expect("virtual state lock")
            .clone();
        let sound_mode = match self.model {
            ModelDriver::A3031 => A3031_SOUND_MODE_FIELDS.start,
            _ => A3028_SOUND_MODE_FIELDS.start,
        };
        body[sound_mode] = self.mode.wire();
        let state = Arc::new(Mutex::new(body));
        Ok(if self.model == ModelDriver::A3031 {
            separate_identity_link_with_state(self.model, state)
        } else {
            a3028_family_link_with_state(self.model, state)
        })
    }
}

#[async_trait]
impl TransportProvider for VirtualA3028 {
    async fn connect(
        &self,
        _target: &ConnectTarget,
    ) -> Result<Box<dyn TransportLink>, TransportError> {
        Ok(a3028_family_link(ModelDriver::A3028))
    }
}

#[async_trait]
impl TransportProvider for VirtualA3029 {
    async fn connect(
        &self,
        _target: &ConnectTarget,
    ) -> Result<Box<dyn TransportLink>, TransportError> {
        Ok(a3028_family_link(ModelDriver::A3029))
    }
}

/// A virtual A3027 that answers state reads from the synthetic legacy layout.
pub struct VirtualA3027;

impl VirtualA3027 {
    /// Serves the reference state with the given confirmed ambient mode.
    pub fn with_ambient_mode(mode: SoundMode) -> impl TransportProvider {
        AmbientModeVariant {
            model: ModelDriver::A3027,
            mode,
        }
    }
}

/// A virtual A3030 that answers state reads from the synthetic legacy layout.
pub struct VirtualA3030;

impl VirtualA3030 {
    /// Serves the reference state with the given confirmed ambient mode.
    pub fn with_ambient_mode(mode: SoundMode) -> impl TransportProvider {
        AmbientModeVariant {
            model: ModelDriver::A3030,
            mode,
        }
    }
}

/// A virtual A3031 that answers the separate identity read and its state read.
pub struct VirtualA3031;

impl VirtualA3031 {
    /// Serves the same state with the TWS-connected flag cleared.
    pub fn with_disconnected_tws() -> impl TransportProvider {
        DisconnectedTws
    }

    /// Serves the reference state with the given confirmed ambient mode.
    pub fn with_ambient_mode(mode: SoundMode) -> impl TransportProvider {
        AmbientModeVariant {
            model: ModelDriver::A3031,
            mode,
        }
    }
}

struct DisconnectedTws;

#[async_trait]
impl TransportProvider for DisconnectedTws {
    async fn connect(
        &self,
        _target: &ConnectTarget,
    ) -> Result<Box<dyn TransportLink>, TransportError> {
        let mut body = initial_state(ModelDriver::A3031)
            .lock()
            .expect("virtual state lock")
            .clone();
        body[A3031_TWS_CONNECTED] = 0;
        Ok(a3028_family_link_with_state(
            ModelDriver::A3031,
            Arc::new(Mutex::new(body)),
        ))
    }
}

#[async_trait]
impl TransportProvider for VirtualA3027 {
    async fn connect(
        &self,
        _target: &ConnectTarget,
    ) -> Result<Box<dyn TransportLink>, TransportError> {
        Ok(a3028_family_link(ModelDriver::A3027))
    }
}

#[async_trait]
impl TransportProvider for VirtualA3030 {
    async fn connect(
        &self,
        _target: &ConnectTarget,
    ) -> Result<Box<dyn TransportLink>, TransportError> {
        Ok(a3028_family_link(ModelDriver::A3030))
    }
}

#[async_trait]
impl TransportProvider for VirtualA3031 {
    async fn connect(
        &self,
        _target: &ConnectTarget,
    ) -> Result<Box<dyn TransportLink>, TransportError> {
        Ok(separate_identity_link(ModelDriver::A3031))
    }
}

/// A virtual Space One that answers state reads from the reference fixture.
pub struct VirtualA3035;

/// A virtual Space Q45 that answers state reads from the reference fixture.
pub struct VirtualA3040;

fn single_peer_link(model: ModelDriver) -> Box<dyn TransportLink> {
    open_link(Some(Responder::with_state(
        model,
        ResponderOptions {
            acknowledge_writes: true,
            apply_equalizer: true,
        },
        initial_state(model),
    )))
    .0
}

#[async_trait]
impl TransportProvider for VirtualA3035 {
    async fn connect(
        &self,
        _target: &ConnectTarget,
    ) -> Result<Box<dyn TransportLink>, TransportError> {
        Ok(single_peer_link(ModelDriver::A3035))
    }
}

#[async_trait]
impl TransportProvider for VirtualA3040 {
    async fn connect(
        &self,
        _target: &ConnectTarget,
    ) -> Result<Box<dyn TransportLink>, TransportError> {
        Ok(single_peer_link(ModelDriver::A3040))
    }
}

struct FamilyWithAutoPowerOff(ModelDriver);

#[async_trait]
impl TransportProvider for FamilyWithAutoPowerOff {
    async fn connect(
        &self,
        _target: &ConnectTarget,
    ) -> Result<Box<dyn TransportLink>, TransportError> {
        let mut body = initial_state(self.0)
            .lock()
            .expect("virtual state lock")
            .clone();
        body.extend_from_slice(&AUTO_POWER_OFF_EXTRA_FIELDS);
        Ok(a3028_family_link_with_state(
            self.0,
            Arc::new(Mutex::new(body)),
        ))
    }
}

#[async_trait]
impl TransportProvider for VirtualA3909 {
    async fn connect(
        &self,
        _target: &ConnectTarget,
    ) -> Result<Box<dyn TransportLink>, TransportError> {
        Ok(separate_identity_link(ModelDriver::A3909))
    }
}

#[async_trait]
impl TransportProvider for VirtualA3926 {
    async fn connect(
        &self,
        _target: &ConnectTarget,
    ) -> Result<Box<dyn TransportLink>, TransportError> {
        Ok(separate_identity_link(ModelDriver::A3926))
    }
}

#[async_trait]
impl TransportProvider for VirtualA3930 {
    async fn connect(
        &self,
        _target: &ConnectTarget,
    ) -> Result<Box<dyn TransportLink>, TransportError> {
        Ok(separate_identity_link(ModelDriver::A3930))
    }
}

#[async_trait]
impl TransportProvider for VirtualA3951 {
    async fn connect(
        &self,
        _target: &ConnectTarget,
    ) -> Result<Box<dyn TransportLink>, TransportError> {
        Ok(separate_identity_link(ModelDriver::A3951))
    }
}

/// A virtual Life Dot 2 NC that answers the shared driver's identity and state
/// reads from the faker reference.
pub struct VirtualA3931;

/// A virtual Life A2 NC that answers the shared driver's identity and state
/// reads from the faker reference.
pub struct VirtualA3935;

/// A virtual Life Note 3 that answers the shared driver's state reads from the
/// faker reference.
pub struct VirtualA3933;

/// A virtual Life P3 that answers the shared driver's state reads from the
/// faker reference.
pub struct VirtualA3939;

#[async_trait]
impl TransportProvider for VirtualA3931 {
    async fn connect(
        &self,
        _target: &ConnectTarget,
    ) -> Result<Box<dyn TransportLink>, TransportError> {
        Ok(separate_identity_link(ModelDriver::A3931))
    }
}

#[async_trait]
impl TransportProvider for VirtualA3935 {
    async fn connect(
        &self,
        _target: &ConnectTarget,
    ) -> Result<Box<dyn TransportLink>, TransportError> {
        Ok(separate_identity_link(ModelDriver::A3935))
    }
}

#[async_trait]
impl TransportProvider for VirtualA3933 {
    async fn connect(
        &self,
        _target: &ConnectTarget,
    ) -> Result<Box<dyn TransportLink>, TransportError> {
        Ok(single_battery_link(ModelDriver::A3933))
    }
}

#[async_trait]
impl TransportProvider for VirtualA3939 {
    async fn connect(
        &self,
        _target: &ConnectTarget,
    ) -> Result<Box<dyn TransportLink>, TransportError> {
        Ok(single_battery_link(ModelDriver::A3939))
    }
}

#[async_trait]
impl TransportProvider for VirtualA3947 {
    async fn connect(
        &self,
        _target: &ConnectTarget,
    ) -> Result<Box<dyn TransportLink>, TransportError> {
        Ok(model_link(ModelDriver::A3947, A3947_STATE_REPLY))
    }
}

#[async_trait]
impl TransportProvider for VirtualA3955 {
    async fn connect(
        &self,
        _target: &ConnectTarget,
    ) -> Result<Box<dyn TransportLink>, TransportError> {
        Ok(model_link(ModelDriver::A3955, A3955_STATE_REPLY))
    }
}

#[async_trait]
impl TransportProvider for VirtualA3949 {
    async fn connect(
        &self,
        _target: &ConnectTarget,
    ) -> Result<Box<dyn TransportLink>, TransportError> {
        let model = ModelDriver::A3949;
        Ok(open_link(Some(Responder::with_state(
            model,
            ResponderOptions {
                acknowledge_writes: true,
                apply_equalizer: true,
            },
            initial_state(model),
        )))
        .0)
    }
}

/// A virtual P20i/P25i/R50i that confirms one earbud only: the TWS-connected byte is false (the other side is
/// absent) and the right battery byte is the absent marker, while the left battery stays present.
///
/// The offsets are the measured A3949 state layout (`TWS_STATUS` starts at 0, its connected byte is 1;
/// `BATTERY_RIGHT` is 3). This is a debug/UIA responder, not a normal release device.
pub struct VirtualA3949OneEarbud;

#[async_trait]
impl TransportProvider for VirtualA3949OneEarbud {
    async fn connect(
        &self,
        _target: &ConnectTarget,
    ) -> Result<Box<dyn TransportLink>, TransportError> {
        let model = ModelDriver::A3949;
        let mut state = fixture_body(model, A3949_STATE_REPLY);
        state[1] = 0;
        state[3] = u8::MAX;
        Ok(open_link(Some(Responder::with_state(
            model,
            ResponderOptions {
                acknowledge_writes: true,
                apply_equalizer: true,
            },
            Arc::new(Mutex::new(state)),
        )))
        .0)
    }
}

impl VirtualA3953 {
    /// Enables multipoint for a reversible peer-action scenario.
    pub fn with_multipoint() -> impl TransportProvider {
        let model = ModelDriver::A3953;
        let mut state = fixture_body(model, A3953_STATE_REPLY);
        state[A3953_DUAL_CONNECTIONS] = 1;
        ModelWithState {
            model,
            state: Arc::new(Mutex::new(state)),
        }
    }
}

#[async_trait]
impl TransportProvider for VirtualA3953 {
    async fn connect(
        &self,
        _target: &ConnectTarget,
    ) -> Result<Box<dyn TransportLink>, TransportError> {
        Ok(model_link(ModelDriver::A3953, A3953_STATE_REPLY))
    }
}

#[async_trait]
impl TransportProvider for VirtualA3957 {
    async fn connect(
        &self,
        _target: &ConnectTarget,
    ) -> Result<Box<dyn TransportLink>, TransportError> {
        Ok(model_link(ModelDriver::A3957, A3957_STATE_REPLY))
    }
}

/// A virtual dual-battery device that answers state reads from its fixture and
/// applies the sound-mode, auto power off and gaming-mode writes the session can
/// confirm.
fn dual_link(model: ModelDriver) -> Box<dyn TransportLink> {
    open_link(Some(Responder::with_state(
        model,
        ResponderOptions {
            acknowledge_writes: true,
            apply_equalizer: false,
        },
        initial_state(model),
    )))
    .0
}

#[async_trait]
impl TransportProvider for VirtualA3936 {
    async fn connect(
        &self,
        _target: &ConnectTarget,
    ) -> Result<Box<dyn TransportLink>, TransportError> {
        Ok(dual_link(ModelDriver::A3936))
    }
}

#[async_trait]
impl TransportProvider for VirtualA3952 {
    async fn connect(
        &self,
        _target: &ConnectTarget,
    ) -> Result<Box<dyn TransportLink>, TransportError> {
        Ok(dual_link(ModelDriver::A3952))
    }
}

#[async_trait]
impl TransportProvider for VirtualA3968 {
    async fn connect(
        &self,
        _target: &ConnectTarget,
    ) -> Result<Box<dyn TransportLink>, TransportError> {
        Ok(dual_link(ModelDriver::A3968))
    }
}

/// A virtual Life P2 Mini with the dual-state family layout.
pub struct VirtualA3944;

/// A virtual Life Note 3S with the dual-state family layout and a case battery.
pub struct VirtualA3945;

/// A virtual A20i with the dual-state family layout.
pub struct VirtualA3948;

/// A virtual P30i with the dual-state family layout and gaming mode.
pub struct VirtualA3959;

impl VirtualA3959 {
    /// Serves the captured 01.59 state, which has no gaming-mode flag.
    pub fn with_old_firmware() -> impl TransportProvider {
        let body = fixture_body(ModelDriver::A3959, A3959_GAMING_UNAVAILABLE_STATE_REPLY);
        ModelWithState {
            model: ModelDriver::A3959,
            state: Arc::new(Mutex::new(body)),
        }
    }
}

fn model_link(model: ModelDriver, bytes: &[u8]) -> Box<dyn TransportLink> {
    let state = Arc::new(Mutex::new(fixture_body(model, bytes)));
    model_link_with_state(model, state)
}

fn model_link_with_state(model: ModelDriver, state: Arc<Mutex<Vec<u8>>>) -> Box<dyn TransportLink> {
    open_link(Some(Responder::with_state(
        model,
        ResponderOptions {
            acknowledge_writes: true,
            apply_equalizer: true,
        },
        state,
    )))
    .0
}

struct ModelWithState {
    model: ModelDriver,
    state: Arc<Mutex<Vec<u8>>>,
}

#[async_trait]
impl TransportProvider for ModelWithState {
    async fn connect(
        &self,
        _target: &ConnectTarget,
    ) -> Result<Box<dyn TransportLink>, TransportError> {
        Ok(model_link_with_state(self.model, Arc::clone(&self.state)))
    }
}

#[async_trait]
impl TransportProvider for VirtualA3944 {
    async fn connect(
        &self,
        _target: &ConnectTarget,
    ) -> Result<Box<dyn TransportLink>, TransportError> {
        Ok(model_link(ModelDriver::A3944, A3944_STATE_REPLY))
    }
}

#[async_trait]
impl TransportProvider for VirtualA3945 {
    async fn connect(
        &self,
        _target: &ConnectTarget,
    ) -> Result<Box<dyn TransportLink>, TransportError> {
        Ok(model_link(ModelDriver::A3945, A3945_STATE_REPLY))
    }
}

#[async_trait]
impl TransportProvider for VirtualA3948 {
    async fn connect(
        &self,
        _target: &ConnectTarget,
    ) -> Result<Box<dyn TransportLink>, TransportError> {
        Ok(model_link(ModelDriver::A3948, A3948_STATE_REPLY))
    }
}

#[async_trait]
impl TransportProvider for VirtualA3959 {
    async fn connect(
        &self,
        _target: &ConnectTarget,
    ) -> Result<Box<dyn TransportLink>, TransportError> {
        Ok(model_link(ModelDriver::A3959, A3959_STATE_REPLY))
    }
}

/// A virtual device whose state is shared by successive connections.
pub struct SharedVirtualSoundcoreDevice {
    state: Arc<Mutex<Vec<u8>>>,
}

impl SharedVirtualSoundcoreDevice {
    /// Opens a link with fault injection and no sound-mode ACK.
    pub fn connect_with_fault_injection(&self) -> (Box<dyn TransportLink>, MockDisconnect) {
        open_link(Some(Responder::with_state(
            ModelDriver::A3954,
            ResponderOptions {
                acknowledge_writes: false,
                apply_equalizer: false,
            },
            Arc::clone(&self.state),
        )))
    }
}

/// How the virtual responder treats device writes.
#[derive(Clone, Copy)]
struct ResponderOptions {
    /// Whether a successful write is answered with an empty ACK.
    acknowledge_writes: bool,
    /// Whether an equalizer write changes the virtual device's curve.
    apply_equalizer: bool,
}

pub struct Responder {
    inner: ResponderKind,
}

enum ResponderKind {
    Device(DeviceResponder),
    ReadOnly(ReadOnlyResponder),
}

impl Responder {
    pub(super) fn service_uuid(&self) -> Option<[u8; 16]> {
        match &self.inner {
            ResponderKind::Device(device) => device.model.service_id(),
            ResponderKind::ReadOnly(_) => None,
        }
    }

    pub fn new(acknowledge_writes: bool) -> Self {
        Self {
            inner: ResponderKind::Device(DeviceResponder::new(acknowledge_writes)),
        }
    }

    fn with_state(
        model: ModelDriver,
        options: ResponderOptions,
        state: Arc<Mutex<Vec<u8>>>,
    ) -> Self {
        Self {
            inner: ResponderKind::Device(DeviceResponder::with_state(model, options, state)),
        }
    }

    fn read_only(identity: Bytes, state: Vec<u8>) -> Self {
        Self {
            inner: ResponderKind::ReadOnly(ReadOnlyResponder::new(identity, state)),
        }
    }

    pub fn reply(&mut self, chunk: &[u8]) -> Option<Bytes> {
        match &mut self.inner {
            ResponderKind::Device(responder) => responder.reply(chunk),
            ResponderKind::ReadOnly(responder) => responder.reply(chunk),
        }
    }
}

/// How the virtual A3062 serves its remembered peer list after the first read.
#[derive(Clone, Copy, Default)]
enum A3062PeerList {
    /// The captured two-record list with its live connection flags.
    #[default]
    Captured,
    /// The same remembered peers in reverse order.
    Reordered,
    /// The second remembered peer replaced by the documented third placeholder.
    ReplacedSecond,
    /// Only the startup read and the action pre-read are answered.
    SilentAfterPreRead,
}

struct DeviceResponder {
    model: ModelDriver,
    decoder: FrameDecoder,
    state: Arc<Mutex<Vec<u8>>>,
    /// Remembered peer records in device order, each one a complete record
    /// body. The virtual A3954 serves them as `0B 01` pages and removes one on
    /// `0B 83`.
    peers: Vec<Vec<u8>>,
    ldac: bool,
    options: ResponderOptions,
    /// When set, the next sound-mode write is acknowledged but the state
    /// response reports this sound mode instead of the requested one.
    ///
    /// The session confirms writes from the state response, so a device that
    /// acknowledges but does not apply one produces a confirmed mismatch with
    /// the link still up. Later writes apply normally.
    sound_mode_mismatch: Option<SoundModeSetting>,
    /// When set, the next A3954 sound-mode write is acknowledged but the state
    /// response reports this old airplane-update value instead of the
    /// requested byte. The other three control bytes still apply.
    airplane_mode_mismatch: Option<bool>,
    /// The A3116 voice prompt flag, which is read by its own command.
    voice_prompt: bool,
    /// Whether the fixed multipoint list already lost its second peer.
    peers_forgotten: bool,
    /// The connection flags the virtual A3062 reports for its two remembered
    /// peers; the connect and disconnect actions change them and the next
    /// `0B 01` read reports the new state. The captured list starts with its
    /// first peer connected and its second remembered only.
    a3062_peer_connected: [bool; 2],
    /// The captured A3062 list position a forget removed, if any. The next
    /// list reads keep only the remaining record and still report its live
    /// connection flag, so a later disconnect of the remaining peer reads
    /// back its own state instead of a fixed capture.
    a3062_forgotten: Option<usize>,
    /// How the A3062 serves its remembered list after the first read.
    a3062_peer_list: A3062PeerList,
    /// How many `0B 01` reads the virtual A3062 received on this link.
    a3062_list_reads: u32,

    /// The D1301 targeted values that are not part of the `01 01` state.
    d1301_aux: Option<D1301Aux>,
}

/// Published auto-stop timer and alarm list bodies for the virtual device.
struct D1301Aux {
    timer: Vec<u8>,
    alarms: Vec<u8>,
}

impl D1301Aux {
    fn published() -> Self {
        Self {
            timer: fixture_frame_body(D1301_AUTO_STOP_TIMER_REPLY, d1301::AUTO_STOP_TIMER_COMMAND),
            alarms: fixture_frame_body(D1301_ALARMS_FILLED_REPLY, d1301::ALARMS_COMMAND),
        }
    }
}

/// The side/button-id order and state range of one per-button family layout.
type ButtonEntryLayout = (&'static [(u8, u8); 6], std::ops::Range<usize>);

impl DeviceResponder {
    fn new(acknowledge_writes: bool) -> Self {
        let model = ModelDriver::A3954;
        Self::with_state(
            model,
            ResponderOptions {
                acknowledge_writes,
                apply_equalizer: false,
            },
            initial_state(model),
        )
    }

    fn with_state(
        model: ModelDriver,
        options: ResponderOptions,
        state: Arc<Mutex<Vec<u8>>>,
    ) -> Self {
        let d1301_aux = (model == ModelDriver::D1301).then(D1301Aux::published);
        // The D1202 family starts with its own synthetic remembered peers; the
        // other models reuse the A3954 pages unless their arm builds its own.
        // The Liberty 4/5 scenario reserves one active-source slot for its
        // explicit peer connection, so its synthetic list starts with one peer.
        let mut peers = if matches!(
            model,
            ModelDriver::A3330
                | ModelDriver::A3388
                | ModelDriver::A3876
                | ModelDriver::D1101
                | ModelDriver::D1202
                | ModelDriver::D1202C
        ) {
            d1202_peers()
        } else {
            initial_peers()
        };
        if matches!(model, ModelDriver::A3953 | ModelDriver::A3957) {
            peers[1][1] = 0;
        }
        Self {
            model,
            decoder: FrameDecoder::new(model.framing()),
            state,
            peers,
            ldac: initial_ldac(model),
            options,
            sound_mode_mismatch: None,
            airplane_mode_mismatch: None,
            voice_prompt: true,
            peers_forgotten: false,
            a3062_peer_connected: [true, false],
            a3062_forgotten: None,
            a3062_peer_list: A3062PeerList::Captured,
            a3062_list_reads: 0,

            d1301_aux,
        }
    }

    fn reply(&mut self, chunk: &[u8]) -> Option<Bytes> {
        self.decoder.push(chunk);
        let mut replies = BytesMut::new();
        let checksum_kind = self.model.framing();
        loop {
            let frame = match self.decoder.next_frame() {
                Ok(Some(frame)) => frame,
                Ok(None) => break,
                Err(_) => continue,
            };
            if frame.direction != Direction::Outbound {
                continue;
            }
            if frame.command == IDENTITY_COMMAND && frame.body.is_empty() {
                if let Some(identity) = identity_reply(self.model) {
                    replies.extend_from_slice(identity);
                } else if let Some(body) = identity_body(self.model)
                    && let Ok(identity) =
                        encode_frame_with(checksum_kind, Direction::Inbound, IDENTITY_COMMAND, body)
                {
                    replies.extend_from_slice(&identity);
                } else if paired_layout(self.model).is_some() {
                    // A paired model's identity carries the synthetic serial and
                    // firmware the state fixture reports.
                    let state = self.state.lock().expect("virtual state lock");
                    if let Some(body) = paired_identity_body(&state)
                        && let Ok(identity) = encode_frame_with(
                            checksum_kind,
                            Direction::Inbound,
                            IDENTITY_COMMAND,
                            &body,
                        )
                    {
                        replies.extend_from_slice(&identity);
                    }
                }
            } else if frame.command == self.model.state_command() && frame.body.is_empty() {
                let state = self.state.lock().expect("virtual state lock");
                if let Ok(state) =
                    encode_frame_with(checksum_kind, Direction::Inbound, frame.command, &state)
                {
                    replies.extend_from_slice(&state);
                }
            } else if frame.command == LDAC_STATE_COMMAND
                && self.model.reads_ldac_state()
                && frame.body.is_empty()
            {
                if let Ok(ldac) =
                    encode_frame(Direction::Inbound, frame.command, &[u8::from(self.ldac)])
                {
                    replies.extend_from_slice(&ldac);
                }
            } else if ldac_offset(self.model).is_some()
                && frame.command == LDAC_STATE_COMMAND
                && frame.body.is_empty()
            {
                let state = self.state.lock().expect("virtual state lock");
                let body = ldac_offset(self.model).map_or(0, |offset| state[offset]);
                if let Ok(reply) = encode_frame(Direction::Inbound, frame.command, &[body]) {
                    replies.extend_from_slice(&reply);
                }
            } else if frame.command == DUAL_CONNECTIONS_READ_COMMAND && frame.body.is_empty() {
                if matches!(
                    self.model,
                    ModelDriver::A3953
                        | ModelDriver::A3954
                        | ModelDriver::A3955
                        | ModelDriver::A3957
                        | ModelDriver::A3959
                        | ModelDriver::A3936
                        | ModelDriver::A3968
                        | ModelDriver::D1202
                        | ModelDriver::D1202C
                ) || (self.model.has_paired_layout() && self.dual_connections_enabled())
                {
                    // The confirmed state enables multipoint, so serve the fixed
                    // masked pages. The first request of a connection always
                    // starts from the remembered list.
                    for page in self.peer_pages() {
                        if let Ok(frame) = encode_frame(Direction::Inbound, frame.command, &page) {
                            replies.extend_from_slice(&frame);
                        }
                    }
                } else if matches!(self.model, ModelDriver::A3035 | ModelDriver::A3040) {
                    if self.peers_forgotten {
                        replies.extend_from_slice(A3035_A3040_PEERS_AFTER_FORGET);
                    } else {
                        replies.extend_from_slice(A3035_A3040_PEERS_PAGE_1);
                        replies.extend_from_slice(A3035_A3040_PEERS_PAGE_2);
                    }
                } else if self.model == ModelDriver::A3005 {
                    // Replay the fixed pages from `core/data` so the published
                    // list is the same masked fixture the session tests use.
                    for page in A3005_PEER_PAGES {
                        replies.extend_from_slice(page);
                    }
                } else if self.model == ModelDriver::A3062 {
                    // The measured state enables multipoint, so serve the masked
                    // capture; a confirmed disable leaves no readable list. The
                    // capture's flag bytes carry the connection state the
                    // connect and disconnect actions changed. After a forget
                    // the list keeps only the remaining record, still with
                    // its live flag. A scripted peer-list change can reorder or
                    // replace the records, and one scenario stops answering
                    // after the action pre-read: the confirmation read then
                    // receives no complete list, the observed hardware shape.
                    self.a3062_list_reads = self.a3062_list_reads.saturating_add(1);
                    if self.dual_connections_enabled() {
                        if let Some(forgotten) = self.a3062_forgotten {
                            if let Ok(frame) = self.a3062_peers_after_forget_reply(forgotten) {
                                replies.extend_from_slice(&frame);
                            }
                        } else if let Some(Ok(list)) = self.a3062_peers_reply() {
                            replies.extend_from_slice(&list);
                        }
                    } else if let Ok(empty) =
                        encode_frame(Direction::Inbound, frame.command, &[1, 1])
                    {
                        replies.extend_from_slice(&empty);
                    }
                } else if matches!(self.model, ModelDriver::A3936 | ModelDriver::A3968) {
                    // The captured states enable multipoint, but no peer-list
                    // capture exists for these models: the virtual device
                    // remembers no peers and serves one empty page.
                    if let Ok(empty) = encode_frame(Direction::Inbound, frame.command, &[1, 1]) {
                        replies.extend_from_slice(&empty);
                    }
                }
            } else if self.model == ModelDriver::A3062
                && frame.command == DUAL_CONNECTIONS_FORGET_COMMAND
                && frame.body.len() == 6
            {
                // The captured list loses the addressed record; the response
                // is only the acknowledgement and the next list read is the
                // confirmation. The remaining record keeps its live flag.
                let body = fixture_frame_body(A3062_PEERS_REPLY, DUAL_CONNECTIONS_READ_COMMAND);
                for slot in 0..2 {
                    let start = 4 + 40 * slot;
                    if frame.body.as_ref() == &body[start..start + 6] {
                        self.a3062_forgotten = Some(slot);
                    }
                }
                if let Ok(ack) =
                    encode_frame(Direction::Inbound, DUAL_CONNECTIONS_FORGET_COMMAND, &[])
                {
                    replies.extend_from_slice(&ack);
                }
            } else if self.model == ModelDriver::A3062
                && (frame.command == DUAL_CONNECTIONS_CONNECT_COMMAND
                    || frame.command == DUAL_CONNECTIONS_DISCONNECT_COMMAND)
                && frame.body.len() == 6
            {
                // The action has no response of its own; the addressed
                // remembered peer reports the requested connection state on
                // the next list read. The addresses sit in the masked capture
                // at the documented record offsets.
                let body = fixture_frame_body(A3062_PEERS_REPLY, DUAL_CONNECTIONS_READ_COMMAND);
                for slot in 0..2 {
                    let start = 4 + 40 * slot;
                    if frame.body.as_ref() == &body[start..start + 6] {
                        self.a3062_peer_connected[slot] =
                            frame.command == DUAL_CONNECTIONS_CONNECT_COMMAND;
                    }
                }
            } else if matches!(self.model, ModelDriver::D1202 | ModelDriver::D1202C)
                && frame.command == BUTTON_CONFIGURATION_COMMAND
                && self.d1202_button_applied(&frame.body)
                && self.options.acknowledge_writes
                && let Ok(ack) = encode_frame(Direction::Inbound, BUTTON_CONFIGURATION_COMMAND, &[])
            {
                replies.extend_from_slice(&ack);
            } else if (matches!(
                self.model,
                ModelDriver::A3953
                    | ModelDriver::A3954
                    | ModelDriver::A3955
                    | ModelDriver::A3957
                    | ModelDriver::A3959
                    | ModelDriver::D1202
                    | ModelDriver::D1202C
            ) || self.model.has_paired_layout())
                && (frame.command == DUAL_CONNECTIONS_CONNECT_COMMAND
                    || frame.command == DUAL_CONNECTIONS_DISCONNECT_COMMAND)
                && frame.body.len() == 6
            {
                // The legacy write has no response of its own. Change only the
                // addressed record; the next repaginated list is confirmation.
                if let Some(record) = self
                    .peers
                    .iter_mut()
                    .find(|record| record.get(2..8) == Some(frame.body.as_ref()))
                {
                    record[1] = u8::from(frame.command == DUAL_CONNECTIONS_CONNECT_COMMAND);
                }
            } else if (matches!(
                self.model,
                ModelDriver::A3953
                    | ModelDriver::A3954
                    | ModelDriver::A3955
                    | ModelDriver::A3957
                    | ModelDriver::A3959
                    | ModelDriver::D1202
                    | ModelDriver::D1202C
            ) || self.model.has_paired_layout())
                && frame.command == DUAL_CONNECTIONS_FORGET_COMMAND
                && frame.body.len() == 6
            {
                // A forget removes the addressed record; the response is only
                // the command acknowledgement, as the legacy driver expects.
                self.forget_peer(&frame.body);
                if self.options.acknowledge_writes
                    && let Ok(ack) = encode_frame(Direction::Inbound, frame.command, &[])
                {
                    replies.extend_from_slice(&ack);
                }
            } else if matches!(self.model, ModelDriver::A3035 | ModelDriver::A3040)
                && frame.command == DUAL_CONNECTIONS_FORGET_COMMAND
                && frame.body.as_ref() == A3035_A3040_FORGOTTEN_PEER
                && !self.peers_forgotten
            {
                // The fixed list shrinks to its remaining peer. The command's
                // own response is only an acknowledgement; the next list read
                // is the independent confirmation.
                self.peers_forgotten = true;
                if let Ok(ack) =
                    encode_frame(Direction::Inbound, DUAL_CONNECTIONS_FORGET_COMMAND, &[])
                {
                    replies.extend_from_slice(&ack);
                }
            } else if frame.command == SOUND_MODE_COMMAND
                && self.apply_sound_mode(&frame.body)
                && self.options.acknowledge_writes
            {
                replies.extend_from_slice(SOUND_MODE_ACK);
            } else if matches!(
                self.model,
                ModelDriver::A3035
                    | ModelDriver::A3040
                    | ModelDriver::A3062
                    | ModelDriver::A3953
                    | ModelDriver::A3957
            ) && frame.command == EQUALIZER_COMMAND
                && self.options.acknowledge_writes
                && self.equalizer_applied(&frame.body)
                && let Ok(ack) = encode_frame(Direction::Inbound, EQUALIZER_COMMAND, &[])
            {
                replies.extend_from_slice(&ack);
            } else if matches!(
                self.model,
                ModelDriver::A3027
                    | ModelDriver::A3030
                    | ModelDriver::A3028
                    | ModelDriver::A3029
                    | ModelDriver::A3909
            ) && frame.command == A3028_EQUALIZER_COMMAND
                && self.options.acknowledge_writes
                && self.equalizer_applied(&frame.body)
                && let Ok(ack) = encode_frame(Direction::Inbound, A3028_EQUALIZER_COMMAND, &[])
            {
                replies.extend_from_slice(&ack);
            } else if self.model == ModelDriver::A3031
                && frame.command == A3028_EQUALIZER_COMMAND
                && self.options.acknowledge_writes
                && self.equalizer_applied(&frame.body)
                && let Ok(ack) = encode_frame(Direction::Inbound, A3028_EQUALIZER_COMMAND, &[])
            {
                replies.extend_from_slice(&ack);
            } else if matches!(self.model, ModelDriver::A3931 | ModelDriver::A3935)
                && frame.command == A3931_EQUALIZER_COMMAND
                && self.options.acknowledge_writes
                && self.equalizer_applied(&frame.body)
                && let Ok(ack) = encode_frame(Direction::Inbound, A3931_EQUALIZER_COMMAND, &[])
            {
                replies.extend_from_slice(&ack);
            } else if matches!(self.model, ModelDriver::A3933 | ModelDriver::A3939)
                && frame.command == A3933_EQUALIZER_COMMAND
                && self.options.acknowledge_writes
                && self.equalizer_applied(&frame.body)
                && let Ok(ack) = encode_frame(Direction::Inbound, A3933_EQUALIZER_COMMAND, &[])
            {
                replies.extend_from_slice(&ack);
            } else if matches!(
                self.model,
                ModelDriver::A3926 | ModelDriver::A3930 | ModelDriver::A3951
            ) && (frame.command == EQUALIZER_COMMAND
                || frame.command == openscl4_models::EQUALIZER_WITHOUT_HEAR_ID_COMMAND)
                && self.options.acknowledge_writes
                && self.equalizer_applied(&frame.body)
                && let Ok(ack) = encode_frame(Direction::Inbound, frame.command, &[])
            {
                replies.extend_from_slice(&ack);
            } else if self.model == ModelDriver::A3033
                && frame.command == A3028_EQUALIZER_COMMAND
                && self.options.acknowledge_writes
                && self.equalizer_applied(&frame.body)
                && let Ok(ack) = encode_frame(Direction::Inbound, A3028_EQUALIZER_COMMAND, &[])
            {
                replies.extend_from_slice(&ack);
            } else if matches!(self.model, ModelDriver::A3004 | ModelDriver::A3005)
                && frame.command == EQUALIZER_WITH_DRC_COMMAND
                && self.options.acknowledge_writes
                && self.equalizer_applied(&frame.body)
                && let Ok(ack) = encode_frame(Direction::Inbound, EQUALIZER_WITH_DRC_COMMAND, &[])
            {
                replies.extend_from_slice(&ack);
            } else if self.model == ModelDriver::A3949
                && frame.command == A3949_EQUALIZER_COMMAND
                && self.options.acknowledge_writes
                && self.equalizer_applied(&frame.body)
                && let Ok(ack) = encode_frame(Direction::Inbound, A3949_EQUALIZER_COMMAND, &[])
            {
                replies.extend_from_slice(&ack);
            } else if self.model == ModelDriver::A3949
                && frame.command == A3949_TOUCH_TONE_COMMAND
                && self.apply_touch_tone(&frame.body)
                && self.options.acknowledge_writes
                && let Ok(ack) = encode_frame(Direction::Inbound, A3949_TOUCH_TONE_COMMAND, &[])
            {
                replies.extend_from_slice(&ack);
            } else if self.model == ModelDriver::A3949
                && frame.command == A3949_BUTTON_COMMAND
                && self.apply_button_action(&frame.body)
                && self.options.acknowledge_writes
                && let Ok(ack) = encode_frame(Direction::Inbound, A3949_BUTTON_COMMAND, &[])
            {
                replies.extend_from_slice(&ack);
            } else if self.model == ModelDriver::A3949
                && frame.command == A3949_RESET_BUTTONS_COMMAND
                && frame.body.is_empty()
                && self.options.acknowledge_writes
                && let Ok(ack) = encode_frame(Direction::Inbound, A3949_RESET_BUTTONS_COMMAND, &[])
            {
                // The reset result has no measured post-action state; the
                // acknowledgement is the documented confirmation.
                replies.extend_from_slice(&ack);
            } else if self.model.capabilities().gaming_mode_write
                && frame.command == self.model.gaming_mode_command()
                && self.apply_gaming_mode(&frame.body)
                && self.options.acknowledge_writes
                && let Ok(ack) =
                    encode_frame(Direction::Inbound, self.model.gaming_mode_command(), &[])
            {
                replies.extend_from_slice(&ack);
            } else if self.model == ModelDriver::A3954
                && matches!(
                    frame.command,
                    LDAC_COMMAND | A3062_LOW_BATTERY_PROMPT_COMMAND
                )
                && self.a3954_write_applied(frame.command, &frame.body)
            {
                // Both measured writes are fire-and-forget. The next state read
                // confirms the new flag; no command acknowledgement is sent.
            } else if self.model == ModelDriver::A3954
                && self.a3954_write_applied(frame.command, &frame.body)
                && self.options.acknowledge_writes
                && let Ok(ack) = encode_frame(Direction::Inbound, frame.command, &[])
            {
                replies.extend_from_slice(&ack);
            } else if self.model == ModelDriver::A3953
                && frame.command == SPATIAL_AUDIO_COMMAND
                && self.spatial_audio_applied(&frame.body)
                && self.options.acknowledge_writes
                && let Ok(ack) = encode_frame(Direction::Inbound, SPATIAL_AUDIO_COMMAND, &[])
            {
                replies.extend_from_slice(&ack);
            } else if self.model == ModelDriver::A3953
                && frame.command == PRESS_SENSITIVITY_COMMAND
                && self.press_sensitivity_applied(&frame.body)
                && self.options.acknowledge_writes
                && let Ok(ack) = encode_frame(Direction::Inbound, PRESS_SENSITIVITY_COMMAND, &[])
            {
                replies.extend_from_slice(&ack);
            } else if matches!(self.model, ModelDriver::A3953 | ModelDriver::A3957)
                && self.liberty_write_applied(frame.command, &frame.body)
            {
                // These shared writes are fire-and-forget. A targeted LDAC read
                // or a fresh state response is the operation's confirmation.
            } else if matches!(self.model, ModelDriver::A3947 | ModelDriver::A3955)
                && (frame.command == LIMIT_HIGH_VOLUME_COMMAND
                    || frame.command == LIMIT_HIGH_VOLUME_REFRESH_RATE_COMMAND)
                && self.liberty_flag_write_applied(frame.command, &frame.body)
                && self.options.acknowledge_writes
                && let Ok(ack) = encode_frame(Direction::Inbound, frame.command, &[])
            {
                replies.extend_from_slice(&ack);
            } else if matches!(
                self.model,
                ModelDriver::A3947 | ModelDriver::A3955 | ModelDriver::A3959
            ) && self.liberty_flag_write_applied(frame.command, &frame.body)
            {
                // The legacy flag modules are fire-and-forget; the next state
                // read is the confirmation.
            } else if self.model == ModelDriver::A3955
                && frame.command == IMMERSIVE_EXPERIENCE_COMMAND
                && self.immersive_experience_applied(&frame.body)
                && self.options.acknowledge_writes
                && let Ok(ack) = encode_frame(Direction::Inbound, IMMERSIVE_EXPERIENCE_COMMAND, &[])
            {
                replies.extend_from_slice(&ack);
            } else if self.model == ModelDriver::A3955
                && frame.command == ANC_PERSONALIZED_TO_EAR_CANAL_COMMAND
                && let [enabled @ 0..=1] = frame.body.as_ref()
                && self.options.acknowledge_writes
                && let Ok(ack) = encode_frame(
                    Direction::Inbound,
                    ANC_PERSONALIZED_TO_EAR_CANAL_COMMAND,
                    &[],
                )
            {
                let mut state = self.state.lock().expect("virtual state lock");
                state[A3955_ANC_PERSONALIZED_TO_EAR_CANAL] = *enabled;
                replies.extend_from_slice(&ack);
            } else if matches!(self.model, ModelDriver::A3947 | ModelDriver::A3955)
                && frame.command == EQUALIZER_COMMAND
                && self.options.acknowledge_writes
                && self.equalizer_applied(&frame.body)
                && let Ok(ack) = encode_frame(Direction::Inbound, EQUALIZER_COMMAND, &[])
            {
                replies.extend_from_slice(&ack);
            } else if matches!(
                self.model,
                ModelDriver::A3005
                    | ModelDriver::A3028
                    | ModelDriver::A3029
                    | ModelDriver::A3035
                    | ModelDriver::A3040
                    | ModelDriver::A3062
                    | ModelDriver::A3931
                    | ModelDriver::A3935
                    | ModelDriver::A3031
                    | ModelDriver::A3936
                    | ModelDriver::A3952
                    | ModelDriver::A3959
                    | ModelDriver::A3968
                    | ModelDriver::A3947
                    | ModelDriver::A3955
                    | ModelDriver::D1202
                    | ModelDriver::D1202C
            ) && frame.command == AUTO_POWER_OFF_COMMAND
                && self.auto_power_off_applied(&frame.body)
                && self.options.acknowledge_writes
                && let Ok(ack) = encode_frame(Direction::Inbound, AUTO_POWER_OFF_COMMAND, &[])
            {
                replies.extend_from_slice(&ack);
            } else if self.model == ModelDriver::A3116
                && frame.command == A3116_VOLUME_COMMAND
                && self.a3116_volume_applied(&frame.body)
                && self.options.acknowledge_writes
                && let Ok(ack) =
                    encode_frame_with(checksum_kind, Direction::Inbound, A3116_VOLUME_COMMAND, &[])
            {
                replies.extend_from_slice(&ack);
            } else if self.model == ModelDriver::A3116
                && frame.command == A3116_EQUALIZER_PRESET_COMMAND
                && self.a3116_equalizer_preset_applied(&frame.body)
                && self.options.acknowledge_writes
                && let Ok(ack) = encode_frame_with(
                    checksum_kind,
                    Direction::Inbound,
                    A3116_EQUALIZER_PRESET_COMMAND,
                    &[],
                )
            {
                replies.extend_from_slice(&ack);
            } else if self.model == ModelDriver::A3116
                && frame.command == A3116_EQUALIZER_BANDS_COMMAND
                && self.a3116_equalizer_bands_applied(&frame.body)
                && self.options.acknowledge_writes
                && let Ok(ack) = encode_frame_with(
                    checksum_kind,
                    Direction::Inbound,
                    A3116_EQUALIZER_BANDS_COMMAND,
                    &[],
                )
            {
                replies.extend_from_slice(&ack);
            } else if self.model == ModelDriver::A3116
                && frame.command == A3116_AUTO_POWER_OFF_COMMAND
                && self.a3116_auto_power_off_applied(&frame.body)
                && self.options.acknowledge_writes
                && let Ok(ack) = encode_frame_with(
                    checksum_kind,
                    Direction::Inbound,
                    A3116_AUTO_POWER_OFF_COMMAND,
                    &[],
                )
            {
                replies.extend_from_slice(&ack);
            } else if self.model == ModelDriver::A3116
                && frame.command == A3116_VOICE_PROMPT_READ_COMMAND
                && frame.body.is_empty()
                && let Ok(reply) = encode_frame_with(
                    checksum_kind,
                    Direction::Inbound,
                    A3116_VOICE_PROMPT_READ_COMMAND,
                    &[u8::from(self.voice_prompt)],
                )
            {
                replies.extend_from_slice(&reply);
            } else if self.model == ModelDriver::A3116
                && frame.command == A3116_VOICE_PROMPT_COMMAND
                && self.a3116_voice_prompt_applied(&frame.body)
                && self.options.acknowledge_writes
                && let Ok(ack) = encode_frame_with(
                    checksum_kind,
                    Direction::Inbound,
                    A3116_VOICE_PROMPT_COMMAND,
                    &[],
                )
            {
                replies.extend_from_slice(&ack);
            } else if self.model == ModelDriver::A3116
                && frame.command == A3116_POWER_OFF_COMMAND
                && frame.body.is_empty()
                && self.options.acknowledge_writes
                && let Ok(ack) = encode_frame_with(
                    checksum_kind,
                    Direction::Inbound,
                    A3116_POWER_OFF_COMMAND,
                    &[],
                )
            {
                replies.extend_from_slice(&ack);
            } else if matches!(
                self.model,
                ModelDriver::A3035 | ModelDriver::A3040 | ModelDriver::A3062
            ) && frame.command == BUTTON_CONFIGURATION_COMMAND
                && self.apply_button_configuration(&frame.body)
                && self.options.acknowledge_writes
                && let Ok(ack) = encode_frame(Direction::Inbound, BUTTON_CONFIGURATION_COMMAND, &[])
            {
                replies.extend_from_slice(&ack);
            } else if matches!(
                self.model,
                ModelDriver::A3926
                    | ModelDriver::A3945
                    | ModelDriver::A3930
                    | ModelDriver::A3931
                    | ModelDriver::A3933
                    | ModelDriver::A3935
                    | ModelDriver::A3939
                    | ModelDriver::A3951
            ) && frame.command == BUTTON_CONFIGURATION_COMMAND
                && self.apply_button_action(&frame.body)
                && self.options.acknowledge_writes
                && let Ok(ack) = encode_frame(Direction::Inbound, BUTTON_CONFIGURATION_COMMAND, &[])
            {
                replies.extend_from_slice(&ack);
            } else if matches!(
                self.model,
                ModelDriver::A3926
                    | ModelDriver::A3945
                    | ModelDriver::A3930
                    | ModelDriver::A3931
                    | ModelDriver::A3933
                    | ModelDriver::A3935
                    | ModelDriver::A3939
                    | ModelDriver::A3951
            ) && frame.command == BUTTON_ENABLED_COMMAND
                && self.apply_button_enabled(&frame.body)
                && self.options.acknowledge_writes
                && let Ok(ack) = encode_frame(Direction::Inbound, BUTTON_ENABLED_COMMAND, &[])
            {
                // The `04 83` frame enables or disables one button; the next
                // state read confirms both halves of the two-frame sequence.
                replies.extend_from_slice(&ack);
            } else if matches!(
                self.model,
                ModelDriver::A3035 | ModelDriver::A3040 | ModelDriver::A3062
            ) && frame.command == SOUND_MODE_CYCLE_COMMAND
                && self.apply_sound_mode_cycle(&frame.body)
                && self.options.acknowledge_writes
                && let Ok(ack) = encode_frame(Direction::Inbound, SOUND_MODE_CYCLE_COMMAND, &[])
            {
                replies.extend_from_slice(&ack);
            } else if matches!(
                self.model,
                ModelDriver::A3035 | ModelDriver::A3040 | ModelDriver::A3062
            ) && frame.command == LIMIT_HIGH_VOLUME_COMMAND
                && self.apply_limit_high_volume(&frame.body)
                && self.options.acknowledge_writes
                && let Ok(ack) = encode_frame(Direction::Inbound, LIMIT_HIGH_VOLUME_COMMAND, &[])
            {
                replies.extend_from_slice(&ack);
            } else if matches!(
                self.model,
                ModelDriver::A3035 | ModelDriver::A3040 | ModelDriver::A3062
            ) && frame.command == LIMIT_HIGH_VOLUME_REFRESH_RATE_COMMAND
                && self.apply_limit_high_volume_refresh_rate(&frame.body)
                && self.options.acknowledge_writes
                && let Ok(ack) = encode_frame(
                    Direction::Inbound,
                    LIMIT_HIGH_VOLUME_REFRESH_RATE_COMMAND,
                    &[],
                )
            {
                replies.extend_from_slice(&ack);
            } else if matches!(
                self.model,
                ModelDriver::A3035
                    | ModelDriver::A3040
                    | ModelDriver::A3062
                    | ModelDriver::A3955
                    | ModelDriver::A3959
            ) && frame.command == DUAL_CONNECTIONS_COMMAND
                && self.apply_dual_connections(&frame.body)
                && self.options.acknowledge_writes
                && let Ok(ack) = encode_frame(Direction::Inbound, DUAL_CONNECTIONS_COMMAND, &[])
            {
                replies.extend_from_slice(&ack);
            } else if matches!(self.model, ModelDriver::A3936 | ModelDriver::A3968)
                && frame.command == DUAL_CONNECTIONS_COMMAND
                && self.apply_dual_connections(&frame.body)
                && self.options.acknowledge_writes
                && let Ok(ack) = encode_frame(Direction::Inbound, DUAL_CONNECTIONS_COMMAND, &[])
            {
                replies.extend_from_slice(&ack);
            } else if matches!(
                self.model,
                ModelDriver::A3936 | ModelDriver::A3952 | ModelDriver::A3968
            ) && frame.command == BUTTON_CONFIGURATION_COMMAND
                && self.apply_dual_button_action(&frame.body)
                && self.options.acknowledge_writes
                && let Ok(ack) = encode_frame(Direction::Inbound, BUTTON_CONFIGURATION_COMMAND, &[])
            {
                replies.extend_from_slice(&ack);
            } else if matches!(self.model, ModelDriver::A3936 | ModelDriver::A3952)
                && frame.command == BUTTON_ENABLED_COMMAND
                && self.apply_dual_button_enabled(&frame.body)
                && self.options.acknowledge_writes
                && let Ok(ack) = encode_frame(Direction::Inbound, BUTTON_ENABLED_COMMAND, &[])
            {
                replies.extend_from_slice(&ack);
            } else if self.model == ModelDriver::A3031
                && frame.command == TOUCH_TONE_COMMAND
                && self.apply_touch_tone(&frame.body)
            {
                // The legacy touch-tone flag write waits for no response; the
                // next state read confirms it.
            } else if matches!(
                self.model,
                ModelDriver::A3936 | ModelDriver::A3952 | ModelDriver::A3968
            ) && frame.command == TOUCH_TONE_COMMAND
                && self.apply_touch_tone(&frame.body)
                && self.options.acknowledge_writes
                && let Ok(ack) = encode_frame(Direction::Inbound, TOUCH_TONE_COMMAND, &[])
            {
                replies.extend_from_slice(&ack);
            } else if self.model == ModelDriver::A3952
                && frame.command == openscl4_models::WEARING_TONE_COMMAND
                && self.dual_battery_flag_applied(A3952_WEARING_TONE, &frame.body)
            {
                // The legacy wearing-tone write waits for no response; the next
                // state read confirms it.
            } else if self.model == ModelDriver::A3968
                && frame.command == SURROUND_SOUND_COMMAND
                && self.dual_battery_flag_applied(A3968_SURROUND_SOUND, &frame.body)
                && self.options.acknowledge_writes
                && let Ok(ack) = encode_frame(Direction::Inbound, SURROUND_SOUND_COMMAND, &[])
            {
                replies.extend_from_slice(&ack);
            } else if matches!(
                self.model,
                ModelDriver::A3931
                    | ModelDriver::A3933
                    | ModelDriver::A3935
                    | ModelDriver::A3939
                    | ModelDriver::A3951
            ) && frame.command == TOUCH_TONE_COMMAND
                && self.apply_touch_tone(&frame.body)
                && self.options.acknowledge_writes
                && let Ok(ack) = encode_frame(Direction::Inbound, TOUCH_TONE_COMMAND, &[])
            {
                // The next state read confirms the flag from its documented
                // offset.
                replies.extend_from_slice(&ack);
            } else if self.model == ModelDriver::A3951
                && frame.command == LDAC_COMMAND
                && self.apply_separate_ldac(&frame.body)
            {
                // The legacy flag write waits for no response; the dedicated
                // `01 7F` read and the fresh `01 01` snapshot confirm it.
            } else if self.model.capabilities().wearing_detection_write
                && frame.command == WEARING_DETECTION_COMMAND
                && self.wearing_detection_applied(&frame.body)
                && self.options.acknowledge_writes
                && let Ok(ack) = encode_frame(Direction::Inbound, WEARING_DETECTION_COMMAND, &[])
            {
                replies.extend_from_slice(&ack);
            } else if self.model.capabilities().button_reset
                && !self.model.has_paired_layout()
                && frame.command == BUTTON_RESET_COMMAND
                && frame.body.is_empty()
                && self.options.acknowledge_writes
                && let Ok(ack) = encode_frame(Direction::Inbound, BUTTON_RESET_COMMAND, &[])
            {
                // The reset has no measured post-reset state to model; the
                // virtual device only acknowledges the action, matching the
                // contract the session confirms it by.
                replies.extend_from_slice(&ack);
            } else if matches!(
                self.model,
                ModelDriver::A3944 | ModelDriver::A3945 | ModelDriver::A3948 | ModelDriver::A3959
            ) && (frame.command == A3028_EQUALIZER_COMMAND
                || frame.command == EQUALIZER_WITH_DRC_COMMAND)
                && self.options.acknowledge_writes
                && self.equalizer_applied(&frame.body)
                && let Ok(ack) = encode_frame(Direction::Inbound, frame.command, &[])
            {
                replies.extend_from_slice(&ack);
            } else if self.model == ModelDriver::A3033
                && frame.command == A3028_EQUALIZER_COMMAND
                && self.options.acknowledge_writes
                && self.equalizer_applied(&frame.body)
                && let Ok(ack) = encode_frame(Direction::Inbound, A3028_EQUALIZER_COMMAND, &[])
            {
                replies.extend_from_slice(&ack);
            } else if matches!(
                self.model,
                ModelDriver::A3035 | ModelDriver::A3040 | ModelDriver::A3062
            ) && frame.command == LDAC_COMMAND
                && self.apply_ldac(&frame.body)
            {
                // The legacy driver sets this flag without waiting for a response.
            } else if matches!(self.model, ModelDriver::A3936 | ModelDriver::A3952)
                && frame.command == LDAC_COMMAND
                && self.apply_ldac(&frame.body)
            {
                // The dual-battery models set the flag without a response and
                // confirm it with the dedicated `01 7F` read.
            } else if matches!(
                self.model,
                ModelDriver::A3035 | ModelDriver::A3040 | ModelDriver::A3062
            ) && frame.command == VOICE_PROMPT_COMMAND
                && self.apply_prompt_flag(VOICE_PROMPT_COMMAND, &frame.body)
            {
                // Flags are set without a response; the state read confirms them.
            } else if self.model == ModelDriver::A3062
                && self.a3062_flag_applied(&frame.command, &frame.body)
            {
                // The A3062 registers these flags without a response; the state
                // read is the confirmation.
            } else if matches!(self.model, ModelDriver::D1202 | ModelDriver::D1202C)
                && frame.command == DUAL_CONNECTIONS_COMMAND
                && self.apply_dual_connections(&frame.body)
                && self.options.acknowledge_writes
                && let Ok(ack) = encode_frame(Direction::Inbound, DUAL_CONNECTIONS_COMMAND, &[])
            {
                replies.extend_from_slice(&ack);
            } else if matches!(self.model, ModelDriver::D1202 | ModelDriver::D1202C)
                && (frame.command == LDAC_COMMAND && self.apply_ldac(&frame.body)
                    || frame.command == TOUCH_TONE_COMMAND && self.apply_touch_tone(&frame.body)
                    || frame.command == A3062_LOW_BATTERY_PROMPT_COMMAND
                        && self.d1202_flag_applied(D1202_LOW_BATTERY_PROMPT, &frame.body)
                    || frame.command == LIMIT_HIGH_VOLUME_COMMAND
                        && self.apply_limit_high_volume(&frame.body)
                    || frame.command == LIMIT_HIGH_VOLUME_REFRESH_RATE_COMMAND
                        && self.apply_limit_high_volume_refresh_rate(&frame.body))
            {
                // The legacy flag writes are fire-and-forget; the dedicated
                // LDAC read or a fresh state read confirms them.
            } else if matches!(self.model, ModelDriver::D1202 | ModelDriver::D1202C)
                && frame.command == SPATIAL_AUDIO_COMMAND
                && self.d1202_spatial_audio_applied(&frame.body)
                && self.options.acknowledge_writes
                && let Ok(ack) = encode_frame(Direction::Inbound, SPATIAL_AUDIO_COMMAND, &[])
            {
                replies.extend_from_slice(&ack);
            } else if matches!(self.model, ModelDriver::D1202 | ModelDriver::D1202C)
                && frame.command == D1202_EQUALIZER_COMMAND
                && self.options.acknowledge_writes
                && self.equalizer_applied(&frame.body)
                && let Ok(ack) = encode_frame(Direction::Inbound, D1202_EQUALIZER_COMMAND, &[])
            {
                replies.extend_from_slice(&ack);
            } else if matches!(self.model, ModelDriver::A3035 | ModelDriver::A3040)
                && (frame.command == BATTERY_PROMPT_COMMAND
                    || (self.model == ModelDriver::A3035
                        && frame.command == AUTO_PLAY_PAUSE_COMMAND))
                && self.apply_prompt_flag(frame.command, &frame.body)
            {
            } else if let Some(ack) = self.paired_write_ack(&frame) {
                replies.extend_from_slice(&ack);
            } else if self.model == ModelDriver::D1301
                && let Some(reply) = self.d1301_aux_reply(frame.command, &frame.body)
            {
                replies.extend_from_slice(&reply);
            } else if self.model == ModelDriver::D1301
                && self.d1301_setting_applied(frame.command, &frame.body)
                && self.options.acknowledge_writes
                && let Ok(ack) = encode_frame(Direction::Inbound, frame.command, &[])
            {
                replies.extend_from_slice(&ack);
            }
        }
        (!replies.is_empty()).then(|| replies.freeze())
    }

    /// Applies one one-byte on/off flag of the D1202 family.
    fn d1202_flag_applied(&self, offset: usize, body: &[u8]) -> bool {
        let [enabled @ 0..=1] = body else {
            return false;
        };
        let mut state = self.state.lock().expect("virtual state lock");
        let Some(value) = state.get_mut(offset) else {
            return false;
        };
        *value = *enabled;
        true
    }

    /// Applies the family's `10 81` spatial-audio enable body.
    fn d1202_spatial_audio_applied(&self, body: &[u8]) -> bool {
        let [enabled @ 0..=1, 0, mode @ 0..=3] = body else {
            return false;
        };
        let mut state = self.state.lock().expect("virtual state lock");
        let start = D1202_SPATIAL_AUDIO.start;
        state[start] = *enabled;
        state[start + 1] = *mode;
        true
    }

    /// Applies one `04 81` action byte to the family's one-byte button block.
    ///
    /// The body's third byte is the packed TWS action: the session keeps the
    /// half it does not change from the fresh state, so the device applies the
    /// byte as reported.
    fn d1202_button_applied(&self, body: &[u8]) -> bool {
        let [side, button_id, action] = body else {
            return false;
        };
        let Some(index) = D1202_BUTTONS.into_iter().position(|button| {
            button.side() == *side && self.model.button_wire_id(button) == Some(*button_id)
        }) else {
            return false;
        };
        let mut state = self.state.lock().expect("virtual state lock");
        let Some(byte) = state.get_mut(D1202_BUTTONS_OFFSETS.start + index) else {
            return false;
        };
        *byte = *action;
        true
    }

    /// Applies a shared Liberty 4 or Liberty 5 setting and its exact state range.
    fn liberty_write_applied(&self, command: [u8; 2], body: &[u8]) -> bool {
        let range = match (self.model, command) {
            (ModelDriver::A3953, AMBIENT_SOUND_PROMPT_COMMAND) => {
                A3953_AMBIENT_SOUND_PROMPT..A3953_AMBIENT_SOUND_PROMPT + 1
            }
            (ModelDriver::A3953, SOUND_MODE_CYCLE_COMMAND) => {
                A3953_AMBIENT_SOUND_MODE_CYCLE..A3953_AMBIENT_SOUND_MODE_CYCLE + 1
            }
            (ModelDriver::A3953, AUTO_POWER_OFF_COMMAND) => A3953_AUTO_POWER_OFF,
            (ModelDriver::A3953, WEARING_DETECTION_COMMAND) => {
                A3953_WEARING_DETECTION..A3953_WEARING_DETECTION + 1
            }
            (ModelDriver::A3953, openscl4_models::WEARING_TONE_COMMAND) => {
                A3953_WEARING_TONE..A3953_WEARING_TONE + 1
            }
            (ModelDriver::A3953, A3062_LOW_BATTERY_PROMPT_COMMAND) => {
                A3953_LOW_BATTERY_PROMPT..A3953_LOW_BATTERY_PROMPT + 1
            }
            (ModelDriver::A3953, LDAC_COMMAND) => A3953_LDAC..A3953_LDAC + 1,
            (ModelDriver::A3953, DUAL_CONNECTIONS_COMMAND) => {
                A3953_DUAL_CONNECTIONS..A3953_DUAL_CONNECTIONS + 1
            }
            (ModelDriver::A3957, TOUCH_TONE_COMMAND) => A3957_TOUCH_TONE..A3957_TOUCH_TONE + 1,
            (ModelDriver::A3957, SOUND_MODE_CYCLE_COMMAND) => {
                A3957_AMBIENT_SOUND_MODE_CYCLE..A3957_AMBIENT_SOUND_MODE_CYCLE + 1
            }
            (ModelDriver::A3957, AUTO_POWER_OFF_COMMAND) => A3957_AUTO_POWER_OFF,
            (ModelDriver::A3957, WEARING_DETECTION_COMMAND) => {
                A3957_WEARING_DETECTION..A3957_WEARING_DETECTION + 1
            }
            (ModelDriver::A3957, openscl4_models::WEARING_TONE_COMMAND) => {
                A3957_WEARING_TONE..A3957_WEARING_TONE + 1
            }
            (ModelDriver::A3957, A3062_LOW_BATTERY_PROMPT_COMMAND) => {
                A3957_LOW_BATTERY_PROMPT..A3957_LOW_BATTERY_PROMPT + 1
            }
            (ModelDriver::A3957, LDAC_COMMAND) => A3957_LDAC..A3957_LDAC + 1,
            (ModelDriver::A3957, DUAL_CONNECTIONS_COMMAND) => {
                A3957_DUAL_CONNECTIONS..A3957_DUAL_CONNECTIONS + 1
            }
            (ModelDriver::A3957, A3957_SOUND_LEAK_COMPENSATION_COMMAND) => {
                A3957_SOUND_LEAK_COMPENSATION..A3957_SOUND_LEAK_COMPENSATION + 1
            }
            (ModelDriver::A3957, LIMIT_HIGH_VOLUME_COMMAND) => {
                A3957_LIMIT_HIGH_VOLUME.start..A3957_LIMIT_HIGH_VOLUME.start + 2
            }
            (ModelDriver::A3957, LIMIT_HIGH_VOLUME_REFRESH_RATE_COMMAND) => {
                A3957_LIMIT_HIGH_VOLUME.end - 1..A3957_LIMIT_HIGH_VOLUME.end
            }
            (ModelDriver::A3953 | ModelDriver::A3957, BUTTON_CONFIGURATION_COMMAND) => {
                return self.liberty_button_applied(body);
            }
            _ => return false,
        };
        self.apply_a3954_copy(range, body, |body| match command {
            AUTO_POWER_OFF_COMMAND => body[0] <= 1 && body[1] <= 3,
            SOUND_MODE_CYCLE_COMMAND => body[0] & !0x07 == 0,
            LIMIT_HIGH_VOLUME_COMMAND => {
                body[0] <= 1 && (75..=100).contains(&body[1]) && body[1].is_multiple_of(5)
            }
            LIMIT_HIGH_VOLUME_REFRESH_RATE_COMMAND => body[0] <= 2,
            _ => body.iter().all(|byte| *byte <= 1),
        })
    }

    /// Applies one Liberty action byte, including the preserved TWS half.
    fn liberty_button_applied(&self, body: &[u8]) -> bool {
        let [side, button_id, action] = body else {
            return false;
        };
        let Some((index, _)) = A3954_BUTTONS
            .into_iter()
            .filter(|button| self.model.button_supported(*button))
            .enumerate()
            .find(|(_, button)| {
                button.side() == *side && self.model.button_wire_id(*button) == Some(*button_id)
            })
        else {
            return false;
        };
        let offset = match self.model {
            ModelDriver::A3953 if index < 4 => 105 + index * 2,
            ModelDriver::A3953 => 117 + (index - 4) * 2,
            ModelDriver::A3957 => 110 + index,
            _ => return false,
        };
        self.state.lock().expect("virtual state lock")[offset] = *action;
        true
    }

    /// Applies a measured A3954 write to the virtual state.
    fn a3954_write_applied(&self, command: [u8; 2], body: &[u8]) -> bool {
        match command {
            EQUALIZER_COMMAND => self.apply_a3954_equalizer(body),
            BUTTON_CONFIGURATION_COMMAND => self.apply_a3954_button(body),
            BUTTON_RESET_COMMAND => body.is_empty() && self.reset_a3954_buttons(),
            CASE_FEATURES_COMMAND => {
                let [remote_camera, find_device, case_spatial_audio, atmospheric] = body else {
                    return false;
                };
                let state_fields = [
                    *atmospheric,
                    *remote_camera,
                    *find_device,
                    *case_spatial_audio,
                ];
                self.apply_a3954_copy(A3954_CASE_FEATURES, &state_fields, |fields| {
                    fields.iter().all(|byte| *byte <= 1)
                })
            }
            SPATIAL_AUDIO_COMMAND => self.apply_a3954_copy(A3954_SPATIAL_AUDIO, body, |body| {
                body[0] <= 1 && (1..=2).contains(&body[1]) && body[2] <= 3
            }),
            DUAL_CONNECTIONS_COMMAND => self.apply_a3954_copy(
                A3954_DUAL_CONNECTIONS..A3954_DUAL_CONNECTIONS + 1,
                body,
                |body| body[0] <= 1,
            ),
            SOUND_LEAK_COMPENSATION_COMMAND => self.apply_a3954_copy(
                A3954_SOUND_LEAK_COMPENSATION..A3954_SOUND_LEAK_COMPENSATION + 1,
                body,
                |body| body.iter().all(|byte| *byte <= 1),
            ),
            CASE_LANGUAGE_COMMAND => {
                self.apply_a3954_copy(A3954_CASE_LANGUAGE..A3954_CASE_LANGUAGE + 1, body, |body| {
                    body.iter().all(|byte| *byte <= 2)
                })
            }
            EASY_CHAT_COMMAND => self.apply_a3954_easy_chat(body),
            AUTO_POWER_OFF_COMMAND => self.apply_a3954_copy(A3954_AUTO_POWER_OFF, body, |body| {
                body[0] <= 1 && body[1] <= 3
            }),
            SOUND_MODE_CYCLE_COMMAND => self.apply_a3954_copy(
                A3954_AMBIENT_SOUND_MODE_CYCLE..A3954_AMBIENT_SOUND_MODE_CYCLE + 1,
                body,
                |body| body[0] & !0x07 == 0,
            ),
            LIMIT_HIGH_VOLUME_COMMAND => self.apply_a3954_copy(
                A3954_LIMIT_HIGH_VOLUME.start..A3954_LIMIT_HIGH_VOLUME.start + 2,
                body,
                |body| body[0] <= 1 && (75..=100).contains(&body[1]) && body[1].is_multiple_of(5),
            ),
            LIMIT_HIGH_VOLUME_REFRESH_RATE_COMMAND => self.apply_a3954_copy(
                A3954_LIMIT_HIGH_VOLUME.end - 1..A3954_LIMIT_HIGH_VOLUME.end,
                body,
                |body| body[0] <= 2,
            ),
            A3062_LOW_BATTERY_PROMPT_COMMAND => self.apply_a3954_copy(
                A3954_LOW_BATTERY_PROMPT..A3954_LOW_BATTERY_PROMPT + 1,
                body,
                |body| body[0] <= 1,
            ),
            LDAC_COMMAND => {
                self.apply_a3954_copy(A3954_LDAC..A3954_LDAC + 1, body, |body| body[0] <= 1)
            }
            WEARING_DETECTION_COMMAND => self.apply_a3954_copy(
                A3954_WEARING_DETECTION..A3954_WEARING_DETECTION + 1,
                body,
                |body| body[0] <= 1,
            ),
            _ => false,
        }
    }

    /// Applies the two-field Easy Chat write.
    ///
    /// The legacy frame carries both measured fields, so the virtual device
    /// replaces them together and rejects a body outside the measured codes.
    fn apply_a3954_easy_chat(&self, body: &[u8]) -> bool {
        let [enabled, wait_time] = body else {
            return false;
        };
        if *enabled > 1 || *wait_time > 2 {
            return false;
        }
        let mut state = self.state.lock().expect("virtual state lock");
        let Some(target) = state.get_mut(A3954_EASY_CHAT_ENABLED) else {
            return false;
        };
        *target = *enabled;
        let Some(target) = state.get_mut(A3954_EASY_CHAT_WAIT_TIME) else {
            return false;
        };
        *target = *wait_time;
        true
    }

    /// Applies one `04 81` button action byte.
    ///
    /// The body's third byte is the packed TWS action: the session keeps the
    /// half it does not change from the fresh state, so the device applies the
    /// byte as reported.
    fn apply_a3954_button(&self, body: &[u8]) -> bool {
        let [side, button_id, action] = body else {
            return false;
        };
        let Some(button) = A3954_BUTTONS
            .into_iter()
            .find(|button| button.side() == *side && a3954_button_id(*button) == *button_id)
        else {
            return false;
        };
        let mut state = self.state.lock().expect("virtual state lock");
        let Some(byte) = state.get_mut(a3954_button_offset(button)) else {
            return false;
        };
        *byte = *action;
        true
    }

    /// Applies the `04 82` reset: every button gets its legacy default action.
    fn reset_a3954_buttons(&self) -> bool {
        let mut state = self.state.lock().expect("virtual state lock");
        for button in A3954_BUTTONS {
            let default = a3954_button_actions(button)
                .first()
                .copied()
                .unwrap_or(DISABLED_ACTION);
            if let Some(byte) = state.get_mut(a3954_button_offset(button)) {
                *byte = (default << 4) | default;
            }
        }
        true
    }

    /// The remembered peer records repaginated into the fixed page container.
    fn peer_pages(&self) -> Vec<Vec<u8>> {
        let total = self.peers.len().div_ceil(2).max(1);
        let mut pages = Vec::with_capacity(total);
        for index in 0..total {
            let mut body = vec![total as u8, index as u8 + 1];
            for record in self.peers.iter().skip(index * 2).take(2) {
                body.extend_from_slice(record);
            }
            pages.push(body);
        }
        pages
    }

    /// Removes the remembered peer with the given six-byte address.
    fn forget_peer(&mut self, address: &[u8]) {
        if let Some(index) = self
            .peers
            .iter()
            .position(|record| record.get(2..8) == Some(address))
        {
            self.peers.remove(index);
        }
    }

    /// Replaces one measured state field with a write body of the same length.
    fn apply_a3954_copy(
        &self,
        range: std::ops::Range<usize>,
        body: &[u8],
        valid: impl Fn(&[u8]) -> bool,
    ) -> bool {
        if body.len() != range.len() || !valid(body) {
            return false;
        }
        let mut state = self.state.lock().expect("virtual state lock");
        let Some(field) = state.get_mut(range) else {
            return false;
        };
        field.copy_from_slice(body);
        true
    }

    /// Applies the measured A3954 equalizer write and its documented side effects.
    ///
    /// The common equalizer write duplicates the requested curve to both
    /// channels and disables hear id. The spatial-audio disable resends the
    /// state's configuration unchanged, so its hear-id flag and both channel
    /// curves stay as reported. Both forms carry the preset, both channel
    /// curves and the hear-id flag, so the virtual device applies what the
    /// frame reports and turns spatial audio off.
    fn apply_a3954_equalizer(&self, body: &[u8]) -> bool {
        let (Some(preset), Some(bands)) = (
            body.get(A3954_EQUALIZER_WRITE_PRESET),
            body.get(A3954_EQUALIZER_WRITE_BANDS),
        ) else {
            return false;
        };
        let Some(hear_id_enabled @ 0..=1) =
            body.get(A3954_EQUALIZER_WRITE_HEAR_ID_ENABLED).copied()
        else {
            return false;
        };
        if body.len() != 114 {
            return false;
        }
        let mut state = self.state.lock().expect("virtual state lock");
        if state.len() < A3954_EQUALIZER_BANDS_SECOND.end {
            return false;
        }
        state[A3954_EQUALIZER_PRESET].copy_from_slice(preset);
        state[A3954_EQUALIZER_BANDS].copy_from_slice(&bands[..10]);
        state[A3954_EQUALIZER_BANDS_SECOND].copy_from_slice(&bands[10..]);
        state[A3954_HEAR_ID_ENABLED] = hear_id_enabled;
        state[A3954_SPATIAL_AUDIO.start] = 0;
        true
    }

    /// Applies a write for a paired model and answers it with an empty ACK.
    ///
    /// The body formats come from the legacy builders: the equalizer write is
    /// the preset followed by the curve, the flag writes are one byte, and the
    /// auto power off write is the enabled flag followed by the duration index.
    fn paired_write_ack(&self, frame: &Frame) -> Option<Bytes> {
        let layout = paired_layout(self.model)?;
        let command = frame.command;
        let mut state = self.state.lock().expect("virtual state lock");
        let applied = match command {
            command if command == self.model.equalizer_command() => {
                if !self.options.apply_equalizer {
                    return None;
                }
                let preset = frame.body.get(0..2)?;
                let bands = frame.body.get(2..12)?;
                state[layout.equalizer_preset.clone()].copy_from_slice(preset);
                state[layout.equalizer_bands.clone()].copy_from_slice(bands);
                if let Some(right) = &layout.equalizer_right_bands {
                    // The legacy state model reports the requested curve on both
                    // channels after a write; the DRC block of the wire body is
                    // the format of the second channel, not a different curve.
                    state[right.clone()].copy_from_slice(bands);
                }
                true
            }
            GAMING_MODE_COMMAND => {
                let offset = layout.gaming_mode?;
                let [enabled @ 0..=1] = frame.body.as_ref() else {
                    return None;
                };
                state[offset] = *enabled;
                true
            }
            AUTO_POWER_OFF_COMMAND => {
                let range = layout.auto_power_off?;
                let [_enabled @ 0..=1, _duration] = frame.body.as_ref() else {
                    return None;
                };
                state[range].copy_from_slice(&frame.body);
                true
            }
            LDAC_COMMAND => {
                let offset = layout.ldac?;
                let [enabled @ 0..=1] = frame.body.as_ref() else {
                    return None;
                };
                state[offset] = *enabled;
                true
            }
            BUTTONS_ENABLED_COMMAND => {
                let offset = layout.buttons_disabled?;
                let [disabled @ 0..=1] = frame.body.as_ref() else {
                    return None;
                };
                state[offset] = *disabled;
                true
            }
            BUTTON_CONFIGURATION_COMMAND => {
                let [side, button_id, action] = frame.body.as_ref() else {
                    return None;
                };
                let entries = button_entries(self.model)?;
                let entry = entries
                    .iter()
                    .find(|entry| entry.button.side() == *side && entry.button_id == *button_id)?;
                state[entry.state_offset] = *action;
                true
            }
            CALL_BUTTON_CONFIGURATION_COMMAND => {
                let [side, button_id, action] = frame.body.as_ref() else {
                    return None;
                };
                let entries = call_button_entries(self.model)?;
                let entry = entries
                    .iter()
                    .find(|entry| entry.button.side() == *side && entry.button_id == *button_id)?;
                state[entry.state_offset] = *action;
                true
            }
            BUTTON_RESET_COMMAND => {
                if !self.model.capabilities().button_reset || !frame.body.is_empty() {
                    return None;
                }
                // The legacy reset restores each entry's first table action on
                // both TWS halves; the device-side defaults are not captured.
                for entry in button_entries(self.model)? {
                    let default = entry.default_action();
                    state[entry.state_offset] = (default << 4) | default;
                }
                // The A3330 reset also refreshes the call-button table, because
                // the legacy reset rereads the whole state packet.
                for entry in call_button_entries(self.model).into_iter().flatten() {
                    let default = entry.default_action();
                    state[entry.state_offset] = (default << 4) | default;
                }
                true
            }
            TOUCH_TONE_COMMAND => {
                let offset = layout.touch_tone?;
                let [enabled @ 0..=1] = frame.body.as_ref() else {
                    return None;
                };
                state[offset] = *enabled;
                true
            }
            A3062_LOW_BATTERY_PROMPT_COMMAND => {
                let offset = layout.low_battery_prompt?;
                let [enabled @ 0..=1] = frame.body.as_ref() else {
                    return None;
                };
                state[offset] = *enabled;
                true
            }
            VOICE_PROMPT_FLAG_COMMAND => {
                let offset = layout.voice_prompt?;
                let [enabled @ 0..=1] = frame.body.as_ref() else {
                    return None;
                };
                state[offset] = *enabled;
                true
            }
            DUAL_CONNECTIONS_COMMAND => {
                let [enabled @ 0..=1] = frame.body.as_ref() else {
                    return None;
                };
                state[layout.dual_connections_enabled] = *enabled;
                true
            }
            command if command == COLORFUL_LIGHTS_ENABLED_COMMAND => {
                let offsets = layout.colorful_lights.as_ref()?;
                let [enabled @ 0..=1] = frame.body.as_ref() else {
                    return None;
                };
                state[offsets.enabled] = *enabled;
                true
            }
            command if command == COLORFUL_LIGHTS_BRIGHTNESS_COMMAND => {
                let offsets = layout.colorful_lights.as_ref()?;
                let [brightness @ 1..=10] = frame.body.as_ref() else {
                    return None;
                };
                state[offsets.brightness] = *brightness;
                true
            }
            command if command == COLORFUL_LIGHTS_AUTO_OFF_COMMAND => {
                let offsets = layout.colorful_lights.as_ref()?;
                let [minutes @ 1..=120] = frame.body.as_ref() else {
                    return None;
                };
                state[offsets.auto_lights_off_minutes] = *minutes;
                true
            }
            command if command == COLORFUL_LIGHTS_MODE_COMMAND => {
                let offsets = layout.colorful_lights.as_ref()?;
                let [mode @ 0..=3] = frame.body.as_ref() else {
                    return None;
                };
                state[offsets.mode] = *mode;
                true
            }
            command if command == COLORFUL_LIGHTS_COLOR_COMMAND => {
                let offsets = layout.colorful_lights.as_ref()?;
                if frame.body.len() != 3 {
                    return None;
                }
                state[offsets.color.clone()].copy_from_slice(&frame.body);
                true
            }
            VOLUME_BALANCE_COMMAND => {
                let offset = layout.volume_balance?;
                let [balance @ 94..=106] = frame.body.as_ref() else {
                    return None;
                };
                state[offset] = *balance;
                true
            }
            _ => false,
        };
        (applied && self.options.acknowledge_writes)
            .then(|| encode_frame(Direction::Inbound, command, &[]).ok())
            .flatten()
    }

    fn apply_gaming_mode(&self, body: &[u8]) -> bool {
        let [enabled @ 0..=1] = body else {
            return false;
        };
        let mut state = self.state.lock().expect("virtual state lock");
        match self.model {
            ModelDriver::A3949 => {
                let captured =
                    fixture_body(self.model, A3949_GAMING_REPLIES[usize::from(*enabled)]);
                state[A3949_GAMING_MODE] = captured[A3949_GAMING_MODE];
                true
            }
            ModelDriver::A3947 => {
                state[A3947_GAMING_MODE] = *enabled;
                true
            }
            ModelDriver::A3933 | ModelDriver::A3939 => {
                state[A3933_GAMING_MODE] = *enabled;
                true
            }
            ModelDriver::A3936 => {
                state[A3936_GAMING_MODE] = *enabled;
                true
            }
            ModelDriver::A3945 => {
                state[A3945_GAMING_MODE] = *enabled;
                true
            }
            ModelDriver::A3959 => {
                state[A3959_GAMING_MODE] = *enabled;
                true
            }
            ModelDriver::A3957 => {
                state[A3957_GAMING_MODE] = *enabled;
                true
            }
            _ => false,
        }
    }

    /// Applies the documented A3953 `10 81` controls to the captured state.
    fn spatial_audio_applied(&self, body: &[u8]) -> bool {
        let [enabled @ 0..=1, mode @ 1..=2, content @ 0..=1] = body else {
            return false;
        };
        let mut state = self.state.lock().expect("virtual state lock");
        state[A3953_SPATIAL_AUDIO].copy_from_slice(&[*enabled, *mode, *content]);
        true
    }

    /// Applies the documented A3953 `04 85` value to the captured state.
    fn press_sensitivity_applied(&self, body: &[u8]) -> bool {
        let [value @ 0..=4] = body else {
            return false;
        };
        let mut state = self.state.lock().expect("virtual state lock");
        state[A3953_PRESS_SENSITIVITY] = *value;
        true
    }

    /// Accepts a write-only action; its value is not reported in the state.
    fn immersive_experience_applied(&self, body: &[u8]) -> bool {
        matches!(body, [_experience @ 0..=2])
    }

    /// Applies one measured flag write of the A3947, A3955 or A3959.
    ///
    /// These models register the legacy shared flag modules, whose writes carry
    /// one on/off byte (or the limiter`s three fields) and are confirmed by a
    /// fresh state read.
    fn liberty_flag_write_applied(&self, command: [u8; 2], body: &[u8]) -> bool {
        let offset = match (self.model, command) {
            (ModelDriver::A3947, A3947_SOUND_LEAK_COMPENSATION_COMMAND) => {
                openscl4_models::A3947_SOUND_LEAK_COMPENSATION
            }
            (ModelDriver::A3947, TOUCH_TONE_COMMAND) => A3947_TOUCH_TONE,
            (ModelDriver::A3947, SURROUND_SOUND_COMMAND) => A3947_SURROUND_SOUND,
            (ModelDriver::A3947, AUTO_PLAY_PAUSE_COMMAND) => A3947_AUTO_PLAY_PAUSE,
            (ModelDriver::A3947, openscl4_models::WEARING_TONE_COMMAND) => A3947_WEARING_TONE,
            (ModelDriver::A3947, A3947_TOUCH_LOCK_COMMAND) => openscl4_models::A3947_TOUCH_LOCK,
            (ModelDriver::A3947, A3062_LOW_BATTERY_PROMPT_COMMAND) => A3947_LOW_BATTERY_PROMPT,
            (ModelDriver::A3955, TOUCH_TONE_COMMAND) => A3955_TOUCH_TONE,
            (ModelDriver::A3955, A3062_LOW_BATTERY_PROMPT_COMMAND) => A3955_LOW_BATTERY_PROMPT,
            (ModelDriver::A3959, TOUCH_TONE_COMMAND) => openscl4_models::A3959_TOUCH_TONE,
            (ModelDriver::A3959, SURROUND_SOUND_COMMAND) => A3959_SURROUND_SOUND,
            (ModelDriver::A3959, A3062_LOW_BATTERY_PROMPT_COMMAND) => A3959_LOW_BATTERY_PROMPT,
            (ModelDriver::A3955, SOUND_MODE_CYCLE_COMMAND) => {
                return self.apply_shared_sound_mode_cycle(A3955_AMBIENT_SOUND_MODE_CYCLE, body);
            }
            (ModelDriver::A3959, SOUND_MODE_CYCLE_COMMAND) => {
                return self.apply_shared_sound_mode_cycle(A3959_AMBIENT_SOUND_MODE_CYCLE, body);
            }
            (ModelDriver::A3947, LIMIT_HIGH_VOLUME_COMMAND)
            | (ModelDriver::A3955, LIMIT_HIGH_VOLUME_COMMAND) => {
                return self.apply_limit_high_volume(body);
            }
            (ModelDriver::A3947, LIMIT_HIGH_VOLUME_REFRESH_RATE_COMMAND)
            | (ModelDriver::A3955, LIMIT_HIGH_VOLUME_REFRESH_RATE_COMMAND) => {
                return self.apply_limit_high_volume_refresh_rate(body);
            }
            _ => return false,
        };
        let [enabled @ 0..=1] = body else {
            return false;
        };
        let mut state = self.state.lock().expect("virtual state lock");
        let Some(value) = state.get_mut(offset) else {
            return false;
        };
        *value = *enabled;
        true
    }

    /// Reports the given A3954 sound mode before the first state read.
    ///
    /// The legacy reflection writes the four control bytes; the programmable
    /// airplane and wind controls take their default values here because the
    /// scenario only needs a documented sound mode and slider position.
    fn set_sound_mode(&mut self, setting: SoundModeSetting) {
        let write = SoundModeWrite::decode(&[setting.mode.wire(), setting.position, 0, 0])
            .expect("the virtual sound mode is writable");
        write
            .apply_to_state(&mut self.state.lock().expect("virtual state lock"))
            .expect("the virtual A3954 state carries the sound-mode fields");
    }

    fn apply_sound_mode(&mut self, body: &[u8]) -> bool {
        // A scripted mismatch acknowledges the frame but reports its own mode;
        // it is consumed here so later writes apply normally.
        let mismatch = self.sound_mode_mismatch.take();
        let airplane_mismatch = self.airplane_mode_mismatch.take();
        let mut state = self.state.lock().expect("virtual state lock");
        match self.model {
            ModelDriver::A3954 => {
                let Some(request) = SoundModeWrite::decode(body).ok() else {
                    return false;
                };
                let write = match mismatch {
                    // Keep the requested airplane/wind controls and only replace
                    // the confirmed mode and position.
                    Some(reported) => {
                        let controls = request.bytes();
                        SoundModeWrite::decode(&[
                            reported.mode.wire(),
                            reported.position,
                            controls[2],
                            controls[3],
                        ])
                    }
                    None => Ok(request),
                };
                let write = match (write, airplane_mismatch) {
                    (Ok(write), Some(reported)) => {
                        let mut controls = write.bytes();
                        controls[2] = u8::from(reported);
                        SoundModeWrite::decode(&controls)
                    }
                    (write, _) => write,
                };
                write
                    .and_then(|write| write.apply_to_state(&mut state))
                    .is_ok()
            }
            ModelDriver::A3062 => {
                // The measured write carries the family's six sound-mode
                // controls; the state stores them as reported, so a write the
                // legacy parser would accept changes the block and a fresh read
                // reports it.
                let [
                    _mode @ 0..=2,
                    packed,
                    _echo,
                    _noise_canceling @ 0..=1,
                    _wind @ 0..=1,
                    _custom,
                ] = body
                else {
                    return false;
                };
                if !(1..=5).contains(&(packed >> 4)) || !(1..=5).contains(&(packed & 0x0f)) {
                    return false;
                }
                state[A3062_SOUND_MODE_FIELDS].copy_from_slice(body);
                true
            }
            ModelDriver::A3027
            | ModelDriver::A3030
            | ModelDriver::A3028
            | ModelDriver::A3029
            | ModelDriver::A3031 => {
                let [
                    mode @ 0..=2,
                    noise_canceling @ 0..=3,
                    _transparency,
                    _custom,
                ] = body
                else {
                    return false;
                };
                let fields = if self.model == ModelDriver::A3031 {
                    A3031_SOUND_MODE_FIELDS
                } else {
                    A3028_SOUND_MODE_FIELDS
                };
                // The legacy `SoundModesStateModifier` documents that changing
                // the noise-canceling sub-mode while the device reports Normal
                // or Transparency applies the change without changing the
                // reported ambient-mode id. The virtual device acknowledges
                // such a frame but keeps the reported block, so only the legacy
                // ordered workaround (noise canceling, requested sub-mode,
                // restored ambient mode) reaches the requested state.
                if *mode != SoundMode::NoiseCanceling.wire()
                    && *noise_canceling != state[fields.start + 1]
                {
                    return true;
                }
                state[fields].copy_from_slice(body);
                true
            }
            ModelDriver::A3004 => {
                let [_mode @ 0..=2, _nc, _transparency, _custom] = body else {
                    return false;
                };
                state[A3004_SOUND_MODE_FIELDS].copy_from_slice(body);
                true
            }
            ModelDriver::D1202 | ModelDriver::D1202C => {
                let [_mode @ 0..=2, ..] = body else {
                    return false;
                };
                if body.len() != D1202_SOUND_MODE_FIELDS.len() {
                    return false;
                }
                state[D1202_SOUND_MODE_FIELDS].copy_from_slice(body);
                true
            }
            ModelDriver::A3947 | ModelDriver::A3955 => {
                // The extended write re-encodes the whole seven-byte block.
                let [_mode @ 0..=2, ..] = body else {
                    return false;
                };
                let fields = if self.model == ModelDriver::A3947 {
                    A3947_SOUND_MODE_FIELDS
                } else {
                    A3955_SOUND_MODE_FIELDS
                };
                if body.len() != fields.len() {
                    return false;
                }
                state[fields].copy_from_slice(body);
                true
            }
            ModelDriver::A3035 | ModelDriver::A3040 => {
                let [
                    mode @ 0..=2,
                    packed,
                    _unused_or_transparency,
                    noise_canceling,
                    wind,
                    custom,
                ] = body
                else {
                    return false;
                };
                if !(1..=5).contains(&(packed >> 4)) || packed & 0x0f > 5 {
                    return false;
                }
                let Some(fields) = sound_mode_fields(self.model) else {
                    return false;
                };
                if self.model == ModelDriver::A3035 {
                    // The third byte repeats the ambient mode on the A3035.
                    state[fields].copy_from_slice(&[
                        *mode,
                        *packed,
                        *mode,
                        *noise_canceling,
                        *wind,
                        *custom,
                    ]);
                } else {
                    state[fields].copy_from_slice(body);
                }
                true
            }
            ModelDriver::A3931 | ModelDriver::A3935 => {
                let [
                    mode @ 0..=2,
                    noise_canceling @ 0..=3,
                    _transparency @ 0..=1,
                    _custom,
                ] = body
                else {
                    return false;
                };
                // The shared legacy `SoundModesStateModifier` documents that
                // changing the noise-canceling sub-mode from Normal or
                // Transparency applies it without changing the reported ambient
                // mode id. The virtual device acknowledges such a frame but keeps
                // the reported block, so only the ordered workaround reaches the
                // requested state.
                if *mode != SoundMode::NoiseCanceling.wire()
                    && *noise_canceling != state[A3931_SOUND_MODE_FIELDS.start + 1]
                {
                    return true;
                }
                state[A3931_SOUND_MODE_FIELDS].copy_from_slice(body);
                true
            }
            ModelDriver::A3953 => {
                let [
                    _mode @ 0..=2,
                    _manual_auto,
                    _transparency,
                    _automation,
                    _wind,
                    _sensitivity,
                ] = body
                else {
                    return false;
                };
                state[A3953_SOUND_MODE_FIELDS].copy_from_slice(body);
                true
            }
            ModelDriver::A3957 => {
                // The legacy sound-mode step is the seven-byte control block.
                let [_mode @ 0..=2, _, _, _, _, _, _] = body else {
                    return false;
                };
                state[A3957_SOUND_MODE_FIELDS.clone()].copy_from_slice(body);
                true
            }
            ModelDriver::A3933 | ModelDriver::A3939 => {
                let [
                    mode @ 0..=2,
                    noise_canceling @ 0..=3,
                    _transparency @ 0..=1,
                    _custom,
                ] = body
                else {
                    return false;
                };
                // The same shared legacy modifier requires the ordered
                // temporary-ANC workaround for a noise-canceling sub-mode change
                // from Normal or Transparency.
                if *mode != SoundMode::NoiseCanceling.wire()
                    && *noise_canceling != state[A3933_SOUND_MODE_FIELDS.start + 1]
                {
                    return true;
                }
                state[A3933_SOUND_MODE_FIELDS].copy_from_slice(body);
                true
            }
            ModelDriver::A3930 => {
                let [mode @ 0..=2, _nc, _transparency, _custom] = body else {
                    return false;
                };
                if *mode == 0 {
                    // The A3930 driver does not offer the noise-canceling mode.
                    return false;
                }
                state[SOUND_MODES].copy_from_slice(body);
                true
            }
            ModelDriver::A3951 => {
                let [
                    mode @ 0..=2,
                    noise_canceling @ 0..=3,
                    _transparency @ 0..=1,
                    custom,
                ] = body
                else {
                    return false;
                };
                if *custom > 10 && *custom != u8::MAX {
                    return false;
                }
                // The legacy `SoundModesStateModifier` documents that changing
                // the noise-canceling sub-mode while Normal or Transparency
                // applies it without restoring the ambient id. The virtual
                // device acknowledges such a frame but keeps the reported
                // block, so only the legacy ordered workaround reaches the
                // requested state. Transparency and custom changes keep the
                // reported ambient mode and apply directly.
                if *mode != SoundMode::NoiseCanceling.wire()
                    && *noise_canceling != state[SOUND_MODES.start + 1]
                {
                    return true;
                }
                state[SOUND_MODES].copy_from_slice(body);
                true
            }
            model @ (ModelDriver::A3936 | ModelDriver::A3952 | ModelDriver::A3968) => {
                let [_mode @ 0..=2, _, _, _, _, _] = body else {
                    return false;
                };
                let range = match model {
                    ModelDriver::A3936 => A3936_SOUND_MODE_FIELDS,
                    ModelDriver::A3952 => A3952_SOUND_MODE_FIELDS,
                    _ => A3968_SOUND_MODE_FIELDS,
                };
                state[range].copy_from_slice(body);
                true
            }
            ModelDriver::A3959 => {
                // The family write repeats the ambient mode and preserves the
                // five controls of the fresh state.
                let [
                    mode @ 0..=2,
                    _manual_adaptive,
                    ambient_copy,
                    _noise_canceling_mode,
                    _wind_noise,
                    _sensitivity,
                    _multi_scene,
                ] = body
                else {
                    return false;
                };
                if ambient_copy != mode {
                    return false;
                }
                state[A3959_SOUND_MODE_FIELDS].copy_from_slice(body);
                true
            }
            ModelDriver::A3005
            | ModelDriver::A3033
            | ModelDriver::A3330
            | ModelDriver::A3388
            | ModelDriver::A3876
            | ModelDriver::A3909
            | ModelDriver::A3926
            | ModelDriver::A3944
            | ModelDriver::A3945
            | ModelDriver::A3948
            | ModelDriver::A3949
            | ModelDriver::A3116
            | ModelDriver::D1101
            | ModelDriver::D1301 => false,
        }
    }

    /// Applies an equalizer write; a withheld application answers nothing.
    fn equalizer_applied(&self, body: &[u8]) -> bool {
        if !self.options.apply_equalizer {
            return false;
        }
        let mut state = self.state.lock().expect("virtual state lock");
        match self.model {
            ModelDriver::A3062 | ModelDriver::A3035 | ModelDriver::A3040 => {
                // The write body starts with the preset, the hear-id genre, and the bands.
                let (Some(preset), Some(bands)) = (body.get(0..2), body.get(4..14)) else {
                    return false;
                };
                // The state carries the curve at the offsets the models crate measured.
                let (Some(requested_preset), Some(requested_bands)) =
                    (equalizer_preset(self.model), equalizer_bands(self.model))
                else {
                    return false;
                };
                state[requested_preset].copy_from_slice(preset);
                state[requested_bands].copy_from_slice(bands);
                true
            }
            ModelDriver::A3027 | ModelDriver::A3030 | ModelDriver::A3028 | ModelDriver::A3029 => {
                // The family write is the preset followed directly by eight bands.
                let (Some(preset), Some(bands)) = (body.get(0..2), body.get(2..10)) else {
                    return false;
                };
                state[A3028_EQUALIZER_PRESET].copy_from_slice(preset);
                state[A3028_EQUALIZER_BANDS].copy_from_slice(bands);
                true
            }
            ModelDriver::D1202 | ModelDriver::D1202C => {
                // The write is the preset, the hear-id genre, then both channels.
                let (Some(preset), Some(left), Some(right)) =
                    (body.get(0..2), body.get(4..14), body.get(14..24))
                else {
                    return false;
                };
                state[D1202_EQUALIZER_PRESET].copy_from_slice(preset);
                state[D1202_EQUALIZER_BANDS].copy_from_slice(left);
                state[D1202_EQUALIZER_RIGHT_BANDS].copy_from_slice(right);
                // The legacy path disables spatial audio with the equalizer write.
                state[D1202_SPATIAL_AUDIO.start] = 0;
                true
            }
            ModelDriver::A3031 => {
                // The TWS write applies the same curve to both channels.
                let (Some(preset), Some(left), Some(right)) =
                    (body.get(0..2), body.get(2..10), body.get(10..18))
                else {
                    return false;
                };
                state[A3031_EQUALIZER_PRESET].copy_from_slice(preset);
                state[A3031_EQUALIZER_CHANNEL_1].copy_from_slice(left);
                state[A3031_EQUALIZER_CHANNEL_2].copy_from_slice(right);
                true
            }
            ModelDriver::A3931 | ModelDriver::A3935 => {
                // Preset, both eight-band channels, then the DRC echo of each channel.
                let (Some(preset), Some(left), Some(right)) =
                    (body.get(0..2), body.get(2..10), body.get(10..18))
                else {
                    return false;
                };
                state[A3931_EQUALIZER_PRESET].copy_from_slice(preset);
                state[A3931_EQUALIZER_CHANNEL_1].copy_from_slice(left);
                state[A3931_EQUALIZER_CHANNEL_2].copy_from_slice(right);
                true
            }
            ModelDriver::A3933 | ModelDriver::A3939 => {
                // Preset followed by both ten-band channels.
                let (Some(preset), Some(left), Some(right)) =
                    (body.get(0..2), body.get(2..12), body.get(12..22))
                else {
                    return false;
                };
                state[A3933_EQUALIZER_PRESET].copy_from_slice(preset);
                state[A3933_EQUALIZER_CHANNEL_1].copy_from_slice(left);
                state[A3933_EQUALIZER_CHANNEL_2].copy_from_slice(right);
                true
            }
            ModelDriver::A3909 => {
                // The state carries only the preset id. Custom gains are never
                // returned by a state read.
                let Some(preset) = body.get(0..2) else {
                    return false;
                };
                state[EQUALIZER_PRESET].copy_from_slice(preset);
                true
            }
            ModelDriver::A3926 | ModelDriver::A3930 | ModelDriver::A3951 => {
                // The hear-id write is the preset, the genre, and both channels.
                // The no-hear-id write drops the genre.
                let band_offset = if body.len() == 74 { 2 } else { 4 };
                let (Some(preset), Some(bands)) =
                    (body.get(0..2), body.get(band_offset..band_offset + 16))
                else {
                    return false;
                };
                state[EQUALIZER_PRESET].copy_from_slice(preset);
                state[SEPARATE_IDENTITY_EQUALIZER_BANDS].copy_from_slice(&bands[0..8]);
                state[SEPARATE_IDENTITY_EQUALIZER_BANDS.start + 8
                    ..SEPARATE_IDENTITY_EQUALIZER_BANDS.start + 16]
                    .copy_from_slice(&bands[8..16]);
                true
            }
            ModelDriver::A3033 => {
                // The plain eight-band write is the preset followed by the bands.
                let (Some(preset), Some(bands)) = (body.get(0..2), body.get(2..10)) else {
                    return false;
                };
                state[A3033_EQUALIZER_PRESET].copy_from_slice(preset);
                state[A3033_EQUALIZER_BANDS].copy_from_slice(bands);
                true
            }
            ModelDriver::A3004 | ModelDriver::A3005 => {
                // The write is the preset, the ten bands and then the DRC block;
                // only the requested curve is applied to the state.
                let (Some(preset), Some(bands)) = (body.get(0..2), body.get(2..12)) else {
                    return false;
                };
                let (preset_offsets, band_offsets) = if self.model == ModelDriver::A3004 {
                    (A3004_EQUALIZER_PRESET, A3004_EQUALIZER_BANDS)
                } else {
                    (A3005_EQUALIZER_PRESET, A3005_EQUALIZER_BANDS)
                };
                state[preset_offsets].copy_from_slice(preset);
                state[band_offsets].copy_from_slice(bands);
                true
            }
            ModelDriver::A3944 => {
                // The DRC writes carry the preset, the curve and the DRC copy.
                let (Some(preset), Some(bands)) = (body.get(0..2), body.get(2..12)) else {
                    return false;
                };
                state[A3944_EQUALIZER_PRESET].copy_from_slice(preset);
                state[A3944_EQUALIZER_BANDS].copy_from_slice(bands);
                true
            }
            ModelDriver::A3945 => {
                // The two-channel write repeats the curve once per channel.
                let (Some(preset), Some(left), Some(right)) =
                    (body.get(0..2), body.get(2..12), body.get(12..22))
                else {
                    return false;
                };
                state[A3945_EQUALIZER_PRESET].copy_from_slice(preset);
                state[A3945_EQUALIZER_LEFT_BANDS].copy_from_slice(left);
                state[A3945_EQUALIZER_RIGHT_BANDS].copy_from_slice(right);
                true
            }
            ModelDriver::A3948 => {
                let (Some(preset), Some(bands)) = (body.get(0..2), body.get(2..12)) else {
                    return false;
                };
                state[A3948_EQUALIZER_PRESET].copy_from_slice(preset);
                state[A3948_EQUALIZER_BANDS].copy_from_slice(bands);
                true
            }
            ModelDriver::A3959 => {
                let (Some(preset), Some(bands)) = (body.get(0..2), body.get(2..12)) else {
                    return false;
                };
                state[A3959_EQUALIZER_PRESET].copy_from_slice(preset);
                state[A3959_EQUALIZER_BANDS].copy_from_slice(bands);
                true
            }
            ModelDriver::A3947 | ModelDriver::A3955 => {
                // The extended write starts with the preset, the music genre and
                // both measured channels.
                let (Some(preset), Some(bands)) = (body.get(0..2), body.get(4..24)) else {
                    return false;
                };
                let (preset_range, bands_range) = if self.model == ModelDriver::A3947 {
                    (A3947_EQUALIZER_PRESET, A3947_EQUALIZER_BANDS)
                } else {
                    (A3955_EQUALIZER_PRESET, A3955_EQUALIZER_BANDS)
                };
                state[preset_range].copy_from_slice(preset);
                state[bands_range].copy_from_slice(bands);
                true
            }
            ModelDriver::A3953 => {
                // The Liberty write carries the preset, the genre and both curves.
                let (Some(preset), Some(left), Some(right)) =
                    (body.get(0..2), body.get(4..14), body.get(14..24))
                else {
                    return false;
                };
                state[A3953_EQUALIZER_PRESET].copy_from_slice(preset);
                state[A3953_EQUALIZER_BANDS].copy_from_slice(left);
                state[A3953_EQUALIZER_RIGHT_BANDS].copy_from_slice(right);
                true
            }
            ModelDriver::A3957 => {
                let (Some(preset), Some(left), Some(right)) =
                    (body.get(0..2), body.get(4..14), body.get(14..24))
                else {
                    return false;
                };
                state[A3957_EQUALIZER_PRESET].copy_from_slice(preset);
                state[A3957_EQUALIZER_BANDS].copy_from_slice(left);
                state[A3957_EQUALIZER_RIGHT_BANDS].copy_from_slice(right);
                true
            }
            ModelDriver::A3949 => {
                // The write is the preset, the ten raw bands, and the DRC bytes.
                let (Some(preset), Some(bands)) = (
                    body.get(A3949_EQUALIZER_WRITE_PRESET.clone()),
                    body.get(A3949_EQUALIZER_WRITE_BANDS.start..A3949_EQUALIZER_WRITE_BANDS.end),
                ) else {
                    return false;
                };
                state[A3949_EQUALIZER_PRESET.clone()].copy_from_slice(preset);
                state[A3949_EQUALIZER_BANDS.start..A3949_EQUALIZER_BANDS.start + 10]
                    .copy_from_slice(bands);
                true
            }
            ModelDriver::A3936
            | ModelDriver::A3952
            | ModelDriver::A3954
            | ModelDriver::A3968
            | ModelDriver::A3116
            | ModelDriver::A3330
            | ModelDriver::A3388
            | ModelDriver::A3876
            | ModelDriver::D1101
            | ModelDriver::D1301 => false,
        }
    }

    /// Applies an auto power off write only when the state carries the pair.
    fn auto_power_off_applied(&self, body: &[u8]) -> bool {
        let [_enabled @ 0..=1, _duration] = body else {
            return false;
        };
        let range = match self.model {
            ModelDriver::D1202 | ModelDriver::D1202C => D1202_AUTO_POWER_OFF,
            ModelDriver::A3028 | ModelDriver::A3029 => A3028_AUTO_POWER_OFF,
            ModelDriver::A3062 => A3062_AUTO_POWER_OFF,
            ModelDriver::A3035 => A3035_AUTO_POWER_OFF,
            ModelDriver::A3040 => A3040_AUTO_POWER_OFF,
            ModelDriver::A3005 => A3005_AUTO_POWER_OFF,
            ModelDriver::A3031 => A3031_AUTO_POWER_OFF,
            ModelDriver::A3931 | ModelDriver::A3935 => A3931_AUTO_POWER_OFF,
            ModelDriver::A3936 => A3936_AUTO_POWER_OFF,
            ModelDriver::A3952 => A3952_AUTO_POWER_OFF,
            ModelDriver::A3968 => A3968_AUTO_POWER_OFF,
            ModelDriver::A3959 => A3959_AUTO_POWER_OFF,
            ModelDriver::A3947 => openscl4_models::A3947_AUTO_POWER_OFF,
            ModelDriver::A3955 => openscl4_models::A3955_AUTO_POWER_OFF,
            ModelDriver::A3027
            | ModelDriver::A3030
            | ModelDriver::A3933
            | ModelDriver::A3939
            | ModelDriver::A3944
            | ModelDriver::A3945
            | ModelDriver::A3948
            | ModelDriver::A3949
            | ModelDriver::A3953
            | ModelDriver::A3954
            | ModelDriver::A3957
            | ModelDriver::A3116
            | ModelDriver::A3004
            | ModelDriver::A3033
            | ModelDriver::A3330
            | ModelDriver::A3388
            | ModelDriver::A3876
            | ModelDriver::A3909
            | ModelDriver::A3926
            | ModelDriver::A3930
            | ModelDriver::A3951
            | ModelDriver::D1101
            | ModelDriver::D1301 => return false,
        };
        let mut state = self.state.lock().expect("virtual state lock");
        state[range].copy_from_slice(body);
        true
    }

    fn apply_button_configuration(&self, body: &[u8]) -> bool {
        let [0, 0, action] = body else {
            return false;
        };
        let Some(offset) = button_configuration_offset(self.model) else {
            return false;
        };
        let mut state = self.state.lock().expect("virtual state lock");
        state[offset] = *action;
        true
    }

    /// The button entry order and state range of a per-button family layout.
    ///
    /// The six-entry order is the legacy registration order: left double,
    /// left long, right double, right long, left single and right single. Each
    /// entry is the enabled flag byte followed by the raw action byte. The
    /// A3949 measured layout uses its own order: left and right single presses,
    /// double presses, then long presses.
    fn button_entry_layout(&self) -> Option<ButtonEntryLayout> {
        const FAMILY_ORDER: [(u8, u8); 6] = [(0, 0), (0, 1), (1, 0), (1, 1), (0, 2), (1, 2)];
        const A3949_ORDER: [(u8, u8); 6] = [(0, 2), (1, 2), (0, 0), (1, 0), (0, 1), (1, 1)];
        match self.model {
            ModelDriver::A3926 => Some((&FAMILY_ORDER, A3926_BUTTONS)),
            ModelDriver::A3930 | ModelDriver::A3951 => Some((&FAMILY_ORDER, A3930_A3951_BUTTONS)),
            ModelDriver::A3931 | ModelDriver::A3935 => {
                Some((&FAMILY_ORDER, A3931_BUTTON_CONFIGURATION))
            }
            ModelDriver::A3933 | ModelDriver::A3939 => {
                Some((&FAMILY_ORDER, A3933_BUTTON_CONFIGURATION))
            }
            ModelDriver::A3949 => Some((&A3949_ORDER, A3949_BUTTONS)),
            ModelDriver::A3945 => Some((&FAMILY_ORDER, A3945_BUTTONS)),
            _ => None,
        }
    }

    /// Returns the state offset of one button entry's selected byte.
    ///
    /// `field` is `0` for the enabled flag byte and `1` for the action byte.
    fn button_entry_offset(&self, side: u8, button_id: u8, field: usize) -> Option<usize> {
        let (order, range) = self.button_entry_layout()?;
        let index = order
            .iter()
            .position(|(entry_side, entry_id)| *entry_side == side && *entry_id == button_id)?;
        Some(range.start + 2 * index + field)
    }

    /// Applies one `04 81` action write to the model's twelve-byte button block.
    fn apply_button_action(&self, body: &[u8]) -> bool {
        let [side @ 0..=1, button_id, action] = body else {
            return false;
        };
        let Some(offset) = self.button_entry_offset(*side, *button_id, 1) else {
            return false;
        };
        let mut state = self.state.lock().expect("virtual state lock");
        let Some(value) = state.get_mut(offset) else {
            return false;
        };
        *value = *action;
        true
    }

    /// Applies one `04 83` enabled-flag write to the model's button block.
    ///
    /// The write enables or disables the button at the entry's enabled byte; the
    /// action byte is left as the device reported it, matching the legacy
    /// two-frame sequence.
    fn apply_button_enabled(&self, body: &[u8]) -> bool {
        let [side @ 0..=1, button_id, enabled @ 0..=1] = body else {
            return false;
        };
        let Some(offset) = self.button_entry_offset(*side, *button_id, 0) else {
            return false;
        };
        let mut state = self.state.lock().expect("virtual state lock");
        let Some(value) = state.get_mut(offset) else {
            return false;
        };
        *value = *enabled;
        true
    }

    /// The state offsets of one dual-battery button entry.
    ///
    /// The A3936 and A3952 store an enabled flag before every button's packed
    /// TWS action byte; the A3968 stores only the action byte and marks a
    /// disabled button with the legacy `0xF` sentinel.
    fn dual_button_offsets(&self, side: u8, button_id: u8) -> Option<(Option<usize>, usize)> {
        let (start, enabled_flags) = match self.model {
            ModelDriver::A3936 => (A3936_BUTTONS, true),
            ModelDriver::A3952 => (A3952_BUTTONS, true),
            ModelDriver::A3968 => (A3968_BUTTONS, false),
            _ => return None,
        };
        let index = DualButton::ALL
            .iter()
            .position(|button| button.side() == side && button.button_id() == button_id)?;
        if enabled_flags {
            let base = start + index * 2;
            Some((Some(base), base + 1))
        } else {
            Some((None, start + index))
        }
    }

    /// Applies one `04 81` action write of a dual-battery model.
    fn apply_dual_button_action(&self, body: &[u8]) -> bool {
        let [side @ 0..=1, button_id, action] = body else {
            return false;
        };
        let Some((_, offset)) = self.dual_button_offsets(*side, *button_id) else {
            return false;
        };
        let mut state = self.state.lock().expect("virtual state lock");
        let Some(value) = state.get_mut(offset) else {
            return false;
        };
        *value = *action;
        true
    }

    /// Applies one `04 83` enabled write of a dual-battery model.
    ///
    /// The enabled byte carries both TWS halves, like the packed action byte.
    fn apply_dual_button_enabled(&self, body: &[u8]) -> bool {
        let [side @ 0..=1, button_id, enabled] = body else {
            return false;
        };
        let Some((Some(offset), _)) = self.dual_button_offsets(*side, *button_id) else {
            return false;
        };
        let mut state = self.state.lock().expect("virtual state lock");
        let Some(value) = state.get_mut(offset) else {
            return false;
        };
        *value = *enabled;
        true
    }

    fn a3116_volume_applied(&self, body: &[u8]) -> bool {
        let [volume @ 0..=16] = body else {
            return false;
        };
        let mut state = self.state.lock().expect("virtual state lock");
        state[A3116_VOLUME_FIELD] = *volume;
        true
    }

    fn a3116_equalizer_preset_applied(&self, body: &[u8]) -> bool {
        let [preset] = body else {
            return false;
        };
        let mut state = self.state.lock().expect("virtual state lock");
        state[A3116_EQUALIZER_PRESET] = *preset;
        true
    }

    fn a3116_equalizer_bands_applied(&self, body: &[u8]) -> bool {
        if body.len() != A3116_EQUALIZER_BANDS.len() {
            return false;
        }
        let mut state = self.state.lock().expect("virtual state lock");
        state[A3116_EQUALIZER_BANDS].copy_from_slice(body);
        true
    }

    fn a3116_auto_power_off_applied(&self, body: &[u8]) -> bool {
        let [duration @ 1..=4] = body else {
            return false;
        };
        let mut state = self.state.lock().expect("virtual state lock");
        state[A3116_AUTO_POWER_OFF_FIELD] = *duration;
        true
    }

    fn a3116_voice_prompt_applied(&mut self, body: &[u8]) -> bool {
        let [enabled @ 0..=1] = body else {
            return false;
        };
        self.voice_prompt = *enabled == 1;
        true
    }
    fn apply_sound_mode_cycle(&self, body: &[u8]) -> bool {
        let [cycle] = body else {
            return false;
        };
        let Some(offset) = sound_mode_cycle_offset(self.model) else {
            return false;
        };
        let mut state = self.state.lock().expect("virtual state lock");
        state[offset] = *cycle;
        true
    }

    /// Applies one shared one-byte ambient sound mode cycle.
    ///
    /// The three low bits are the transferred setting; the measured reserved
    /// upper bits of the state byte stay as captured.
    fn apply_shared_sound_mode_cycle(&self, offset: usize, body: &[u8]) -> bool {
        let [cycle] = body else {
            return false;
        };
        if cycle & !0x07 != 0 {
            return false;
        }
        let mut state = self.state.lock().expect("virtual state lock");
        let Some(byte) = state.get_mut(offset) else {
            return false;
        };
        *byte = (*byte & 0xf8) | cycle;
        true
    }

    fn apply_limit_high_volume(&self, body: &[u8]) -> bool {
        let [enabled @ 0..=1, db_limit] = body else {
            return false;
        };
        let Some(offset) = limit_high_volume_offset(self.model) else {
            return false;
        };
        let mut state = self.state.lock().expect("virtual state lock");
        state[offset] = *enabled;
        state[offset + 1] = *db_limit;
        true
    }

    fn apply_limit_high_volume_refresh_rate(&self, body: &[u8]) -> bool {
        let [refresh_rate @ 0..=2] = body else {
            return false;
        };
        let Some(offset) = limit_high_volume_offset(self.model) else {
            return false;
        };
        let mut state = self.state.lock().expect("virtual state lock");
        state[offset + 2] = *refresh_rate;
        true
    }

    fn apply_dual_connections(&self, body: &[u8]) -> bool {
        let [enabled @ 0..=1] = body else {
            return false;
        };
        let Some(offset) = dual_connections_offset(self.model) else {
            return false;
        };
        let mut state = self.state.lock().expect("virtual state lock");
        state[offset] = *enabled;
        true
    }

    fn apply_ldac(&self, body: &[u8]) -> bool {
        let [enabled @ 0..=1] = body else {
            return false;
        };
        let Some(offset) = ldac_offset(self.model) else {
            return false;
        };
        let mut state = self.state.lock().expect("virtual state lock");
        state[offset] = *enabled;
        true
    }

    /// Applies the A3951 LDAC flag, which the state body does not carry.
    ///
    /// The virtual device serves the stored flag from the next dedicated
    /// `01 7F` read, matching the separate read the driver performs.
    fn apply_separate_ldac(&mut self, body: &[u8]) -> bool {
        let [enabled @ 0..=1] = body else {
            return false;
        };
        self.ldac = *enabled == 1;
        true
    }

    /// Applies the A3062 flag writes the legacy driver sends without a reply.
    ///
    /// The state read that follows every such write is the confirmation, so the
    /// virtual device only records the new value.
    fn a3062_flag_applied(&self, command: &[u8; 2], body: &[u8]) -> bool {
        if self.model != ModelDriver::A3062 {
            return false;
        }
        let [enabled @ 0..=1] = body else {
            return false;
        };
        let offset = match *command {
            A3062_LOW_BATTERY_PROMPT_COMMAND => A3062_LOW_BATTERY_PROMPT,
            DOLBY_AUDIO_COMMAND => A3062_DOLBY_AUDIO,
            SIDE_TONE_COMMAND => A3062_SIDE_TONE,
            _ => return false,
        };
        self.state.lock().expect("virtual state lock")[offset] = *enabled;
        true
    }

    /// Whether the virtual A3062 state reports multipoint as enabled.
    fn dual_connections_enabled(&self) -> bool {
        let offset = paired_layout(self.model).map_or(A3062_DUAL_CONNECTIONS, |layout| {
            layout.dual_connections_enabled
        });
        self.state.lock().expect("virtual state lock").get(offset) == Some(&1)
    }

    /// The masked `0B 01` capture with its flag bytes replaced by the
    /// connection state the connect and disconnect actions set.
    ///
    /// The scripted peer-list change is applied here: the records can be served
    /// in reverse order or with the second one replaced by the documented third
    /// placeholder. `None` means the scenario withholds this read entirely, so
    /// the caller receives no complete confirmation list.
    fn a3062_peers_reply(&self) -> Option<Result<Bytes, openscl4_protocol::EncodeError>> {
        let order: Vec<usize> = match self.a3062_peer_list {
            A3062PeerList::Captured => vec![0, 1],
            A3062PeerList::Reordered if self.a3062_list_reads > 1 => vec![1, 0],
            A3062PeerList::Reordered => vec![0, 1],
            A3062PeerList::ReplacedSecond if self.a3062_list_reads > 1 => vec![0, 2],
            A3062PeerList::ReplacedSecond => vec![0, 1],
            A3062PeerList::SilentAfterPreRead if self.a3062_list_reads > 2 => return None,
            A3062PeerList::SilentAfterPreRead => vec![0, 1],
        };
        let capture = fixture_frame_body(A3062_PEERS_REPLY, DUAL_CONNECTIONS_READ_COMMAND);
        let mut body = vec![1, 1];
        for slot in order {
            let start = body.len();
            if slot < 2 {
                body.extend_from_slice(&capture[2 + 40 * slot..2 + 40 * slot + 40]);
            } else {
                body.extend_from_slice(&third_a3062_peer_record());
            }
            let connected = self
                .a3062_peer_connected
                .get(slot)
                .copied()
                .unwrap_or(false);
            body[start + 1] = u8::from(connected);
        }
        Some(encode_frame(
            Direction::Inbound,
            DUAL_CONNECTIONS_READ_COMMAND,
            &body,
        ))
    }

    /// The one-record list after a forget: the remaining captured record with
    /// its live connection flag, so a later action on that peer reads back
    /// the state the action set.
    fn a3062_peers_after_forget_reply(
        &self,
        forgotten: usize,
    ) -> Result<Bytes, openscl4_protocol::EncodeError> {
        let capture = fixture_frame_body(A3062_PEERS_REPLY, DUAL_CONNECTIONS_READ_COMMAND);
        let remaining = 1 - forgotten;
        let mut body = vec![1, 1];
        body.extend_from_slice(&capture[2 + 40 * remaining..2 + 40 * remaining + 40]);
        body[3] = u8::from(self.a3062_peer_connected[remaining]);
        encode_frame(Direction::Inbound, DUAL_CONNECTIONS_READ_COMMAND, &body)
    }

    /// Applies one one-byte on/off flag of the dual-battery models.
    fn dual_battery_flag_applied(&self, offset: usize, body: &[u8]) -> bool {
        let [enabled @ 0..=1] = body else {
            return false;
        };
        let mut state = self.state.lock().expect("virtual state lock");
        let Some(value) = state.get_mut(offset) else {
            return false;
        };
        *value = *enabled;
        true
    }

    /// Applies a one-byte prompt flag at the offset its command targets.
    fn apply_prompt_flag(&self, command: [u8; 2], body: &[u8]) -> bool {
        let [enabled @ 0..=1] = body else {
            return false;
        };
        let offset = match (self.model, command) {
            (ModelDriver::A3035, VOICE_PROMPT_COMMAND) => A3035_VOICE_PROMPT,
            (ModelDriver::A3035, BATTERY_PROMPT_COMMAND) => A3035_BATTERY_ALERT,
            (ModelDriver::A3035, AUTO_PLAY_PAUSE_COMMAND) => A3035_AUTO_PLAY_PAUSE,
            (ModelDriver::A3040, VOICE_PROMPT_COMMAND) => A3040_VOICE_PROMPT,
            (ModelDriver::A3040, BATTERY_PROMPT_COMMAND) => A3040_LOW_BATTERY_PROMPT,
            (ModelDriver::A3062, VOICE_PROMPT_COMMAND) => A3062_VOICE_PROMPT,
            _ => return false,
        };
        let mut state = self.state.lock().expect("virtual state lock");
        state[offset] = *enabled;
        true
    }
    /// Applies a wearing-detection write to the model's flag.
    fn wearing_detection_applied(&self, body: &[u8]) -> bool {
        let [enabled @ 0..=1] = body else {
            return false;
        };
        let offset = match self.model {
            ModelDriver::A3027 | ModelDriver::A3030 => A3027_WEARING_DETECTION,
            ModelDriver::A3033 => A3033_WEARING_DETECTION,
            ModelDriver::A3945 => A3945_WEARING_DETECTION,
            ModelDriver::A3951 => A3951_WEARING_DETECTION,
            ModelDriver::A3952 => A3952_WEARING_DETECTION,
            _ => return false,
        };
        let mut state = self.state.lock().expect("virtual state lock");
        let Some(value) = state.get_mut(offset) else {
            return false;
        };
        *value = *enabled;
        true
    }

    /// Applies the touch-tone flag write to the measured state byte.
    fn apply_touch_tone(&self, body: &[u8]) -> bool {
        let [enabled @ 0..=1] = body else {
            return false;
        };
        let offset = match self.model {
            ModelDriver::D1202 | ModelDriver::D1202C => D1202_TOUCH_TONE,
            ModelDriver::A3031 => A3031_TOUCH_TONE,
            ModelDriver::A3931 | ModelDriver::A3935 => A3931_TOUCH_TONE,
            ModelDriver::A3933 | ModelDriver::A3939 => A3933_TOUCH_TONE,
            ModelDriver::A3936 => A3936_TOUCH_TONE,
            ModelDriver::A3949 => A3949_TOUCH_TONE,
            ModelDriver::A3951 => A3951_TOUCH_TONE,
            ModelDriver::A3952 => A3952_TOUCH_TONE,
            ModelDriver::A3968 => A3968_TOUCH_TONE,
            _ => return false,
        };
        let mut state = self.state.lock().expect("virtual state lock");
        let Some(value) = state.get_mut(offset) else {
            return false;
        };
        *value = *enabled;
        true
    }

    /// Answers the targeted D1301 timer and alarm reads and writes.
    ///
    /// The post-sleep action body of `15 85` belongs to the confirmed state and
    /// is handled by [`Self::d1301_setting_applied`] instead.
    fn d1301_aux_reply(&mut self, command: [u8; 2], body: &[u8]) -> Option<Bytes> {
        let acknowledge = self.options.acknowledge_writes;
        let aux = self.d1301_aux.as_mut()?;
        let ack = || encode_frame(Direction::Inbound, command, &[]).ok();
        match (command, body) {
            (d1301::AUTO_STOP_TIMER_COMMAND, []) => {
                encode_frame(Direction::Inbound, command, &aux.timer).ok()
            }
            (d1301::ALARMS_COMMAND, []) => {
                encode_frame(Direction::Inbound, command, &aux.alarms).ok()
            }
            (d1301::SLEEP_CONTROL_COMMAND, body) => {
                if !matches!(
                    d1301::SleepControlWrite::decode(body),
                    Ok(d1301::SleepControlWrite::AutoStopTimer { .. })
                ) {
                    return None;
                }
                // The write repeats the recorded timer fields; the device keeps
                // its own remaining time.
                if let Some(fields) = aux.timer.get_mut(..d1301::SLEEP_CONTROL_LENGTH) {
                    fields.copy_from_slice(body);
                }
                acknowledge.then(ack).flatten()
            }
            (d1301::SET_ALARM_COMMAND, body) if body.len() == d1301::ALARM_LENGTH => {
                let id = usize::from(body[0]);
                let slots = aux.alarms.len() / d1301::ALARM_LENGTH;
                if id < slots {
                    aux.alarms[id * d1301::ALARM_LENGTH..(id + 1) * d1301::ALARM_LENGTH]
                        .copy_from_slice(body);
                } else if id == slots && id < d1301::MAX_ALARMS {
                    aux.alarms.extend_from_slice(body);
                } else {
                    return None;
                }
                acknowledge.then(ack).flatten()
            }
            (d1301::DELETE_ALARM_COMMAND, [id]) => {
                let index = usize::from(*id);
                let slots = aux.alarms.len() / d1301::ALARM_LENGTH;
                if index >= slots {
                    return None;
                }
                aux.alarms
                    .drain(index * d1301::ALARM_LENGTH..(index + 1) * d1301::ALARM_LENGTH);
                // The device renumbers the remaining records by position.
                for (position, record) in aux
                    .alarms
                    .as_chunks_mut::<{ d1301::ALARM_LENGTH }>()
                    .0
                    .iter_mut()
                    .enumerate()
                {
                    record[0] = u8::try_from(position).ok()?;
                }
                acknowledge.then(ack).flatten()
            }
            _ => None,
        }
    }

    /// Applies one of the confirmed D1301 sleep, prompt or button settings to the virtual state.
    ///
    /// The captured state carries the sleep action, its enable flag, both
    /// listening modes, the noise canceling flag, the prompts and the four
    /// packed button entries. The
    /// other `15 85` body (the auto-stop timer) is not modelled and is left
    /// unacknowledged.
    fn d1301_setting_applied(&self, command: [u8; 2], body: &[u8]) -> bool {
        let (offset, value) = match (command, body) {
            (d1301::SLEEP_CONTROL_COMMAND, [0xFF, 0xFF, 0xFF, action @ 0..=1]) => {
                (d1301::POST_SLEEP_AUDIO, *action)
            }
            (d1301::AUTO_SWITCH_ONCE_ASLEEP_COMMAND, [enabled @ 0..=1]) => {
                (d1301::AUTO_SWITCH_ONCE_ASLEEP, *enabled)
            }
            (d1301::LISTENING_MODE_COMMAND, [mode @ 0..=1]) => (d1301::LISTENING_MODE, *mode),
            (d1301::DEFAULT_LISTENING_MODE_COMMAND, [mode @ 0..=1]) => {
                (d1301::DEFAULT_LISTENING_MODE, *mode)
            }
            (d1301::NOISE_CANCELING_COMMAND, [enabled @ 0..=1]) => {
                (d1301::NOISE_CANCELING, *enabled)
            }
            (d1301::AUTO_POWER_OFF_PROMPT_COMMAND, [enabled @ 0..=1]) => {
                (d1301::AUTO_POWER_OFF_PROMPT, *enabled)
            }
            (d1301::LISTENING_MODE_PROMPT_COMMAND, [enabled @ 0..=1]) => {
                (d1301::LISTENING_MODE_PROMPT, *enabled)
            }
            (d1301::NOISE_CANCELING_PROMPT_COMMAND, [enabled @ 0..=1]) => {
                (d1301::NOISE_CANCELING_PROMPT, *enabled)
            }
            (d1301::LOW_BATTERY_PROMPT_COMMAND, [enabled @ 0..=1]) => {
                (d1301::LOW_BATTERY_PROMPT, *enabled)
            }
            (d1301::INCOMING_CALLS_DURING_BLUETOOTH_MODE_COMMAND, [enabled @ 0..=1]) => {
                (d1301::INCOMING_CALLS_DURING_BLUETOOTH_MODE, *enabled)
            }
            // The tap-controls flag is inverted on the wire: the paired write
            // stores the reported disabled byte verbatim.
            (d1301::TAP_CONTROLS_DISABLED_COMMAND, [disabled @ 0..=1]) => {
                (d1301::TAP_CONTROLS_DISABLED, *disabled)
            }
            (d1301::BUTTON_ACTION_COMMAND, [side @ 0..=1, wire_id, packed]) => {
                let index = match (*side, *wire_id) {
                    (0, 0) => 0,
                    (1, 0) => 1,
                    (0, 5) => 2,
                    (1, 5) => 3,
                    _ => return false,
                };
                (d1301::BUTTONS.start + index, *packed)
            }
            (d1301::BUTTON_RESET_COMMAND, []) => return true,
            _ => return false,
        };
        let mut state = self.state.lock().expect("virtual state lock");
        let Some(byte) = state.get_mut(offset) else {
            return false;
        };
        *byte = value;
        true
    }
}

const fn sound_mode_fields(model: ModelDriver) -> Option<std::ops::Range<usize>> {
    match model {
        ModelDriver::A3035 => Some(A3035_SOUND_MODE_FIELDS),
        ModelDriver::A3040 => Some(A3040_SOUND_MODE_FIELDS),
        _ => None,
    }
}

const fn equalizer_preset(model: ModelDriver) -> Option<std::ops::Range<usize>> {
    match model {
        ModelDriver::A3035 => Some(A3035_EQUALIZER_PRESET),
        ModelDriver::A3040 => Some(A3040_EQUALIZER_PRESET),
        ModelDriver::A3062 => Some(A3062_EQUALIZER_PRESET),
        _ => None,
    }
}

const fn equalizer_bands(model: ModelDriver) -> Option<std::ops::Range<usize>> {
    match model {
        ModelDriver::A3035 => Some(A3035_EQUALIZER_BANDS),
        ModelDriver::A3040 => Some(A3040_EQUALIZER_BANDS),
        ModelDriver::A3062 => Some(A3062_EQUALIZER_BANDS),
        _ => None,
    }
}

const fn button_configuration_offset(model: ModelDriver) -> Option<usize> {
    match model {
        ModelDriver::A3035 => Some(A3035_BUTTON_CONFIGURATION),
        ModelDriver::A3040 => Some(A3040_BUTTON_CONFIGURATION),
        ModelDriver::A3062 => Some(A3062_BUTTON_CONFIGURATION),
        _ => None,
    }
}

const fn sound_mode_cycle_offset(model: ModelDriver) -> Option<usize> {
    match model {
        ModelDriver::A3035 => Some(A3035_SOUND_MODE_CYCLE),
        ModelDriver::A3040 => Some(A3040_SOUND_MODE_CYCLE),
        ModelDriver::A3062 => Some(A3062_SOUND_MODE_CYCLE),
        _ => None,
    }
}

const fn limit_high_volume_offset(model: ModelDriver) -> Option<usize> {
    match model {
        ModelDriver::D1202 | ModelDriver::D1202C => Some(D1202_LIMIT_HIGH_VOLUME.start),
        ModelDriver::A3035 => Some(A3035_LIMIT_HIGH_VOLUME.start),
        ModelDriver::A3040 => Some(A3040_LIMIT_HIGH_VOLUME.start),
        ModelDriver::A3062 => Some(A3062_LIMIT_HIGH_VOLUME.start),
        ModelDriver::A3947 => Some(A3947_LIMIT_HIGH_VOLUME.start),
        ModelDriver::A3955 => Some(A3955_LIMIT_HIGH_VOLUME.start),
        _ => None,
    }
}

const fn dual_connections_offset(model: ModelDriver) -> Option<usize> {
    match model {
        ModelDriver::D1202 | ModelDriver::D1202C => Some(D1202_DUAL_CONNECTIONS),
        ModelDriver::A3035 => Some(A3035_DUAL_CONNECTIONS),
        ModelDriver::A3040 => Some(A3040_DUAL_CONNECTIONS),
        ModelDriver::A3005 => Some(A3005_DUAL_CONNECTIONS),
        ModelDriver::A3062 => Some(A3062_DUAL_CONNECTIONS),
        ModelDriver::A3936 => Some(A3936_DUAL_CONNECTIONS),
        ModelDriver::A3955 => Some(A3955_DUAL_CONNECTIONS),
        ModelDriver::A3959 => Some(A3959_DUAL_CONNECTIONS),
        ModelDriver::A3968 => Some(A3968_DUAL_CONNECTIONS),
        _ => None,
    }
}

const fn ldac_offset(model: ModelDriver) -> Option<usize> {
    match model {
        ModelDriver::D1202 | ModelDriver::D1202C => Some(D1202_LDAC),
        ModelDriver::A3035 => Some(A3035_LDAC),
        ModelDriver::A3040 => Some(A3040_LDAC),
        ModelDriver::A3062 => Some(A3062_LDAC),
        ModelDriver::A3936 => Some(A3936_LDAC),
        ModelDriver::A3952 => Some(A3952_LDAC),
        ModelDriver::A3953 => Some(A3953_LDAC),
        ModelDriver::A3954 => Some(A3954_LDAC),
        ModelDriver::A3957 => Some(A3957_LDAC),
        _ => None,
    }
}

/// A virtual device whose identity is outside the measured registry.
pub struct VirtualUnknownIdentity;

#[async_trait]
impl TransportProvider for VirtualUnknownIdentity {
    async fn connect(
        &self,
        _target: &ConnectTarget,
    ) -> Result<Box<dyn TransportLink>, TransportError> {
        let identity = encode_frame(
            Direction::Inbound,
            IDENTITY_COMMAND,
            b"04.3004.309999UNKNOWN00000",
        )
        .expect("valid unknown identity frame");
        let state = fixture_body(ModelDriver::A3954, A3954_STATE_REPLY);
        Ok(open_link(Some(Responder::read_only(identity, state))).0)
    }
}

/// A virtual A3954 that answers its state request with an unconfirmed layout.
pub struct VirtualIncompatibleA3954;

#[async_trait]
impl TransportProvider for VirtualIncompatibleA3954 {
    async fn connect(
        &self,
        _target: &ConnectTarget,
    ) -> Result<Box<dyn TransportLink>, TransportError> {
        let mut state = fixture_body(ModelDriver::A3954, A3954_STATE_REPLY);
        state.extend_from_slice(b"UNTRUSTED-STATE");
        Ok(open_link(Some(Responder::read_only(
            Bytes::from_static(A3954_IDENTITY_REPLY),
            state,
        )))
        .0)
    }
}

struct ReadOnlyResponder {
    identity: Bytes,
    state: Vec<u8>,
    decoder: FrameDecoder,
}

impl ReadOnlyResponder {
    fn new(identity: Bytes, state: Vec<u8>) -> Self {
        Self {
            identity,
            state,
            decoder: FrameDecoder::default(),
        }
    }

    fn reply(&mut self, chunk: &[u8]) -> Option<Bytes> {
        self.decoder.push(chunk);
        let mut replies = BytesMut::new();
        loop {
            let frame = match self.decoder.next_frame() {
                Ok(Some(frame)) => frame,
                Ok(None) => break,
                Err(_) => continue,
            };
            if frame.direction != Direction::Outbound {
                continue;
            }
            if frame.command == IDENTITY_COMMAND && frame.body.is_empty() {
                replies.extend_from_slice(&self.identity);
            } else if frame.command == STATE_COMMAND
                && frame.body.is_empty()
                && let Ok(state) = encode_frame(Direction::Inbound, STATE_COMMAND, &self.state)
            {
                replies.extend_from_slice(&state);
            }
        }
        (!replies.is_empty()).then(|| replies.freeze())
    }
}

fn identity_reply(model: ModelDriver) -> Option<&'static [u8]> {
    match model {
        // The Liberty 4 NC and P40i have no recorded identity response: their
        // state length and serial select the driver.
        ModelDriver::A3947
        | ModelDriver::A3955
        | ModelDriver::D1202
        | ModelDriver::D1202C
        | ModelDriver::D1301 => None,
        ModelDriver::A3909 => Some(A3909_IDENTITY_REPLY),
        ModelDriver::A3926 => Some(A3926_IDENTITY_REPLY),
        ModelDriver::A3930 => Some(A3930_IDENTITY_REPLY),
        ModelDriver::A3951 => Some(A3951_IDENTITY_REPLY),
        ModelDriver::A3031 => Some(A3031_IDENTITY_REPLY),
        ModelDriver::A3953 => Some(A3953_IDENTITY_REPLY),
        ModelDriver::A3954 => Some(A3954_IDENTITY_REPLY),
        ModelDriver::A3957 => Some(A3957_IDENTITY_REPLY),
        ModelDriver::A3004
        | ModelDriver::A3005
        | ModelDriver::A3027
        | ModelDriver::A3030
        | ModelDriver::A3028
        | ModelDriver::A3029
        | ModelDriver::A3033
        | ModelDriver::A3035
        | ModelDriver::A3040
        | ModelDriver::A3062
        | ModelDriver::A3116
        | ModelDriver::A3330
        | ModelDriver::A3388
        | ModelDriver::A3876
        | ModelDriver::A3931
        | ModelDriver::A3933
        | ModelDriver::A3935
        | ModelDriver::A3939
        | ModelDriver::A3936
        | ModelDriver::A3944
        | ModelDriver::A3945
        | ModelDriver::A3948
        | ModelDriver::A3949
        | ModelDriver::A3952
        | ModelDriver::A3959
        | ModelDriver::A3968
        | ModelDriver::D1101 => None,
    }
}

/// The raw `01 05` identity body of a model whose response is built from the
/// faker reference instead of a captured frame.
fn identity_body(model: ModelDriver) -> Option<&'static [u8]> {
    match model {
        ModelDriver::A3931 => Some(A3931_IDENTITY_BODY),
        ModelDriver::A3935 => Some(A3935_IDENTITY_BODY),
        _ => None,
    }
}

/// Builds the identity body of a paired model from its state fixture: the two
/// firmware strings and the synthetic serial.
fn paired_identity_body(state: &[u8]) -> Option<Vec<u8>> {
    let mut body = Vec::with_capacity(26);
    body.extend_from_slice(state.get(4..9)?);
    body.extend_from_slice(state.get(9..14)?);
    body.extend_from_slice(state.get(14..30)?);
    Some(body)
}

/// Body offset of one A3954 button action byte in the virtual state.
fn a3954_button_offset(button: FamilyButton) -> usize {
    let index = button.index();
    let main_count = A3954_BUTTONS_MAIN.end - A3954_BUTTONS_MAIN.start;
    if index < main_count {
        A3954_BUTTONS_MAIN.start + index
    } else {
        A3954_BUTTONS_SLIDE.start + index - main_count
    }
}

/// The wire button id of one A3954 button.
fn a3954_button_id(button: FamilyButton) -> u8 {
    match button {
        FamilyButton::LeftDoublePress | FamilyButton::RightDoublePress => 0,
        FamilyButton::LeftLongPress | FamilyButton::RightLongPress => 1,
        FamilyButton::LeftSinglePress | FamilyButton::RightSinglePress => 2,
        FamilyButton::LeftTriplePress | FamilyButton::RightTriplePress => 5,
        FamilyButton::LeftSlideUp | FamilyButton::RightSlideUp => 6,
        FamilyButton::LeftSlideDown | FamilyButton::RightSlideDown => 7,
    }
}

/// The action ids the A3954 registration offers for one button.
fn a3954_button_actions(button: FamilyButton) -> &'static [u8] {
    match button {
        FamilyButton::LeftSlideUp | FamilyButton::RightSlideUp => &[0],
        FamilyButton::LeftSlideDown | FamilyButton::RightSlideDown => &[1],
        _ => &[0, 1, 2, 3, 4, 5, 6],
    }
}

/// The peer records of the fixed A3954 pages, in device order.
/// The synthetic remembered peers the virtual D1202 family starts with.
///
/// The addresses and names are synthetic; the virtual device only proves the
/// conditional page read, the masking and the per-position actions.
fn d1202_peers() -> Vec<Vec<u8>> {
    let peers: [(u8, [u8; 6], &str); 2] = [
        (
            1,
            [0x02, 0x11, 0x22, 0x33, 0x44, 0x55],
            "Synthetic Peer One",
        ),
        (
            0,
            [0x02, 0x11, 0x22, 0x33, 0x44, 0x66],
            "Synthetic Peer Two",
        ),
    ];
    peers
        .into_iter()
        .map(|(connected, address, name)| {
            let mut record = Vec::with_capacity(8 + name.len());
            record.push((8 + name.len()) as u8);
            record.push(connected);
            record.extend_from_slice(&address);
            record.extend_from_slice(name.as_bytes());
            record
        })
        .collect()
}

fn initial_peers() -> Vec<Vec<u8>> {
    let mut peers = Vec::new();
    for frame in A3954_PEER_PAGES {
        let body = &frame[9..frame.len() - 1];
        let mut records = &body[2..];
        while !records.is_empty() {
            let length = usize::from(records[0]);
            if length == 0 || records.len() < length {
                break;
            }
            peers.push(records[..length].to_vec());
            records = &records[length..];
        }
    }
    peers
}

fn initial_state(model: ModelDriver) -> Arc<Mutex<Vec<u8>>> {
    let bytes = match model {
        ModelDriver::A3004 => fixture_body(model, A3004_STATE_REPLY),
        ModelDriver::A3005 => fixture_body(model, A3005_STATE_REPLY),
        ModelDriver::A3027 => fixture_body(model, A3027_STATE_REPLY),
        ModelDriver::A3030 => fixture_body(model, A3030_STATE_REPLY),
        ModelDriver::A3028 => A3028_STATE_BODY.to_vec(),
        ModelDriver::A3029 => A3029_STATE_BODY.to_vec(),
        ModelDriver::A3031 => fixture_body(model, A3031_STATE_REPLY),
        ModelDriver::A3033 => fixture_body(model, A3033_STATE_REPLY),
        ModelDriver::A3035 => fixture_body(model, A3035_STATE_REPLY),
        ModelDriver::A3040 => fixture_body(model, A3040_STATE_REPLY),
        ModelDriver::A3062 => fixture_body(model, A3062_MODE_REPLIES[2]),
        ModelDriver::D1301 => fixture_body(model, D1301_STATE_REPLY),
        ModelDriver::D1202 => fixture_body(model, D1202_STATE_REPLY),
        ModelDriver::D1202C => fixture_body(model, D1202C_STATE_REPLY),
        ModelDriver::A3116 => fixture_body(model, A3116_STATE_REPLY),
        ModelDriver::A3330 => fixture_body(model, A3330_STATE_REPLY),
        ModelDriver::A3388 => fixture_body(model, A3388_STATE_REPLY),
        ModelDriver::A3876 => fixture_body(model, A3876_STATE_REPLY),
        ModelDriver::A3909 => fixture_body(model, A3909_STATE_REPLY),
        ModelDriver::A3926 => fixture_body(model, A3926_STATE_REPLY),
        ModelDriver::A3930 => fixture_body(model, A3930_STATE_REPLY),
        ModelDriver::A3931 | ModelDriver::A3935 => {
            debug_assert_eq!(A3931_STATE_BODY.len(), A3931_STATE_LENGTH);
            A3931_STATE_BODY.to_vec()
        }
        ModelDriver::A3933 => {
            debug_assert_eq!(A3933_STATE_BODY.len(), A3933_STATE_LENGTH);
            A3933_STATE_BODY.to_vec()
        }
        ModelDriver::A3939 => {
            debug_assert_eq!(A3939_STATE_BODY.len(), A3933_STATE_LENGTH);
            A3939_STATE_BODY.to_vec()
        }
        ModelDriver::A3936 => fixture_body(model, A3936_STATE_REPLY),
        ModelDriver::A3944 => fixture_body(model, A3944_STATE_REPLY),
        ModelDriver::A3945 => fixture_body(model, A3945_STATE_REPLY),
        ModelDriver::A3948 => fixture_body(model, A3948_STATE_REPLY),
        ModelDriver::A3947 => fixture_body(model, A3947_STATE_REPLY),
        ModelDriver::A3955 => fixture_body(model, A3955_STATE_REPLY),
        ModelDriver::A3949 => fixture_body(model, A3949_STATE_REPLY),
        ModelDriver::A3951 => fixture_body(model, A3951_STATE_REPLY),
        ModelDriver::A3952 => fixture_body(model, A3952_STATE_REPLY),
        ModelDriver::A3953 => fixture_body(model, A3953_STATE_REPLY),
        ModelDriver::A3954 => fixture_body(model, A3954_STATE_REPLY),
        ModelDriver::A3957 => fixture_body(model, A3957_STATE_REPLY),
        ModelDriver::A3959 => fixture_body(model, A3959_STATE_REPLY),
        ModelDriver::A3968 => fixture_body(model, A3968_STATE_REPLY),
        ModelDriver::D1101 => fixture_body(model, D1101_STATE_REPLY),
    };
    Arc::new(Mutex::new(bytes))
}

/// The LDAC flag reported by the fixture of a model that reads it.
fn initial_ldac(model: ModelDriver) -> bool {
    match model {
        ModelDriver::A3930 => fixture_ldac(A3930_LDAC_REPLY),
        ModelDriver::A3951 => fixture_ldac(A3951_LDAC_REPLY),
        _ => false,
    }
}

fn fixture_ldac(bytes: &[u8]) -> bool {
    let mut decoder = FrameDecoder::default();
    decoder.push(bytes);
    let frame = decoder
        .next_frame()
        .expect("valid virtual LDAC fixture")
        .expect("complete virtual LDAC fixture");
    assert_eq!(frame.command, LDAC_STATE_COMMAND);
    assert_eq!(frame.direction, Direction::Inbound);
    matches!(frame.body.as_ref(), [1])
}

fn fixture_body(model: ModelDriver, bytes: &[u8]) -> Vec<u8> {
    let mut decoder = FrameDecoder::new(model.framing());
    decoder.push(bytes);
    let state = decoder
        .next_frame()
        .expect("valid virtual state fixture")
        .expect("complete virtual state fixture");
    assert_eq!(state.command, model.state_command());
    assert_eq!(state.direction, Direction::Inbound);
    state.body.to_vec()
}

/// Extracts the body of a published inbound frame with an expected command.
fn fixture_frame_body(bytes: &[u8], command: [u8; 2]) -> Vec<u8> {
    let mut decoder = FrameDecoder::default();
    decoder.push(bytes);
    let frame = decoder
        .next_frame()
        .expect("valid virtual reply fixture")
        .expect("complete virtual reply fixture");
    assert_eq!(frame.command, command);
    assert_eq!(frame.direction, Direction::Inbound);
    frame.body.to_vec()
}

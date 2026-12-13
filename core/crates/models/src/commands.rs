//! Wire commands and button-action tables shared by the model drivers.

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
pub const A3909_BUTTON_ACTIONS: [u8; 5] = [0, 1, 2, 3, 5];
/// `COMMON_ACTIONS` of the shared button module: every registered action except
/// the gaming mode, which is split off by the A3926 and A3951 registrations.
pub const COMMON_BUTTON_ACTIONS: [u8; 7] = [0, 1, 2, 3, 4, 5, 6];
/// `COMMON_ACTIONS_WITHOUT_SOUND_MODES`, the table of the A3930 registration.
pub const COMMON_BUTTON_ACTIONS_WITHOUT_SOUND_MODES: [u8; 6] = [0, 1, 2, 3, 5, 6];
/// `COMMON_ACTIONS_MINIMAL` of the shared button module, the table the D1202
/// registration offers for single presses.
pub const D1202_SINGLE_BUTTON_ACTIONS: [u8; 5] = [0, 1, 2, 3, 6];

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

/// Write the A3957-specific sound leak compensation flag.
pub const A3957_SOUND_LEAK_COMPENSATION_COMMAND: [u8; 2] = [0x10, 0x86];

/// Write the A3953 ambient sound mode prompt flag.
pub const AMBIENT_SOUND_PROMPT_COMMAND: [u8; 2] = [0x10, 0x83];

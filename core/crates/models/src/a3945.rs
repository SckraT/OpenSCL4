use crate::{
    DeviceState, EQUALIZER_BANDS, EqualizerSetting, FamilyButton, FamilyButtonConfiguration,
    FamilyButtonStatus, ModelDriver, ModelError, RedactedSerial, a3944_family as family,
    host_device,
};

/// Body bytes documented by the A3945 state parser.
pub const STATE_LENGTH: usize = 72;
/// Body offsets of the equalizer preset id in the measured layout.
pub const A3945_EQUALIZER_PRESET: std::ops::Range<usize> = 32..34;
/// Body offsets of the first equalizer channel in the measured layout.
pub const A3945_EQUALIZER_LEFT_BANDS: std::ops::Range<usize> = 34..44;
/// Body offsets of the second equalizer channel in the measured layout.
pub const A3945_EQUALIZER_RIGHT_BANDS: std::ops::Range<usize> = 44..54;
/// Body offsets of the six button entries in the measured layout.
pub const A3945_BUTTONS: std::ops::Range<usize> = 54..66;
/// Body offset of the touch-tone flag in the measured layout.
pub const A3945_TOUCH_TONE: usize = 66;

/// Parse order of the button entries in the measured state.
const BUTTON_ORDER: [FamilyButton; 6] = [
    FamilyButton::LeftDoublePress,
    FamilyButton::LeftLongPress,
    FamilyButton::RightDoublePress,
    FamilyButton::RightLongPress,
    FamilyButton::LeftSinglePress,
    FamilyButton::RightSinglePress,
];
/// Entry positions whose press kind uses a single action id instead of the
/// TWS low-bits pair. The legacy registration lists the single presses last.
const SINGLE_PRESS_ENTRIES: std::ops::Range<usize> = 4..6;
const BUTTON_ENTRY_LENGTH: usize = 2;

/// Body offset of the gaming-mode flag in the measured layout.
pub const A3945_GAMING_MODE: usize = 68;
/// Body offset of the wearing-detection flag in the measured layout.
pub const A3945_WEARING_DETECTION: usize = 67;
const CASE_BATTERY: usize = 69;
const EQUALIZER_CHANNELS: usize = 2;
/// Length of the two-channel equalizer write body.
const EQUALIZER_WRITE_LENGTH: usize = 2 + EQUALIZER_BANDS * EQUALIZER_CHANNELS;

/// Reads the model-specific serial from the state layout.
pub fn state_serial(body: &[u8]) -> Result<RedactedSerial<'_>, ModelError> {
    family::state_serial(body, STATE_LENGTH)
}

/// Whether the body is the complete measured A3945 state.
pub fn has_confirmed_layout(body: &[u8]) -> bool {
    body.len() == STATE_LENGTH
}

pub fn decode_state(body: &[u8]) -> Result<DeviceState, ModelError> {
    let (equalizer_left, equalizer_right) = equalizer_settings(body);
    let state = family::common_state(ModelDriver::A3945, body, STATE_LENGTH, Some(CASE_BATTERY))?;
    Ok(DeviceState {
        equalizer: equalizer_left.or(equalizer_right),
        equalizer_left,
        equalizer_right,
        host_device: host_device(body),
        family_buttons: buttons(body),
        touch_tone: family::optional_flag(body, A3945_TOUCH_TONE),
        wearing_detection: family::optional_flag(body, A3945_WEARING_DETECTION),
        gaming_mode: family::optional_flag(body, A3945_GAMING_MODE),
        ..state
    })
}

/// Reads the two channel curves the measured state carries separately.
///
/// A channel whose band block starts with the absent marker reports no curve.
/// The public [`DeviceState::equalizer`] keeps the first confirmed channel.
fn equalizer_settings(body: &[u8]) -> (Option<EqualizerSetting>, Option<EqualizerSetting>) {
    let Some(preset_id) = family::equalizer_preset(body, A3945_EQUALIZER_PRESET) else {
        return (None, None);
    };
    let left = body
        .get(A3945_EQUALIZER_LEFT_BANDS)
        .and_then(|bands| family::equalizer_channel(preset_id, bands));
    let right = body
        .get(A3945_EQUALIZER_RIGHT_BANDS)
        .and_then(|bands| family::equalizer_channel(preset_id, bands));
    (left, right)
}

/// Reads the six button entries in their measured parse order.
///
/// The double and long presses use the TWS low-bits action pair; the two single
/// presses use one action id, matching the legacy registration.
fn buttons(body: &[u8]) -> Option<FamilyButtonConfiguration> {
    let entries: [u8; 6 * BUTTON_ENTRY_LENGTH] = body.get(A3945_BUTTONS)?.try_into().ok()?;
    let mut configuration = FamilyButtonConfiguration::new();
    for (index, button) in BUTTON_ORDER.iter().enumerate() {
        let enabled = entries[index * BUTTON_ENTRY_LENGTH] == 1;
        let action = entries[index * BUTTON_ENTRY_LENGTH + 1];
        let status = if SINGLE_PRESS_ENTRIES.contains(&index) {
            FamilyButtonStatus {
                enabled: Some(enabled),
                tws_enabled: None,
                connected_action: action,
                disconnected_action: action,
            }
        } else {
            FamilyButtonStatus::tws_low_bits(Some(enabled), action)
        };
        configuration.set(*button, status);
    }
    Some(configuration)
}

/// Builds the legacy `02 81` equalizer write: the preset followed by the
/// requested curve twice, once for each channel.
pub fn equalizer_write_body(
    setting: EqualizerSetting,
    state: &[u8],
) -> Result<Vec<u8>, ModelError> {
    family::tws_equalizer_state(state, STATE_LENGTH)?;
    if !setting.is_writable() {
        return Err(ModelError::InvalidEqualizerWrite);
    }
    let curve: [u8; EQUALIZER_BANDS] = setting.volume_adjustments.map(EqualizerSetting::band_byte);
    let mut body = Vec::with_capacity(EQUALIZER_WRITE_LENGTH);
    body.extend_from_slice(&setting.preset_id.to_le_bytes());
    for _ in 0..EQUALIZER_CHANNELS {
        body.extend_from_slice(&curve);
    }
    debug_assert_eq!(body.len(), EQUALIZER_WRITE_LENGTH);
    Ok(body)
}

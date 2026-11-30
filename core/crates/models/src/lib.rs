//! Model drivers for the device pilot.

#![forbid(unsafe_code)]

use std::fmt;

mod a3028;
mod a3062;
mod a3944;
mod a3945;
mod a3948;
mod a3949;
mod a3959;
mod drc;
pub mod registry;

pub use a3028::{
    A3028_AUTO_POWER_OFF, A3028_EQUALIZER_BANDS, A3028_EQUALIZER_COMMAND, A3028_EQUALIZER_PRESET,
    A3028_SOUND_MODE_FIELDS, AUTO_POWER_OFF_DURATION_COUNT,
};
pub use a3062::{A3062_EQUALIZER_BANDS, A3062_EQUALIZER_PRESET, A3062_SOUND_MODE_FIELDS};
pub use a3944::{
    A3944_BUTTON_COUNT, A3944_BUTTONS, A3944_EQUALIZER_BANDS, A3944_EQUALIZER_PRESET,
    A3944_TOUCH_TONE,
};
pub use a3945::{
    A3945_BUTTONS, A3945_EQUALIZER_LEFT_BANDS, A3945_EQUALIZER_PRESET, A3945_EQUALIZER_RIGHT_BANDS,
    A3945_GAMING_MODE, A3945_TOUCH_TONE, A3945_WEARING_DETECTION,
};
pub use a3948::{A3948_BUTTONS, A3948_EQUALIZER_BANDS, A3948_EQUALIZER_PRESET, A3948_TOUCH_TONE};
pub use a3949::A3949_GAMING_MODE;
pub use a3959::{
    A3959_AUTO_POWER_OFF, A3959_BUTTONS, A3959_EQUALIZER_BANDS, A3959_EQUALIZER_PRESET,
    A3959_GAMING_MODE, A3959_SOUND_MODE_FIELDS, A3959_TOUCH_TONE, A3959MultiScene,
    A3959NoiseCancelingMode, A3959SoundModeSetting, A3959SoundModes,
};

/// Probe for the firmware versions and the device identifier.
pub const IDENTITY_COMMAND: [u8; 2] = [0x01, 0x05];

/// Read the state of a device using the common state command.
pub const STATE_COMMAND: [u8; 2] = [0x01, 0x01];

/// Write the selected driver's sound-mode controls.
pub const SOUND_MODE_COMMAND: [u8; 2] = [0x06, 0x81];

/// Write the equalizer curve together with the hear-id controls that gate it.
pub const EQUALIZER_COMMAND: [u8; 2] = [0x03, 0x87];

/// Write the A3949 gaming-mode flag.
pub const GAMING_MODE_COMMAND: [u8; 2] = [0x01, 0x87];

/// Write the auto power off value of a model that reports its extra fields.
pub const AUTO_POWER_OFF_COMMAND: [u8; 2] = [0x01, 0x86];

/// Write the touch-tone flag of the family's shared layout.
pub const TOUCH_TONE_COMMAND: [u8; 2] = [0x01, 0x83];

/// Write one button action byte of the family's shared layout.
pub const BUTTON_COMMAND: [u8; 2] = [0x04, 0x81];

/// Reset every button action to the device defaults.
pub const BUTTON_RESET_COMMAND: [u8; 2] = [0x04, 0x82];

/// Write the wearing-detection flag of the family's shared layout.
pub const WEARING_DETECTION_COMMAND: [u8; 2] = [0x01, 0x81];

/// Action byte of a disabled button in the TWS low-bits encoding.
pub const DISABLED_ACTION: u8 = 0x0F;

const A3954_STATE_LENGTH: usize = 165;
const A3954_CASE_BATTERY: usize = 37;
const A3954_SOUND_MODE: usize = 125;

/// A driver selected from a checked identity response.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ModelDriver {
    /// Soundcore Q30 / Life Q30 (A3028).
    A3028,
    /// Soundcore Life Tune (A3029).
    A3029,
    /// Soundcore Space One Pro.
    A3062,
    /// Soundcore Life P2 Mini.
    A3944,
    /// Soundcore Life Note 3S.
    A3945,
    /// Soundcore A20i.
    A3948,
    /// Soundcore P20i, P25i and R50i.
    A3949,
    /// Soundcore Liberty 4 Pro.
    A3954,
    /// Soundcore P30i.
    A3959,
}

impl ModelDriver {
    /// Selects a driver from a validated identity response.
    pub fn identify(body: &[u8]) -> Result<Self, ModelError> {
        registry::identify_identity(body)
    }

    /// Operations implemented in the new session for this model.
    pub const fn capabilities(self) -> Capabilities {
        Capabilities {
            positioned_sound_mode_write: matches!(self, Self::A3954),
            ambient_sound_mode_write: matches!(
                self,
                Self::A3028 | Self::A3029 | Self::A3062 | Self::A3959
            ),
            equalizer_write: matches!(
                self,
                Self::A3028
                    | Self::A3029
                    | Self::A3062
                    | Self::A3944
                    | Self::A3945
                    | Self::A3948
                    | Self::A3959
            ),
            gaming_mode_write: matches!(self, Self::A3945 | Self::A3949 | Self::A3959),
            auto_power_off_write: matches!(self, Self::A3028 | Self::A3029 | Self::A3959),
            touch_tone_write: matches!(self, Self::A3944 | Self::A3945 | Self::A3948 | Self::A3959),
            // The A3945 legacy registration is the enabled-flag variant that can
            // need a second `04 83` frame; its button write stays blocked.
            button_configuration_write: matches!(self, Self::A3944 | Self::A3948 | Self::A3959),
            // The legacy reset-button registration is absent from the A3944
            // driver and present on the other three family registrations.
            button_reset: matches!(self, Self::A3945 | Self::A3948 | Self::A3959),
            // Only the A3945 registration mounts the shared flag module.
            wearing_detection_write: matches!(self, Self::A3945),
        }
    }

    /// Returns the stable model code.
    pub const fn code(self) -> &'static str {
        match self {
            Self::A3028 => "A3028",
            Self::A3029 => "A3029",
            Self::A3062 => "A3062",
            Self::A3944 => "A3944",
            Self::A3945 => "A3945",
            Self::A3948 => "A3948",
            Self::A3949 => "A3949",
            Self::A3954 => "A3954",
            Self::A3959 => "A3959",
        }
    }

    /// Returns the request and reply command for the initial state.
    pub const fn state_command(self) -> [u8; 2] {
        STATE_COMMAND
    }

    /// Number of equalizer bands carried in the model's curve.
    pub const fn equalizer_bands(self) -> usize {
        match self {
            Self::A3028 | Self::A3029 => a3028::EQUALIZER_BAND_COUNT,
            Self::A3062
            | Self::A3944
            | Self::A3945
            | Self::A3948
            | Self::A3949
            | Self::A3954
            | Self::A3959 => EQUALIZER_BANDS,
        }
    }

    /// The wire command for the model's equalizer write.
    pub const fn equalizer_command(self) -> [u8; 2] {
        match self {
            Self::A3028 | Self::A3029 | Self::A3945 => [0x02, 0x81],
            Self::A3944 | Self::A3948 | Self::A3959 => [0x02, 0x83],
            Self::A3062 | Self::A3949 | Self::A3954 => EQUALIZER_COMMAND,
        }
    }

    /// Number of entries in the model's auto power off duration table.
    pub const fn auto_power_off_duration_count(self) -> u8 {
        match self {
            Self::A3028 | Self::A3029 => a3028::AUTO_POWER_OFF_DURATION_COUNT,
            Self::A3959 => a3959::AUTO_POWER_OFF_DURATION_COUNT,
            Self::A3062 | Self::A3944 | Self::A3945 | Self::A3948 | Self::A3949 | Self::A3954 => 0,
        }
    }

    /// Whether the shared curve fits this model's wire and write format.
    pub fn equalizer_is_writable(self, setting: EqualizerSetting) -> bool {
        self.capabilities().equalizer_write
            && setting.is_writable()
            && setting.volume_adjustments[self.equalizer_bands()..]
                .iter()
                .all(|gain| *gain == 0)
    }

    /// The equalizer channels a fresh read-back must report after writing `setting`.
    ///
    /// The A3945 register writes the curve into two channels and its state
    /// reports both separately. The A3944, A3948 and A3959 layouts report one
    /// curve that the driver writes once. Every other driver confirms through
    /// the single decoded curve.
    pub fn equalizer_expected_state(self, setting: EqualizerSetting) -> StereoEqualizer {
        match self {
            Self::A3945 => StereoEqualizer {
                left: Some(setting),
                right: Some(setting),
            },
            Self::A3944 | Self::A3948 | Self::A3959 => StereoEqualizer {
                left: Some(setting),
                right: None,
            },
            _ => StereoEqualizer {
                left: None,
                right: None,
            },
        }
    }

    /// Whether the model's state reports the button, so a write can be confirmed.
    pub const fn button_supported(self, button: Button) -> bool {
        match self {
            Self::A3944 | Self::A3945 | Self::A3948 => matches!(
                button,
                Button::LeftSinglePress
                    | Button::RightSinglePress
                    | Button::LeftDoublePress
                    | Button::RightDoublePress
                    | Button::LeftLongPress
                    | Button::RightLongPress
            ),
            Self::A3959 => true,
            _ => false,
        }
    }

    /// The wire button id of this press kind for a model that writes buttons.
    pub const fn button_wire_id(self, button: Button) -> Option<u8> {
        if !self.button_supported(button) {
            return None;
        }
        match button {
            Button::LeftDoublePress | Button::RightDoublePress => Some(0),
            Button::LeftLongPress | Button::RightLongPress => Some(1),
            Button::LeftSinglePress | Button::RightSinglePress => Some(2),
            Button::LeftTriplePress | Button::RightTriplePress => Some(5),
        }
    }

    /// The action ids the model's legacy registration offers for this button.
    ///
    /// The A3944 and A3948 register `COMMON_ACTIONS_WITHOUT_SOUND_MODES`; the
    /// A3959 registers `COMMON_ACTIONS`, which also offers the ambient mode.
    pub fn button_actions(self, button: Button) -> Option<&'static [u8]> {
        if !self.button_supported(button) {
            return None;
        }
        match self {
            Self::A3959 => Some(&[0, 1, 2, 3, 4, 5, 6]),
            Self::A3944 | Self::A3948 => Some(&[0, 1, 2, 3, 5, 6]),
            _ => None,
        }
    }

    /// Decodes the state response for the selected model.
    pub fn decode_state(self, body: &[u8]) -> Result<DeviceState, ModelError> {
        match self {
            Self::A3028 | Self::A3029 => a3028::decode_state(self, body),
            Self::A3062 => a3062::decode_state(body),
            Self::A3944 => a3944::decode_state(body),
            Self::A3945 => a3945::decode_state(body),
            Self::A3948 => a3948::decode_state(body),
            Self::A3949 => a3949::decode_state(body),
            Self::A3954 => self.decode_a3954_state(body),
            Self::A3959 => a3959::decode_state(body),
        }
    }

    /// Decodes a state response only when it has this pilot's measured layout.
    ///
    /// The general decoder accepts trailing data for diagnostics and future
    /// layouts; a write is admitted only from the confirmed state formats. An
    /// A3954 state also needs the measured serial evidence used for redaction,
    /// and the A3028 family and the dual-state models need the serial that
    /// selects their public code.
    pub fn decode_confirmed_state(self, body: &[u8]) -> Option<DeviceState> {
        let layout_matches = match self {
            Self::A3028 | Self::A3029 => a3028::has_confirmed_layout(body),
            Self::A3062 => body.len() == a3062::STATE_LENGTH,
            Self::A3944 => a3944::has_confirmed_layout(body),
            Self::A3945 => a3945::has_confirmed_layout(body),
            Self::A3948 => a3948::has_confirmed_layout(body),
            Self::A3949 => body.len() == a3949::STATE_LENGTH,
            Self::A3954 => body.len() == A3954_STATE_LENGTH,
            Self::A3959 => a3959::has_confirmed_layout(body),
        };
        let serial_matches = match self {
            Self::A3028 | Self::A3029 => {
                a3028::state_serial(body).is_ok_and(|serial| serial.identifies(self))
            }
            Self::A3944 => a3944::state_serial(body).is_ok_and(|serial| serial.identifies(self)),
            Self::A3945 => a3945::state_serial(body).is_ok_and(|serial| serial.identifies(self)),
            Self::A3948 => a3948::state_serial(body).is_ok_and(|serial| serial.identifies(self)),
            Self::A3954 => a3954_state_serial_is_recognized(body),
            Self::A3959 => a3959::state_serial(body).is_ok_and(|serial| serial.identifies(self)),
            Self::A3062 | Self::A3949 => true,
        };
        (layout_matches && serial_matches)
            .then(|| self.decode_state(body).ok())
            .flatten()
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
        let sound_mode = SoundMode::decode(body[A3954_SOUND_MODE])?;
        Ok(DeviceState {
            model: self,
            battery,
            sound_mode: Some(sound_mode),
            sound_mode_controls: Some(SoundModeControls::A3954(A3954SoundModeControls {
                position: body[A3954_SOUND_MODE + 1],
                airplane_mode: body[A3954_SOUND_MODE + 2],
                wind_noise_suppression: body[A3954_SOUND_MODE + 3] & 1 != 0,
            })),
            firmware_device: None,
            equalizer: None,
            equalizer_left: None,
            equalizer_right: None,
            tws_connected: None,
            buttons: None,
            touch_tone: None,
            wearing_detection: None,
            gaming_mode: None,
            auto_power_off: None,
            firmware_left: FirmwareVersion::parse(&body[6..11])?,
            firmware_right: FirmwareVersion::parse(&body[11..16])?,
        })
    }

    /// Builds the driver's measured equalizer write body from a fresh state response.
    ///
    /// The write echoes the state's hear-id fields with hear-id disabled, so the
    /// requested curve is the one in effect. The A3028 family writes only its
    /// eight bands and has no hear-id block. The A3944, A3948 and A3959 writes
    /// append the legacy DRC copy of the curve, and the two-channel models
    /// repeat the curve once per channel. A model whose legacy TWS module
    /// refuses equalizer writes while the earbuds are disconnected reports
    /// [`ModelError::InvalidEqualizerWrite`].
    pub fn equalizer_write_body(
        self,
        setting: EqualizerSetting,
        state: &[u8],
    ) -> Result<Vec<u8>, ModelError> {
        match self {
            Self::A3028 | Self::A3029 => a3028::equalizer_write_body(setting, state),
            Self::A3062 => a3062::equalizer_write_body(setting, state),
            Self::A3944 => a3944::equalizer_write_body(setting, state),
            Self::A3945 => a3945::equalizer_write_body(setting, state),
            Self::A3948 => a3948::equalizer_write_body(setting, state),
            Self::A3959 => a3959::equalizer_write_body(setting, state),
            Self::A3949 | Self::A3954 => Err(ModelError::InvalidEqualizerWrite),
        }
    }
}

/// Implemented operations exposed by a model driver.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Capabilities {
    /// The session can confirm writes of the sound mode and its scale position.
    pub positioned_sound_mode_write: bool,
    /// The session can confirm writes of the ambient mode without a scale position.
    pub ambient_sound_mode_write: bool,
    /// The session can confirm writes of the equalizer curve.
    pub equalizer_write: bool,
    /// The session can confirm writes of the gaming-mode flag.
    pub gaming_mode_write: bool,
    /// The session can confirm writes of the auto power off value.
    pub auto_power_off_write: bool,
    /// The session can confirm writes of the touch-tone flag.
    pub touch_tone_write: bool,
    /// The session can confirm writes of one button's action.
    pub button_configuration_write: bool,
    /// The session can send the legacy reset-buttons action, confirmed by its
    /// acknowledgement.
    pub button_reset: bool,
    /// The session can confirm writes of the wearing-detection flag.
    pub wearing_detection_write: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SoundModeControls {
    A3028([u8; 3]),
    A3062([u8; 5]),
    A3954(A3954SoundModeControls),
    A3959(a3959::A3959SoundModes),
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
    /// Current sound mode, if the device reports one for the pilot.
    pub sound_mode: Option<SoundMode>,
    sound_mode_controls: Option<SoundModeControls>,
    /// The reported equalizer curve, if the model's state response carries one.
    ///
    /// This is the first confirmed channel, kept as the single public curve for
    /// clients. A write is confirmed against [`Self::equalizer_left`] and
    /// [`Self::equalizer_right`].
    pub equalizer: Option<EqualizerSetting>,
    /// The first equalizer channel, when the driver reports its channels.
    pub equalizer_left: Option<EqualizerSetting>,
    /// The second equalizer channel, when the driver reports it separately.
    pub equalizer_right: Option<EqualizerSetting>,
    /// Whether the earbuds report that they are connected to each other.
    ///
    /// `None` when the model does not report a TWS status. The shared client
    /// availability rules hide the equalizer while this is `Some(false)`.
    pub tws_connected: Option<bool>,
    /// The reported button entries, when the model's state carries them.
    pub buttons: Option<ButtonConfiguration>,
    /// Whether the touch-tone flag is on, when the model reports it.
    pub touch_tone: Option<bool>,
    /// Whether wearing detection is on, when the model reports the flag.
    ///
    /// `None` when the model does not report it or the byte is not a
    /// recognized boolean; an unknown byte cannot confirm a write.
    pub wearing_detection: Option<bool>,
    /// Whether gaming mode is on, when the device reports a recognized flag.
    pub gaming_mode: Option<bool>,
    /// The reported auto power off value, when the state carries extra fields.
    pub auto_power_off: Option<AutoPowerOff>,
    /// The firmware of a device with a single battery, if reported.
    pub firmware_device: Option<FirmwareVersion>,
    /// Left earbud firmware, if reported.
    pub firmware_left: Option<FirmwareVersion>,
    /// Right earbud firmware, if reported.
    pub firmware_right: Option<FirmwareVersion>,
}

impl DeviceState {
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

    /// Builds an ambient-mode write from the latest measured A3062 controls.
    pub fn ambient_sound_mode_write(self, mode: SoundMode) -> Result<[u8; 6], ModelError> {
        let Some(SoundModeControls::A3062(controls)) = self.sound_mode_controls else {
            return Err(ModelError::InvalidSoundModeWrite);
        };
        a3062::ambient_sound_mode_write(mode, controls)
    }

    /// Builds an ambient-mode write from the latest A3028/A3029 controls.
    pub fn family_sound_mode_write(self, mode: SoundMode) -> Result<[u8; 4], ModelError> {
        let Some(SoundModeControls::A3028(controls)) = self.sound_mode_controls else {
            return Err(ModelError::InvalidSoundModeWrite);
        };
        a3028::sound_mode_write(mode, controls)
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
    pub fn a3959_submode_write(
        self,
        setting: A3959SoundModeSetting,
    ) -> Result<[u8; 7], ModelError> {
        if self.model != ModelDriver::A3959 {
            return Err(ModelError::InvalidSoundModeWrite);
        }
        let modes = self
            .a3959_sound_modes()
            .ok_or(ModelError::InvalidSoundModeWrite)?;
        let ambient = self.sound_mode.ok_or(ModelError::InvalidSoundModeWrite)?;
        modes.with_change(setting, ambient)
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

    /// Builds a gaming-mode write for a device that reports the measured flag.
    pub fn gaming_mode_write(self, enabled: bool) -> Result<[u8; 1], ModelError> {
        if !self.model.capabilities().gaming_mode_write || self.gaming_mode.is_none() {
            return Err(ModelError::InvalidGamingModeWrite);
        }
        Ok([u8::from(enabled)])
    }

    /// Whether a fresh read-back can confirm an equalizer write.
    ///
    /// The shared client availability rules hide the equalizer while only one
    /// earbud is connected, so the session refuses the write rather than sending
    /// a curve the device ignores. A model that does not report its TWS status is
    /// always available.
    pub fn equalizer_write_available(self) -> bool {
        self.model.capabilities().equalizer_write && self.tws_connected != Some(false)
    }

    /// Whether the state reports every equalizer channel a write expects.
    ///
    /// A stereo write cannot be confirmed by a state that omits one of the
    /// channels it changes.
    pub fn reports_equalizer_channels(self, expected: StereoEqualizer) -> bool {
        expected.left.is_none_or(|_| self.equalizer_left.is_some())
            && expected
                .right
                .is_none_or(|_| self.equalizer_right.is_some())
    }

    /// Builds one-button write for a model whose registration uses the disabled
    /// action byte, once the state can confirm it.
    ///
    /// The legacy state modifier updates the half of the action byte that the
    /// current TWS status selects and keeps the other half. A disabled button
    /// also changes its enabled state, which the legacy writes with a second
    /// `04 83` frame; the one-write session contract cannot confirm that, so the
    /// case stays typed. The enabled state comes from the reported flag or, for
    /// a layout whose registration ignores the flag, from the disabled action
    /// nibble.
    pub fn button_write(
        self,
        button: Button,
        action: Option<u8>,
    ) -> Result<ButtonWrite, ModelError> {
        if !self.model.capabilities().button_configuration_write {
            return Err(ModelError::InvalidButtonWrite);
        }
        let tws_connected = self.tws_connected.ok_or(ModelError::InvalidButtonWrite)?;
        let Some(actions) = self.model.button_actions(button) else {
            return Err(ModelError::InvalidButtonWrite);
        };
        if action.is_some_and(|action| !actions.contains(&action)) {
            return Err(ModelError::InvalidButtonWrite);
        }
        let status = self
            .buttons
            .and_then(|buttons| buttons.status(button))
            .ok_or(ModelError::InvalidButtonWrite)?;
        if status.is_disabled(tws_connected) {
            // Enabling the button additionally changes its enabled state, which
            // needs a second `04 83` frame.
            return Err(ModelError::ButtonUnavailable);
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
        Ok(ButtonWrite {
            body: vec![
                button.side(),
                wire_id,
                (disconnected_action << 4) | connected_action,
            ],
            expected: ButtonExpectation {
                button,
                tws_connected,
                enabled: status.enabled,
                action: Some(requested),
            },
        })
    }

    /// Whether a fresh state reports the button's expected action.
    ///
    /// The write resolved the changed action half from the fresh state it was
    /// encoded with, so the read-back compares that saved half. A reply that
    /// reports another TWS status must not select the other half: the two halves
    /// can carry different actions and the untouched one may already match. A
    /// layout that ignores the legacy enabled flag reports no flag, so its
    /// read-back is confirmed by the action alone; a reported flag must still
    /// match.
    pub fn button_write_matches(self, expected: ButtonExpectation) -> bool {
        let Some(status) = self
            .buttons
            .and_then(|buttons| buttons.status(expected.button))
        else {
            return false;
        };
        expected
            .enabled
            .is_none_or(|enabled| status.enabled == Some(enabled))
            && expected
                .action
                .is_none_or(|action| status.action(expected.tws_connected) == action)
    }

    /// Builds a touch-tone write for a device that reports the measured flag.
    pub fn touch_tone_write(self, enabled: bool) -> Result<[u8; 1], ModelError> {
        if !self.model.capabilities().touch_tone_write || self.touch_tone.is_none() {
            return Err(ModelError::InvalidTouchToneWrite);
        }
        Ok([u8::from(enabled)])
    }

    /// Validates the legacy reset-buttons action before its empty frame is sent.
    ///
    /// The action has no measured post-reset state; its outcome is confirmed
    /// only by the device acknowledgement, so the state only gates the action.
    pub fn button_reset(self) -> Result<(), ModelError> {
        if !self.model.capabilities().button_reset || self.buttons.is_none() {
            return Err(ModelError::InvalidButtonReset);
        }
        Ok(())
    }

    /// Builds a wearing-detection write for a device that reports the flag.
    ///
    /// An unknown flag byte decodes as `None`; such a state refuses the write
    /// before any frame is sent.
    pub fn wearing_detection_write(self, enabled: bool) -> Result<[u8; 1], ModelError> {
        if !self.model.capabilities().wearing_detection_write || self.wearing_detection.is_none() {
            return Err(ModelError::InvalidWearingDetectionWrite);
        }
        Ok([u8::from(enabled)])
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
        let duration_count = self.model.auto_power_off_duration_count();
        let (body, expected) = match setting {
            AutoPowerOffSetting::Enabled(index) if index < duration_count => (
                [1, index],
                AutoPowerOff {
                    enabled: true,
                    duration: index,
                },
            ),
            AutoPowerOffSetting::Enabled(_) => return Err(ModelError::InvalidAutoPowerOffWrite),
            AutoPowerOffSetting::Disabled => (
                [0, current.duration],
                AutoPowerOff {
                    enabled: false,
                    duration: current.duration,
                },
            ),
        };
        Ok(AutoPowerOffWrite { body, expected })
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

    const fn wire(self) -> u8 {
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
        (gain - EQUALIZER_MIN_GAIN) as u8
    }

    /// Decodes one band gain from the measured wire scale.
    pub(crate) fn band_gain(byte: u8) -> i16 {
        i16::from(byte) + EQUALIZER_MIN_GAIN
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

/// One physical button whose action can be reassigned.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Button {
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
}

impl Button {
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
        }
    }

    /// The wire side byte: left is zero and right is one.
    pub const fn side(self) -> u8 {
        match self {
            Self::LeftSinglePress
            | Self::LeftDoublePress
            | Self::LeftTriplePress
            | Self::LeftLongPress => 0,
            Self::RightSinglePress
            | Self::RightDoublePress
            | Self::RightTriplePress
            | Self::RightLongPress => 1,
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
        }
    }
}

/// One button entry reported by a model's state.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ButtonStatus {
    /// The reported enabled flag, when the layout carries one.
    pub enabled: Option<bool>,
    /// The action id used while both earbuds are connected.
    pub connected_action: u8,
    /// The action id used while the earbuds are not connected together.
    pub disconnected_action: u8,
}

impl ButtonStatus {
    /// Splits a TWS low-bits action byte into its two halves.
    pub(crate) const fn tws_low_bits(enabled: Option<bool>, byte: u8) -> Self {
        Self {
            enabled,
            connected_action: byte & 0x0F,
            disconnected_action: byte >> 4,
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
        match self.enabled {
            Some(enabled) => !enabled,
            None => self.action(tws_connected) == DISABLED_ACTION,
        }
    }
}

/// The button entries a model's state reports, in canonical [`Button`] order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ButtonConfiguration {
    statuses: [Option<ButtonStatus>; 8],
}

impl ButtonConfiguration {
    /// An empty configuration; a model's decoder fills the entries it reports.
    pub(crate) fn new() -> Self {
        Self {
            statuses: [None; 8],
        }
    }

    /// Records one reported button entry.
    pub(crate) fn set(&mut self, button: Button, status: ButtonStatus) {
        self.statuses[button.index()] = Some(status);
    }

    /// The reported status of one button.
    pub const fn status(self, button: Button) -> Option<ButtonStatus> {
        self.statuses[button.index()]
    }
}

/// The value a fresh read-back must report for a button write.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ButtonExpectation {
    /// The button the write changed.
    pub button: Button,
    /// The TWS status that selected the changed action half when the write was
    /// resolved. A read-back does not re-select the half from its own status.
    pub tws_connected: bool,
    /// The enabled flag the write was resolved from, or `None` when the model's
    /// layout ignores the legacy flag. The write does not change the flag, so a
    /// read-back must report the same one when the layout decodes it.
    pub enabled: Option<bool>,
    /// The expected action id in the half the write changed.
    pub action: Option<u8>,
}

/// A resolved button write: its wire body and the value that confirms it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ButtonWrite {
    body: Vec<u8>,
    expected: ButtonExpectation,
}

impl ButtonWrite {
    /// The `04 81` body.
    pub fn body(&self) -> &[u8] {
        &self.body
    }

    /// The value a fresh state response must report for this write.
    pub const fn expected(&self) -> ButtonExpectation {
        self.expected
    }
}

/// Auto power off value reported by the optional extra fields of the A3028 family.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AutoPowerOff {
    /// Whether the device powers off after the selected idle duration.
    pub enabled: bool,
    /// Index into the family's half-hour duration table.
    pub duration: u8,
}

/// A requested auto power off change.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AutoPowerOffSetting {
    /// Enable auto power off with an index into the half-hour duration table.
    Enabled(u8),
    /// Disable auto power off and keep the device's previous duration index.
    Disabled,
}

/// The wire body and the value that confirms an auto power off write.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AutoPowerOffWrite {
    body: [u8; 2],
    expected: AutoPowerOff,
}

impl AutoPowerOffWrite {
    /// The `01 86` body.
    pub const fn body(self) -> [u8; 2] {
        self.body
    }

    /// The value a fresh state response must report for this write.
    pub const fn expected(self) -> AutoPowerOff {
        self.expected
    }
}

/// A validated firmware version in the device's two-part decimal format.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct FirmwareVersion {
    major: u8,
    minor: u8,
}

impl FirmwareVersion {
    /// Whether this version is at or above the given two-part decimal version.
    pub(crate) const fn at_least(self, major: u8, minor: u8) -> bool {
        self.major > major || (self.major == major && self.minor >= minor)
    }

    fn parse(bytes: &[u8]) -> Result<Option<Self>, ModelError> {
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
    /// The selected curve does not match the measured equalizer write format.
    #[error("unsupported device equalizer write")]
    InvalidEqualizerWrite,
    /// The confirmed state cannot confirm an equalizer write: one earbud is
    /// missing, or a channel the write changes is not reported.
    #[error("device equalizer state is unavailable for a write")]
    EqualizerUnavailable,
    /// The device does not report a writable touch-tone flag.
    #[error("unsupported device touch tone write")]
    InvalidTouchToneWrite,
    /// The selected button or action does not match the measured write format.
    #[error("unsupported device button write")]
    InvalidButtonWrite,
    /// The button's confirmed state needs a second frame the one-write session
    /// contract cannot confirm.
    #[error("device button state is unavailable for a one-write change")]
    ButtonUnavailable,
    /// The device does not support the button reset action.
    #[error("unsupported device button reset")]
    InvalidButtonReset,
    /// The device does not report a writable wearing-detection flag.
    #[error("unsupported device wearing detection write")]
    InvalidWearingDetectionWrite,
    /// The sub-mode needs the ordered legacy sound-mode migration sequence,
    /// which the one-command session contract cannot express.
    #[error("the {0} change needs the legacy ordered sound-mode migration")]
    AncSubmodeMigration(&'static str),
    /// The device does not report a writable gaming-mode flag.
    #[error("unsupported device gaming mode write")]
    InvalidGamingModeWrite,
    /// The device does not report a writable auto power off value.
    #[error("unsupported device auto power off write")]
    InvalidAutoPowerOffWrite,
    /// A firmware string does not follow the reported version format.
    #[error("invalid device firmware version")]
    InvalidFirmware,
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
                ModelDriver::A3954,
                include_bytes!("../../../data/a3954-pilot-state.bin").as_slice(),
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
}

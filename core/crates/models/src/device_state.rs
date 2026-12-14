//! The device state decoded from a state response.

use crate::{
    A3116_POWER_OFF_COMMAND, A3116_VOICE_PROMPT_COMMAND, A3116_VOLUME_COMMAND,
    A3959SoundModeSetting, A3959SoundModes, AirPressure, AmbientNoiseCancelingMode,
    AmbientSoundModeCycle, AmbientSoundModeCycleState, AmbientSoundModeCycleWrite, AutoPowerOff,
    AutoPowerOffSetting, AutoPowerOffWrite, BUTTON_CONFIGURATION_COMMAND, BUTTON_ENABLED_COMMAND,
    BatteryLevels, Button, ButtonAction, ButtonConfiguration, ButtonExpectation, ButtonWrite,
    ButtonWriteFrame, CaseFeatures, CaseLanguage, ColorfulLightsSetting, ColorfulLightsWrite,
    DISABLED_ACTION, DualButton, DualButtonConfiguration, DualButtonStatus, DualButtonWrite,
    EQUALIZER_BANDS, EQUALIZER_MAX_GAIN, EQUALIZER_MIN_GAIN, EasyChat, EqualizerSetting,
    ExtendedSoundModeSetting, ExtendedSoundModes, ExtendedSubmodeControls, FamilyButton,
    FamilyButtonConfiguration, FamilyButtonExpectation, FamilyButtonWrite, FirmwareVersion,
    Gesture, HostDevice, IdentityFirmware, ImmersiveExperience, ListeningMode,
    ManagedSoundModeField, ManagedSoundModeWrite, ModelDriver, ModelError, PairedButtonExpectation,
    PairedButtonTable, PairedButtonWrite, PairedState, SettingsSnapshot, SleepAudio, SoundMode,
    SoundModeControls, SoundModeSetting, SoundModeWrite, SpatialAudioCommand, SpatialAudioMode,
    SpatialAudioState, SpatialAudioWrite, StereoEqualizer, TransparencyMode, TwsStatus,
    VOICE_PROMPT_FLAG_COMMAND, VolumeBalanceWrite, a3004, a3028, a3035, a3040, a3062, a3116, a3936,
    a3947, a3951, a3952, a3953, a3954_spatial_audio_disable_body,
    a3954_spatial_audio_enable_command, a3955, a3957, a3959, a3968, clamp_custom_noise_canceling,
    d1202, dual, separate_identity,
};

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
    pub(crate) sound_mode_controls: Option<SoundModeControls>,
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

/// Encodes one band gain in the measured wire scale.
pub fn band_byte(gain: i16) -> u8 {
    (gain - EQUALIZER_MIN_GAIN) as u8
}

/// Decodes one band gain from the measured wire scale.
pub fn band_gain(byte: u8) -> i16 {
    i16::from(byte) + EQUALIZER_MIN_GAIN
}

/// Applies the A3035/A3040 dynamic range compression to a requested curve.
///
/// The legacy write sends the same curve through the compression before the
/// device applies it; the last two hidden bands keep the family defaults.
pub fn apply_drc(gains: [i16; EQUALIZER_BANDS]) -> [i16; EQUALIZER_BANDS] {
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

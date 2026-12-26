//! The device state decoded from a state response.

use crate::{
    A3116_POWER_OFF_COMMAND, A3116_VOICE_PROMPT_COMMAND, A3116_VOLUME_COMMAND, AirPressure,
    AmbientSoundModeCycle, AmbientSoundModeCycleState, AmbientSoundModeCycleWrite, AutoPowerOff,
    AutoPowerOffSetting, AutoPowerOffWrite, BUTTON_CONFIGURATION_COMMAND, BUTTON_ENABLED_COMMAND,
    BatteryLevels, Button, ButtonAction, ButtonConfiguration, ButtonExpectation, ButtonWrite,
    ButtonWriteFrame, CaseFeatures, CaseLanguage, ColorfulLightsSetting, ColorfulLightsWrite,
    DISABLED_ACTION, DualButton, DualButtonConfiguration, DualButtonStatus, DualButtonWrite,
    EQUALIZER_BANDS, EQUALIZER_MIN_GAIN, EasyChat, EqualizerSetting, ExtendedSoundModes,
    FamilyButton, FamilyButtonConfiguration, FamilyButtonExpectation, FamilyButtonWrite,
    FirmwareVersion, Gesture, HostDevice, IdentityFirmware, ImmersiveExperience, ListeningMode,
    ModelDriver, ModelError, PairedButtonExpectation, PairedButtonTable, PairedButtonWrite,
    PairedState, SettingsSnapshot, SleepAudio, SoundMode, SoundModeControls, SpatialAudioCommand,
    SpatialAudioMode, SpatialAudioState, SpatialAudioWrite, StereoEqualizer, TwsStatus,
    VOICE_PROMPT_FLAG_COMMAND, VolumeBalanceWrite, a3116, a3936, a3952, a3953,
    a3954_spatial_audio_disable_body, a3954_spatial_audio_enable_command, a3955, a3968, d1202,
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
    /// Returns a state with only the driver set and every reported field absent.
    ///
    /// Decoders start from this baseline and override the fields their response
    /// actually reports. An explicit `Some(false)`, a zero value, or a present
    /// block whose contents happen to be empty stays in the decoder instead of
    /// being folded into the baseline.
    pub(crate) fn empty(model: ModelDriver) -> Self {
        Self {
            model,
            battery: BatteryLevels {
                device: None,
                left: None,
                right: None,
                case: None,
            },
            battery_charging: None,
            battery_charging_left: None,
            battery_charging_right: None,
            volume: None,
            sound_mode: None,
            sound_mode_controls: None,
            equalizer: None,
            equalizer_left: None,
            equalizer_right: None,
            tws_connected: None,
            host_device: None,
            buttons: None,
            family_buttons: None,
            touch_tone: None,
            side_tone: None,
            tws_status: None,
            dual_buttons: None,
            ambient_sound_mode_cycle: None,
            gaming_mode: None,
            auto_power_off: None,
            case_features: None,
            spatial_audio: None,
            sound_leak_compensation: None,
            surround_sound: None,
            touch_lock: None,
            case_language: None,
            easy_chat: None,
            air_pressure: None,
            press_sensitivity: None,
            ldac: None,
            voice_prompt: None,
            wearing_detection: None,
            dual_connections: None,
            extended_sound_modes: None,
            anc_personalized_to_ear_canal: None,
            listening_mode: None,
            default_listening_mode: None,
            noise_canceling: None,
            sleep_audio: None,
            firmware_device: None,
            firmware_left: None,
            firmware_right: None,
            firmware_case: None,
            settings: SettingsSnapshot::default(),
            paired: None,
        }
    }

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
    /// The legacy family gates the equalizer on a connected pair of earbuds.
    /// A model whose second channel is independently reported and required
    /// (`ModelDriver::equalizer_reports_both_channels`) also needs both
    /// channels in the confirmed snapshot. A model whose second block may carry
    /// the absent marker (`FF`) or whose decoder derives it from the measured
    /// curve is admitted from that measured first channel: the fresh read-back
    /// still uses the same channel contract to confirm the write.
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
            && (self.equalizer_left.is_none() || self.equalizer_right.is_none())
        {
            return false;
        }
        true
    }

    /// Whether every channel the read-back contract requires reports the
    /// requested curve.
    ///
    /// `expected[0]` is the requested first channel; a model with an equalizer
    /// write always requires it. `expected[1]` names the requested second
    /// channel only when the model requires that channel to be present
    /// (`EqualizerRightChannel::Required`). When it is `None`, the second
    /// channel is absent by contract (an `FF` marker), derived by the decoder
    /// or never reported: an absent value does not block confirmation, but a
    /// channel the decoder did report must still carry the requested curve. A
    /// contradictory present channel never confirms the write.
    ///
    /// Returns false when no channel is requested, so an unchecked curve cannot
    /// be reported as confirmed.
    pub fn equalizer_matches(&self, expected: [Option<EqualizerSetting>; 2]) -> bool {
        let [expected_left, expected_right] = expected;
        let Some(requested) = expected_left else {
            return false;
        };
        if self.equalizer_left != Some(requested) {
            return false;
        }
        match expected_right {
            Some(right) => self.equalizer_right == Some(right),
            None => self
                .equalizer_right
                .is_none_or(|observed| observed == requested),
        }
    }

    /// Whether the state can report every equalizer channel a write requires.
    ///
    /// `None` in `expected` marks a channel the model does not require to be
    /// present, so a state that omits the second channel still admits a write
    /// whose read-back confirms the measured first channel alone. A contradictory
    /// second channel that is present is rejected during confirmation by
    /// [`Self::equalizer_matches`].
    pub fn reports_equalizer_channels(&self, expected: StereoEqualizer) -> bool {
        expected.left.is_none_or(|_| self.equalizer_left.is_some())
            && expected
                .right
                .is_none_or(|_| self.equalizer_right.is_some())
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

    /// Whether the confirmed state admits writing `button` on its side.
    ///
    /// Only the A3949 with one earbud (`tws_connected == Some(false)`) ties a
    /// button write to the present host side: the host must be known and match
    /// the button's side. Every other model (and the A3949 with both earbuds
    /// connected) leaves both sides writable. The catalog and the write
    /// admission both use this one predicate so visible rows and accepted
    /// writes cannot drift apart.
    pub fn button_side_admitted(self, button: Button) -> bool {
        if self.model != ModelDriver::A3949 || self.tws_connected != Some(false) {
            return true;
        }
        matches!(
            (self.host_device, button),
            (Some(HostDevice::Left), Button::Left) | (Some(HostDevice::Right), Button::Right)
        )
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
            if !self.button_side_admitted(button) {
                return Err(ModelError::ButtonUnavailable);
            }
            self.host_device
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
/// device applies it; the shared ten-band transform keeps the last two hidden
/// bands at the family defaults.
pub fn apply_drc(gains: [i16; EQUALIZER_BANDS]) -> [i16; EQUALIZER_BANDS] {
    crate::drc::apply_drc(gains)
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::EQUALIZER_MAX_GAIN;

    /// The shared rounding vector in tenths of a decibel.
    const ROUNDING_VECTOR: [i16; EQUALIZER_BANDS] = [56, -50, -33, 37, -112, -4, 126, -14, 0, -120];
    /// Independent expectations of the divide-then-scale rounding step.
    const ROUNDED_VECTOR: [i16; EQUALIZER_BANDS] = [9, -8, -5, 14, -18, -1, 21, -9, 0, -120];

    #[test]
    fn empty_sets_only_the_model_and_leaves_every_report_absent() {
        for model in crate::registry::DRIVERS {
            let empty = DeviceState::empty(model);
            assert_eq!(
                empty,
                DeviceState {
                    model,
                    battery: BatteryLevels {
                        device: None,
                        left: None,
                        right: None,
                        case: None,
                    },
                    battery_charging: None,
                    battery_charging_left: None,
                    battery_charging_right: None,
                    volume: None,
                    sound_mode: None,
                    sound_mode_controls: None,
                    equalizer: None,
                    equalizer_left: None,
                    equalizer_right: None,
                    tws_connected: None,
                    host_device: None,
                    buttons: None,
                    family_buttons: None,
                    touch_tone: None,
                    side_tone: None,
                    tws_status: None,
                    dual_buttons: None,
                    ambient_sound_mode_cycle: None,
                    gaming_mode: None,
                    auto_power_off: None,
                    case_features: None,
                    spatial_audio: None,
                    sound_leak_compensation: None,
                    surround_sound: None,
                    touch_lock: None,
                    case_language: None,
                    easy_chat: None,
                    air_pressure: None,
                    press_sensitivity: None,
                    ldac: None,
                    voice_prompt: None,
                    wearing_detection: None,
                    dual_connections: None,
                    extended_sound_modes: None,
                    anc_personalized_to_ear_canal: None,
                    listening_mode: None,
                    default_listening_mode: None,
                    noise_canceling: None,
                    sleep_audio: None,
                    firmware_device: None,
                    firmware_left: None,
                    firmware_right: None,
                    firmware_case: None,
                    settings: SettingsSnapshot::default(),
                    paired: None,
                }
            );
            assert_eq!(empty.model, model);
        }
    }

    #[test]
    fn explicit_false_and_zero_values_stay_apart_from_the_empty_baseline() {
        let empty = DeviceState::empty(ModelDriver::A3931);
        let explicit = DeviceState {
            battery: BatteryLevels {
                device: Some(0),
                left: Some(0),
                right: None,
                case: Some(0),
            },
            battery_charging: Some(false),
            battery_charging_left: Some(false),
            volume: Some(0),
            equalizer: Some(EqualizerSetting {
                preset_id: 0,
                volume_adjustments: [0; EQUALIZER_BANDS],
            }),
            tws_connected: Some(false),
            gaming_mode: Some(false),
            settings: SettingsSnapshot {
                ldac: Some(false),
                dual_connections: Some(false),
                ..SettingsSnapshot::default()
            },
            ..DeviceState::empty(ModelDriver::A3931)
        };

        assert_eq!(empty.equalizer, None);
        assert_eq!(explicit.battery.device, Some(0));
        assert_eq!(explicit.battery.left, Some(0));
        assert_eq!(explicit.battery.right, None);
        assert_eq!(explicit.battery.case, Some(0));
        assert_eq!(explicit.battery_charging, Some(false));
        assert_eq!(explicit.battery_charging_left, Some(false));
        assert_eq!(explicit.volume, Some(0));
        assert_eq!(
            explicit.equalizer,
            Some(EqualizerSetting {
                preset_id: 0,
                volume_adjustments: [0; EQUALIZER_BANDS],
            })
        );
        assert_eq!(explicit.tws_connected, Some(false));
        assert_eq!(explicit.gaming_mode, Some(false));
        assert_eq!(explicit.settings.ldac, Some(false));
        assert_eq!(explicit.settings.dual_connections, Some(false));
        assert_eq!(explicit.model, ModelDriver::A3931);
        assert_ne!(explicit, empty);
    }

    #[test]
    fn rounding_vector_uses_the_divide_then_scale_step() {
        // Band 6 accumulates to 20.499999999999996. Dividing by ten and
        // multiplying by ten turns it into 20.5, which rounds to 21. A direct
        // round would give 20; this records arithmetic, not a device fault.
        let rounded = apply_drc(ROUNDING_VECTOR);
        assert_eq!(rounded, ROUNDED_VECTOR);
        assert_eq!(rounded[6], 21);
    }

    #[test]
    fn zero_curve_keeps_the_two_hidden_band_defaults() {
        assert_eq!(
            apply_drc([0; EQUALIZER_BANDS]),
            [0, 0, 0, 0, 0, 0, 0, 0, 0, -120]
        );
    }

    #[test]
    fn shared_range_bounds_are_preserved() {
        assert_eq!(
            apply_drc([EQUALIZER_MIN_GAIN; EQUALIZER_BANDS]),
            [-10, -6, -7, -7, -7, -7, -7, -13, 0, -120]
        );
        assert_eq!(
            apply_drc([EQUALIZER_MAX_GAIN; EQUALIZER_BANDS]),
            [11, 7, 8, 8, 8, 8, 8, 14, 0, -120]
        );
    }

    #[test]
    fn hidden_band_inputs_are_replaced_with_the_defaults() {
        let mut curve = ROUNDING_VECTOR;
        curve[8] = 100;
        curve[9] = 100;
        assert_eq!(apply_drc(curve), ROUNDED_VECTOR);
    }

    #[test]
    fn results_are_clamped_to_the_shared_range() {
        assert_eq!(
            apply_drc([i16::MAX; EQUALIZER_BANDS]),
            [134, 134, 134, 134, 134, 134, 134, 134, 0, -120]
        );
        assert_eq!(
            apply_drc([i16::MIN; EQUALIZER_BANDS]),
            [-120, -120, -120, -120, -120, -120, -120, -120, 0, -120]
        );
    }
}

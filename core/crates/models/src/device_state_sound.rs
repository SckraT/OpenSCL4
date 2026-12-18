//! The `DeviceState` sound-mode and ANC methods.

use crate::{
    A3951SoundModes, A3959SoundModeSetting, A3959SoundModes, AmbientNoiseCancelingMode,
    DeviceState, ExtendedSoundModeSetting, ExtendedSubmodeControls, ManagedSoundModeField,
    ManagedSoundModeWrite, ModelDriver, ModelError, SoundMode, SoundModeControls, SoundModeSetting,
    SoundModeWrite, TransparencyMode, a3004, a3028, a3035, a3040, a3062, a3947, a3951, a3953,
    a3955, a3957, a3959, clamp_custom_noise_canceling, d1202, dual, separate_identity,
};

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

    /// The wind-noise suppression flag the A3954 sound-mode block reports.
    pub fn a3954_wind_noise_suppression(self) -> Option<bool> {
        match self.sound_mode_controls {
            Some(SoundModeControls::A3954(controls)) => Some(controls.wind_noise_suppression),
            _ => None,
        }
    }

    /// The A3954 airplane-mode byte (0 manual update, 1 automatic update).
    pub fn a3954_airplane_mode(self) -> Option<u8> {
        match self.sound_mode_controls {
            Some(SoundModeControls::A3954(controls)) => Some(controls.airplane_mode),
            _ => None,
        }
    }

    /// Builds the four-byte A3954 sound-mode write that changes only the
    /// airplane-mode byte and retains the confirmed mode, position and wind
    /// suppression flag.
    pub fn a3954_airplane_mode_write(
        self,
        airplane_mode: u8,
    ) -> Result<SoundModeWrite, ModelError> {
        if airplane_mode > 1 {
            return Err(ModelError::InvalidSoundModeWrite);
        }
        let Some(SoundModeControls::A3954(controls)) = self.sound_mode_controls else {
            return Err(ModelError::InvalidSoundModeWrite);
        };
        let mode = self.sound_mode.ok_or(ModelError::InvalidSoundModeWrite)?;
        SoundModeWrite::new(
            SoundModeSetting {
                mode,
                position: controls.position,
            },
            airplane_mode,
            controls.wind_noise_suppression,
        )
    }

    /// The wind-noise detection bit the A3954 and D1202 states report.
    pub fn legacy_wind_noise_detected(self) -> Option<bool> {
        match self.sound_mode_controls? {
            SoundModeControls::A3954(controls) => Some(controls.wind_noise_detected),
            SoundModeControls::D1202(controls) => Some(controls[3] & 2 != 0),
            _ => None,
        }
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
        match self.sound_mode_controls? {
            SoundModeControls::Ambient(controls) => {
                let mode = self.sound_mode?;
                Some([mode.wire(), controls[0], controls[1], controls[2]])
            }
            SoundModeControls::SeparateIdentity(block) if self.model == ModelDriver::A3951 => {
                Some(block)
            }
            _ => None,
        }
    }

    /// The reported noise-canceling sub-mode of the four-byte ambient block,
    /// when the model registers the decoded value.
    ///
    /// The legacy parser accepts the fourth wire value (`Custom`) as a state
    /// value. Only the A3951 registration exposes it as selectable; for the
    /// shared four-byte family it stays unknown and never confirms a write.
    pub fn ambient_noise_canceling_mode(self) -> Option<AmbientNoiseCancelingMode> {
        let noise_canceling = match self.sound_mode_controls? {
            SoundModeControls::Ambient([noise_canceling, _, _]) => noise_canceling,
            SoundModeControls::SeparateIdentity([_, noise_canceling, _, _]) => noise_canceling,
            _ => return None,
        };
        let mode = AmbientNoiseCancelingMode::decode(noise_canceling)?;
        self.model
            .supports_ambient_noise_canceling_mode(mode)
            .then_some(mode)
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
        match self.sound_mode_controls {
            Some(SoundModeControls::Ambient(controls)) => {
                let ambient = self
                    .sound_mode
                    .ok_or(ModelError::InvalidNoiseCancelingModeWrite)?;
                a3028::ambient_noise_canceling_write_steps(ambient, controls, target)
            }
            Some(SoundModeControls::SeparateIdentity(block))
                if self.model == ModelDriver::A3951
                    && self.sound_mode.is_some_and(|mode| mode.wire() == block[0]) =>
            {
                a3951::noise_canceling_write_steps(block, target)
            }
            _ => Err(ModelError::InvalidNoiseCancelingModeWrite),
        }
    }

    /// The reported transparency sub-mode of the shared four-byte ambient block,
    /// when the byte is one the legacy mode table offers.
    ///
    /// The legacy parser rejects a transparency byte outside the two documented
    /// values, so a decoded state always carries a recognized one. Hand-built
    /// states outside the decoder stay unknown instead of defaulting to a known
    /// value.
    pub fn ambient_transparency_mode(self) -> Option<TransparencyMode> {
        let transparency = match self.sound_mode_controls? {
            SoundModeControls::Ambient([_, transparency, _]) => transparency,
            SoundModeControls::SeparateIdentity([_, _, transparency, _]) => transparency,
            _ => return None,
        };
        let mode = TransparencyMode::decode(transparency)?;
        self.model
            .supports_ambient_transparency_mode(mode)
            .then_some(mode)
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
        match self.sound_mode_controls {
            Some(SoundModeControls::SeparateIdentity(block))
                if self.model == ModelDriver::A3951
                    && self.sound_mode.is_some_and(|mode| mode.wire() == block[0]) =>
            {
                a3951::transparency_write_steps(block, target)
            }
            Some(SoundModeControls::Ambient([noise_canceling, transparency, custom])) => {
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
            _ => Err(ModelError::InvalidTransparencyModeWrite),
        }
    }

    /// The typed A3951 sound-mode fields, including a real zero custom level
    /// and the distinct `0xFF` absence marker.
    pub fn a3951_sound_modes(self) -> Option<A3951SoundModes> {
        if self.model != ModelDriver::A3951 {
            return None;
        }
        let Some(SoundModeControls::SeparateIdentity(block)) = self.sound_mode_controls else {
            return None;
        };
        a3951::typed_sound_modes(self.sound_mode?, block)
    }

    /// The reported A3951 custom noise-canceling level.
    ///
    /// `None` means either not reported or the `0xFF` absent marker;
    /// `Some(0)` is the real zero level.
    pub fn ambient_custom_noise_canceling(self) -> Option<u8> {
        self.a3951_sound_modes()?.custom_noise_canceling
    }

    /// Builds the single `06 81` body for an A3951 custom level change.
    pub fn ambient_custom_noise_canceling_write_steps(
        self,
        level: u8,
    ) -> Result<Vec<[u8; 4]>, ModelError> {
        if !self.model.capabilities().ambient_noise_canceling_mode_write
            || !self
                .model
                .supports_ambient_noise_canceling_mode(AmbientNoiseCancelingMode::Custom)
        {
            return Err(ModelError::InvalidSoundModeWrite);
        }
        let Some(SoundModeControls::SeparateIdentity(block)) = self.sound_mode_controls else {
            return Err(ModelError::InvalidSoundModeWrite);
        };
        if self.sound_mode.is_none_or(|mode| mode.wire() != block[0]) {
            return Err(ModelError::InvalidSoundModeWrite);
        }
        a3951::custom_noise_canceling_write_steps(block, level)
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
            ModelDriver::A3954 => {
                let ExtendedSoundModeSetting::WindNoiseSuppression(enabled) = setting else {
                    return Err(ModelError::InvalidSoundModeWrite);
                };
                let Some(SoundModeControls::A3954(controls)) = self.sound_mode_controls else {
                    return Err(ModelError::InvalidSoundModeWrite);
                };
                let mode = self.sound_mode.ok_or(ModelError::InvalidSoundModeWrite)?;
                let setting = SoundModeSetting {
                    mode,
                    position: controls.position,
                };
                Ok(vec![
                    SoundModeWrite::new(setting, controls.airplane_mode, enabled)?
                        .bytes()
                        .to_vec(),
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
            ModelDriver::A3954 => {
                let ExtendedSoundModeSetting::WindNoiseSuppression(_) = setting else {
                    return Err(ModelError::InvalidSoundModeWrite);
                };
                let Some(SoundModeControls::A3954(_)) = self.sound_mode_controls else {
                    return Err(ModelError::InvalidSoundModeWrite);
                };
                // The fresh state confirms the wind bit directly; there is no
                // broader writable control block to compare here.
                Ok(None)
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
            ModelDriver::A3954 => matches!(
                (setting, self.a3954_wind_noise_suppression()),
                (ExtendedSoundModeSetting::WindNoiseSuppression(enabled), Some(actual))
                    if enabled == actual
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
            Some(SoundModeControls::A3954(controls)) => match setting {
                ExtendedSoundModeSetting::WindNoiseSuppression(_) => Some(
                    ExtendedSoundModeSetting::WindNoiseSuppression(controls.wind_noise_suppression),
                ),
                _ => None,
            },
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
}

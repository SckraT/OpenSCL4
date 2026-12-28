//! The `ModelDriver` feature methods: supported modes, equalizer and button capabilities.

use crate::ModelDriver;
use crate::{
    A3116_AUTO_POWER_OFF_COMMAND, A3116_EQUALIZER_BANDS_COMMAND, A3909_BUTTON_ACTIONS,
    A3947_GAMING_MODE_COMMAND, A3954_BUTTON_ACTIONS, A3954_SLIDE_DOWN_ACTIONS,
    A3954_SLIDE_UP_ACTIONS, A3957_GAMING_MODE_COMMAND, AUTO_POWER_OFF_COMMAND,
    AmbientNoiseCancelingMode, Button, COMMON_BUTTON_ACTIONS,
    COMMON_BUTTON_ACTIONS_WITHOUT_SOUND_MODES, D1202_EQUALIZER_COMMAND,
    D1202_SINGLE_BUTTON_ACTIONS, DualButton, EQUALIZER_BANDS, EQUALIZER_COMMAND,
    EQUALIZER_WITH_DRC_COMMAND, EqualizerRightChannel, EqualizerSetting, FamilyButton,
    GAMING_MODE_COMMAND, Gesture, ModelError, STATE_COMMAND, SoundMode, SpatialAudioMode,
    SpatialAudioMusicMode, StereoEqualizer, TransparencyMode, WireRequests, a3028, a3035, a3040,
    a3116, a3909, a3930, a3931, a3933, a3936, a3949, a3951, a3952, a3953, a3959, a3968, d1202,
    d1301, dual, dual_with_peers, equalizer_with_drc, separate_identity,
};

impl ModelDriver {
    /// Whether the legacy driver offers the given noise-canceling sub-mode.
    ///
    /// The A3951 registers the fourth wire value (`Custom`) as a selectable
    /// sub-mode; the other models offer only the legacy table. The parser can
    /// decode any known wire value, so callers use this predicate to decide
    /// whether the sub-mode is available instead of trusting the raw value.
    pub fn supports_ambient_noise_canceling_mode(self, mode: AmbientNoiseCancelingMode) -> bool {
        self.ambient_noise_canceling_modes().contains(&mode)
    }

    /// The transparency sub-modes the legacy driver registers for the shared
    /// four-byte ambient block.
    ///
    /// The A3931/A3935 and A3933/A3939 drivers register transparency sub-modes,
    /// and the A3951 registers `FullyTransparent`/`VocalMode`; the A3027,
    /// A3028, A3030 and A3031 drivers keep the legacy `transparency_modes`
    /// table empty, so a transparency selection is a typed refusal for them.
    pub const fn ambient_transparency_modes(self) -> &'static [TransparencyMode] {
        match self {
            Self::A3931 | Self::A3935 => a3931::AMBIENT_TRANSPARENCY_MODES,
            Self::A3933 | Self::A3939 => a3933::AMBIENT_TRANSPARENCY_MODES,
            Self::A3951 => a3951::AMBIENT_TRANSPARENCY_MODES,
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

    /// Full-scale value of one earbud (or single-device) battery step.
    ///
    /// The state stores percentages, so this is the denominator the model's
    /// raw reading uses. Clients need it to know whether the model already
    /// reports exact percentages before preferring Android's coarser reading.
    pub const fn battery_scale(self) -> u8 {
        match self {
            Self::A3954 => 100,
            Self::A3005
            | Self::A3062
            | Self::A3388
            | Self::A3876
            | Self::A3957
            | Self::A3959
            | Self::D1101
            | Self::D1202
            | Self::D1202C
            | Self::D1301 => 10,
            _ => 5,
        }
    }

    /// Full-scale value of one charging-case battery step.
    ///
    /// Most models with a case use the same scale as the earbuds; the A3936
    /// and A3954 report a ten-step case alongside a coarser or exact earbud
    /// reading.
    pub const fn case_battery_scale(self) -> u8 {
        match self {
            Self::A3936 | Self::A3954 => 10,
            _ => self.battery_scale(),
        }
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

    /// Whether the state reports a second independent channel a write requires.
    ///
    /// This is the availability half of [`Self::equalizer_right_channel`]:
    /// only a model whose second channel is independently reported and required
    /// needs it present in the confirmed state before a write. A model whose
    /// second block may be absent (`FF`) or is derived from the measured curve
    /// is admitted from that measured first channel.
    pub const fn equalizer_reports_both_channels(self) -> bool {
        matches!(
            self.equalizer_right_channel(),
            EqualizerRightChannel::Required
        )
    }

    /// How this model's equalizer read-back reports the second channel.
    ///
    /// `Required` models need both independently reported channels in a fresh
    /// read-back. `Optional` models have a second block that may carry the
    /// absent marker (`FF`): absence is accepted, while a contradictory channel
    /// that is present rejects the read-back. `Derived` models compute the
    /// second channel locally (the A3388 and D1101 state parsers repeat the one
    /// measured curve; the A3909 parser derives both curves from the preset id),
    /// so the second value is not independent evidence. `NotReported` models
    /// decode one channel block only.
    ///
    /// Evidence per category:
    /// - Required: A3876 and A3945 report two different channels in their
    ///   reference fixtures, A3931/A3933 report both blocks, A3031 requires both
    ///   reported channels to admit and confirm a write, and A3926/A3930/A3951
    ///   decode two separate blocks (their fixtures are derived from the legacy
    ///   layout).
    /// - Optional: the A3954 04.29 pre-write capture (and its reconstructed
    ///   after-write reply) and the measured A3953, A3957, A3947, A3955, A3952,
    ///   A3968, D1202 and D1202C states report the first channel with the
    ///   second block absent (`FF`). The recorded A3936 pre-write state reports
    ///   both channel blocks, but channel independence was not measured and no
    ///   post-write capture exists, so its second channel is optional like the
    ///   other observed layouts: absence (`FF`) is accepted and a present
    ///   contradictory block rejects the read-back.
    /// - Derived: A3388 and D1101 repeat one measured curve; A3909 derives both
    ///   channels from the preset id.
    /// - NotReported: A3944, A3948, A3959 and A3330 decode one curve, as do the
    ///   mono families; D1301 has no equalizer write.
    ///
    /// A3947 and A3955 are a deliberate extension of the #506 exception list,
    /// kept by owner decision: their measured states report the second block
    /// with the absent marker (`FF`), so a fresh read-back cannot confirm the
    /// right channel for them. The regression test
    /// `a3947_and_a3955_keep_the_optional_right_channel_contract` pins the
    /// optional set.
    pub const fn equalizer_right_channel(self) -> EqualizerRightChannel {
        match self {
            Self::A3876
            | Self::A3926
            | Self::A3930
            | Self::A3931
            | Self::A3933
            | Self::A3935
            | Self::A3939
            | Self::A3945
            | Self::A3951
            | Self::A3031 => EqualizerRightChannel::Required,
            Self::A3936
            | Self::A3947
            | Self::A3952
            | Self::A3953
            | Self::A3954
            | Self::A3955
            | Self::A3957
            | Self::A3968
            | Self::D1202
            | Self::D1202C => EqualizerRightChannel::Optional,
            Self::A3388 | Self::A3909 | Self::D1101 => EqualizerRightChannel::Derived,
            Self::A3004
            | Self::A3005
            | Self::A3027
            | Self::A3028
            | Self::A3029
            | Self::A3030
            | Self::A3033
            | Self::A3035
            | Self::A3040
            | Self::A3062
            | Self::A3116
            | Self::A3330
            | Self::A3944
            | Self::A3948
            | Self::A3949
            | Self::A3959
            | Self::D1301 => EqualizerRightChannel::NotReported,
        }
    }

    /// Whether a mismatch of this model's equalizer names both reported channels.
    ///
    /// The channels a fresh read-back must confirm are the ones
    /// [`Self::equalizer_expected_state`] requires; this predicate only selects
    /// the shape of a reported mismatch (the typed `EqualizerMismatch` always
    /// names both observed channels independently). It is a legacy list and
    /// does not follow [`Self::equalizer_right_channel`]: deriving it from the
    /// category would change the preset-mismatch shape of models such as A3031,
    /// A3936, A3952, A3968, D1202 and the Required families. The invariant test
    /// pins the current list.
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
    /// This is the array form of [`Self::equalizer_expected_state`]; both
    /// confirmation and the admission checks use the same required channels.
    pub fn equalizer_expected_channels(
        self,
        setting: EqualizerSetting,
    ) -> [Option<EqualizerSetting>; 2] {
        let expected = self.equalizer_expected_state(setting);
        [expected.left, expected.right]
    }

    /// The equalizer channels a fresh read-back must confirm after writing
    /// `setting`. `None` in the right slot means the model does not require
    /// that channel to be present: it may be absent by contract (an `FF`
    /// marker), derived by the decoder, or never reported. A second channel
    /// that the decoder does report must still match the request, which
    /// [`DeviceState::equalizer_matches`] enforces.
    ///
    /// This is the single channel contract used by admission
    /// ([`DeviceState::reports_equalizer_channels`]), confirmation and the
    /// client's confirmed-curve view; [`Self::equalizer_right_channel`] names
    /// the evidence behind each model's category. The measured A3954 (04.29),
    /// A3953, A3957, A3947, A3955, A3952, A3968, D1202 and D1202C states report
    /// the first channel with the second block absent (`FF`); the recorded
    /// A3936 pre-write state reports both blocks but channel independence and
    /// the post-write reply were not measured, so A3936 is optional too;
    /// A3944, A3948 and A3959 decode one curve; A3388, D1101 and A3909 derive
    /// the second value locally. Models whose second channel is independently
    /// decoded and required still expect both, so their writes are not
    /// weakened.
    pub fn equalizer_expected_state(self, setting: EqualizerSetting) -> StereoEqualizer {
        if !self.capabilities().equalizer_write {
            return StereoEqualizer {
                left: None,
                right: None,
            };
        }
        let right = matches!(
            self.equalizer_right_channel(),
            EqualizerRightChannel::Required
        )
        .then_some(setting);
        StereoEqualizer {
            left: Some(setting),
            right,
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
}

#[cfg(test)]
mod tests {
    use super::ModelDriver;
    use crate::registry::DRIVERS;
    use crate::{
        A3954_BATTERY_SCALE, A3954_CASE_BATTERY_SCALE, a3004, a3005, a3027, a3028, a3031, a3033,
        a3035, a3040, a3062, a3116, a3931, a3933, a3936, a3944_family, a3947, a3949, a3952, a3953,
        a3955, a3957, a3959, a3968, d1202, d1301, dual_with_peers, separate_identity,
    };

    /// The decoder's own battery step for the model's state layout.
    ///
    /// Every registered model reads its battery through one of these layout
    /// constants. The match is exhaustive, so a new model has to name its
    /// decoder constant here instead of slipping past the binding test.
    const fn decoder_battery_scale(model: ModelDriver) -> u8 {
        match model {
            ModelDriver::A3004 => a3004::BATTERY_SCALE,
            ModelDriver::A3005 => a3005::BATTERY_SCALE,
            ModelDriver::A3027 | ModelDriver::A3030 => a3027::BATTERY_SCALE,
            ModelDriver::A3028 | ModelDriver::A3029 => a3028::BATTERY_SCALE,
            ModelDriver::A3031 => a3031::BATTERY_SCALE,
            ModelDriver::A3033 => a3033::BATTERY_SCALE,
            ModelDriver::A3035 => a3035::BATTERY_SCALE,
            ModelDriver::A3040 => a3040::BATTERY_SCALE,
            ModelDriver::A3062 => a3062::BATTERY_SCALE,
            ModelDriver::A3116 => a3116::BATTERY_SCALE,
            ModelDriver::A3330 => dual_with_peers::BATTERY_SCALE_FIVE.0,
            ModelDriver::A3388 | ModelDriver::A3876 | ModelDriver::D1101 => {
                dual_with_peers::BATTERY_SCALE_TEN.0
            }
            ModelDriver::A3909 | ModelDriver::A3926 | ModelDriver::A3930 | ModelDriver::A3951 => {
                separate_identity::BATTERY_SCALE
            }
            ModelDriver::A3931 | ModelDriver::A3935 => a3931::BATTERY_SCALE,
            ModelDriver::A3933 | ModelDriver::A3939 => a3933::BATTERY_SCALE,
            ModelDriver::A3936 => a3936::LAYOUT.battery_scale,
            ModelDriver::A3944 | ModelDriver::A3945 | ModelDriver::A3948 => {
                a3944_family::BATTERY_SCALE
            }
            ModelDriver::A3947 => a3947::BATTERY_SCALE,
            ModelDriver::A3949 => a3949::BATTERY_SCALE,
            ModelDriver::A3952 => a3952::LAYOUT.battery_scale,
            ModelDriver::A3953 => a3953::BATTERY_SCALE,
            ModelDriver::A3954 => A3954_BATTERY_SCALE,
            ModelDriver::A3955 => a3955::BATTERY_SCALE,
            ModelDriver::A3957 => a3957::BATTERY_SCALE,
            ModelDriver::A3959 => a3959::BATTERY_SCALE,
            ModelDriver::A3968 => a3968::LAYOUT.battery_scale,
            ModelDriver::D1202 | ModelDriver::D1202C => d1202::BATTERY_SCALE.0,
            ModelDriver::D1301 => d1301::BATTERY_SCALE,
        }
    }

    /// The decoder's own charging-case battery step, for the layouts that
    /// decode a case level. Models without a case reading have no second source
    /// to bind to and are listed explicitly below.
    const fn decoder_case_battery_scale(model: ModelDriver) -> Option<u8> {
        match model {
            ModelDriver::A3330 => Some(dual_with_peers::BATTERY_SCALE_FIVE.0),
            ModelDriver::A3388 => Some(dual_with_peers::BATTERY_SCALE_TEN.0),
            ModelDriver::A3933 | ModelDriver::A3939 => Some(a3933::BATTERY_SCALE),
            ModelDriver::A3936 => Some(a3936::LAYOUT.case_battery_scale),
            ModelDriver::A3945 => Some(a3944_family::BATTERY_SCALE),
            ModelDriver::A3947 => Some(a3947::BATTERY_SCALE),
            ModelDriver::A3952 => Some(a3952::LAYOUT.case_battery_scale),
            ModelDriver::A3953 => Some(a3953::BATTERY_SCALE),
            ModelDriver::A3954 => Some(A3954_CASE_BATTERY_SCALE),
            ModelDriver::A3955 => Some(a3955::BATTERY_SCALE),
            ModelDriver::A3957 => Some(a3957::BATTERY_SCALE),
            ModelDriver::A3968 => Some(a3968::LAYOUT.case_battery_scale),
            ModelDriver::D1202 | ModelDriver::D1202C => Some(d1202::BATTERY_SCALE.0),
            // No state decoder reads a charging-case level for these models.
            ModelDriver::A3004
            | ModelDriver::A3005
            | ModelDriver::A3027
            | ModelDriver::A3028
            | ModelDriver::A3029
            | ModelDriver::A3030
            | ModelDriver::A3031
            | ModelDriver::A3033
            | ModelDriver::A3035
            | ModelDriver::A3040
            | ModelDriver::A3062
            | ModelDriver::A3116
            | ModelDriver::A3876
            | ModelDriver::A3909
            | ModelDriver::A3926
            | ModelDriver::A3930
            | ModelDriver::A3931
            | ModelDriver::A3935
            | ModelDriver::A3944
            | ModelDriver::A3948
            | ModelDriver::A3949
            | ModelDriver::A3951
            | ModelDriver::A3959
            | ModelDriver::D1101
            | ModelDriver::D1301 => None,
        }
    }

    #[test]
    fn battery_scale_matches_every_models_state_decoder_constants() {
        for model in DRIVERS {
            assert_eq!(
                model.battery_scale(),
                decoder_battery_scale(model),
                "{model:?}: battery_scale must match the state decoder's layout constant"
            );
            if let Some(expected) = decoder_case_battery_scale(model) {
                assert_eq!(
                    model.case_battery_scale(),
                    expected,
                    "{model:?}: case_battery_scale must match the state decoder's case layout constant"
                );
            }
        }
    }
}

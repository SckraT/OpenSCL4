//! Soundcore Sleep A30 (D1301) state, sleep control, timer and alarm codecs.
//!
//! The wire formats come from the legacy driver in
//! `lib/src/devices/soundcore/d1301`; the published references are
//! `core/data/d1301-post-sleep-*.bin` and `core/data/d1301-sleep-reference.json`.

use std::ops::Range;

use crate::{
    BatteryLevels, DeviceState, FamilyButton, FamilyButtonConfiguration, FamilyButtonStatus,
    FirmwareVersion, HostDevice, ModelDriver, ModelError, RedactedSerial, SettingsSnapshot,
    battery_percent, optional_bool,
};

/// Body length of every captured D1301 state response.
///
/// The captures carry one trailing byte after the auto-switch flag that the
/// legacy parser ignores; the confirmed layout still requires the measured
/// length.
pub const STATE_LENGTH: usize = 150;

const BATTERY_LEFT: usize = 2;
const BATTERY_RIGHT: usize = 3;
const BATTERY_SCALE: u8 = 10;
const BATTERY_OFFSET: u8 = 1;
const FIRMWARE_LEFT: Range<usize> = 4..9;
const FIRMWARE_RIGHT: Range<usize> = 9..14;
/// Body offset of the host-device byte of the TWS status.
pub const TWS_HOST: usize = 0;
/// Body offset of the connected flag of the TWS status.
pub const TWS_CONNECTED: usize = 1;
/// Body offsets of the 16-byte serial in the measured state layout.
pub const STATE_SERIAL: Range<usize> = 14..30;
/// Body offsets of the four button entries in the measured state layout.
///
/// The legacy registration lists left double, right double, left triple and
/// right triple; each byte packs the connected action in its low nibble and the
/// separated action in its high nibble.
pub const BUTTONS: Range<usize> = 46..50;
/// Body offset of the listening mode in the measured state layout.
pub const LISTENING_MODE: usize = 65;
/// Body offset of the default listening mode in the measured state layout.
pub const DEFAULT_LISTENING_MODE: usize = 66;
/// Body offset of the low battery prompt flag in the measured state layout.
pub const LOW_BATTERY_PROMPT: usize = 69;
/// Body offset of the auto-power-off prompt flag in the measured state layout.
pub const AUTO_POWER_OFF_PROMPT: usize = 137;
/// Body offset of the listening-mode prompt flag in the measured state layout.
pub const LISTENING_MODE_PROMPT: usize = 138;
/// Body offset of the noise canceling flag in the measured state layout.
pub const NOISE_CANCELING: usize = 140;
/// Body offset of the incoming-calls-during-Bluetooth-mode flag.
pub const INCOMING_CALLS_DURING_BLUETOOTH_MODE: usize = 141;
/// Body offset of the post-sleep audio action in the measured state layout.
pub const POST_SLEEP_AUDIO: usize = 144;
/// Body offset of the inverted tap-controls-disabled flag.
pub const TAP_CONTROLS_DISABLED: usize = 146;
/// Body offset of the noise-canceling prompt flag in the measured state layout.
pub const NOISE_CANCELING_PROMPT: usize = 147;
/// Body offset of the auto-switch-once-asleep flag in the measured state layout.
pub const AUTO_SWITCH_ONCE_ASLEEP: usize = 148;

/// Reads the auto-stop timer report.
pub const AUTO_STOP_TIMER_COMMAND: [u8; 2] = [0x15, 0x03];
/// Writes the auto-stop timer or the post-sleep action, depending on the body.
pub const SLEEP_CONTROL_COMMAND: [u8; 2] = [0x15, 0x85];
/// Writes the auto-switch-once-asleep flag.
pub const AUTO_SWITCH_ONCE_ASLEEP_COMMAND: [u8; 2] = [0x15, 0x8F];
/// Writes the listening mode.
pub const LISTENING_MODE_COMMAND: [u8; 2] = [0x01, 0xA9];
/// Writes the default listening mode.
pub const DEFAULT_LISTENING_MODE_COMMAND: [u8; 2] = [0x10, 0x95];
/// Writes the noise canceling flag.
pub const NOISE_CANCELING_COMMAND: [u8; 2] = [0x06, 0x87];
/// Reads the alarm list.
pub const ALARMS_COMMAND: [u8; 2] = [0x14, 0x01];
/// Creates or replaces one alarm record.
pub const SET_ALARM_COMMAND: [u8; 2] = [0x14, 0x81];
/// Deletes the alarm with the given id.
pub const DELETE_ALARM_COMMAND: [u8; 2] = [0x14, 0x82];
/// Writes the inverted tap-controls-disabled flag.
///
/// The legacy setting is the inverted `ButtonsEnabled` toggle: the wire byte is
/// one when every tap control is disabled.
pub const TAP_CONTROLS_DISABLED_COMMAND: [u8; 2] = crate::BUTTONS_ENABLED_COMMAND;
/// Writes the low battery prompt flag.
pub const LOW_BATTERY_PROMPT_COMMAND: [u8; 2] = crate::A3062_LOW_BATTERY_PROMPT_COMMAND;
/// Writes the auto-power-off prompt flag.
pub const AUTO_POWER_OFF_PROMPT_COMMAND: [u8; 2] = [0x10, 0x9E];
/// Writes the listening-mode prompt flag.
pub const LISTENING_MODE_PROMPT_COMMAND: [u8; 2] = [0x10, 0x9F];
/// Writes the incoming-calls-during-Bluetooth-mode flag.
pub const INCOMING_CALLS_DURING_BLUETOOTH_MODE_COMMAND: [u8; 2] = [0x10, 0x75];
/// Writes the noise-canceling prompt flag.
pub const NOISE_CANCELING_PROMPT_COMMAND: [u8; 2] = [0x10, 0x77];
/// Writes one button action: the side, the wire button id and the action byte.
pub const BUTTON_ACTION_COMMAND: [u8; 2] = crate::BUTTON_CONFIGURATION_COMMAND;
/// Resets every button action to the device defaults.
pub const BUTTON_RESET_COMMAND: [u8; 2] = crate::BUTTON_RESET_COMMAND;

/// Action ids the legacy D1301 button registration offers, in order.
///
/// The legacy table lists volume up and down, previous and next song, play or
/// pause, noise canceling and change mode; it has no voice-assistant action.
pub const BUTTON_ACTION_IDS: [u8; 7] = [0, 1, 2, 3, 6, 8, 13];

/// The four configurable gestures in the order their bytes appear in the state.
pub const BUTTON_ORDER: [FamilyButton; 4] = [
    FamilyButton::LeftDoublePress,
    FamilyButton::RightDoublePress,
    FamilyButton::LeftTriplePress,
    FamilyButton::RightTriplePress,
];

/// Length of one alarm record on the wire.
pub const ALARM_LENGTH: usize = 8;
/// Length of either `15 85` write body.
pub const SLEEP_CONTROL_LENGTH: usize = 4;
/// Number of alarms the legacy driver lets the user create.
pub const MAX_ALARMS: usize = 5;
/// Lowest auto-stop timer duration the legacy setting handler accepts, in minutes.
pub const AUTO_STOP_TIMER_MIN_MINUTES: i16 = 1;
/// Highest auto-stop timer duration the legacy setting handler accepts, in minutes.
pub const AUTO_STOP_TIMER_MAX_MINUTES: i16 = 240;
/// Lowest minute of the day an alarm can ring at.
pub const ALARM_MIN_TIME: i16 = 0;
/// Highest minute of the day an alarm can ring at.
pub const ALARM_MAX_TIME: i16 = 24 * 60 - 1;
/// Highest alarm volume percentage the legacy handler accepts.
pub const ALARM_MAX_VOLUME: u8 = 100;
/// Highest alarm snooze duration the legacy handler accepts, in minutes.
pub const ALARM_MAX_SNOOZE_MINUTES: u8 = 10;

/// Decodes one flag byte: only the two confirmed values carry a value.
fn decode_flag(byte: u8) -> Option<bool> {
    match byte {
        0 => Some(false),
        1 => Some(true),
        _ => None,
    }
}

/// The listening mode of the sleep earbuds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ListeningMode {
    /// Audio comes from the paired Bluetooth source.
    Bluetooth,
    /// The earbuds play the audio stored on them.
    Local,
}

impl ListeningMode {
    fn decode(byte: u8) -> Option<Self> {
        match byte {
            0 => Some(Self::Bluetooth),
            1 => Some(Self::Local),
            _ => None,
        }
    }

    /// Encodes the mode accepted by the device.
    pub const fn wire(self) -> u8 {
        match self {
            Self::Bluetooth => 0,
            Self::Local => 1,
        }
    }

    /// Returns the stable CLI identifier.
    pub const fn code(self) -> &'static str {
        match self {
            Self::Bluetooth => "Bluetooth",
            Self::Local => "Local",
        }
    }
}

/// What the earbuds do with audio once they detect that the wearer is asleep.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PostSleepAudio {
    /// Pause playback.
    Pause,
    /// Play the audio stored on the earbuds.
    PlayLocal,
}

impl PostSleepAudio {
    fn decode(byte: u8) -> Option<Self> {
        match byte {
            0 => Some(Self::Pause),
            1 => Some(Self::PlayLocal),
            _ => None,
        }
    }

    /// Encodes the action accepted by the device.
    pub const fn wire(self) -> u8 {
        match self {
            Self::Pause => 0,
            Self::PlayLocal => 1,
        }
    }

    /// Returns the stable CLI identifier.
    pub const fn code(self) -> &'static str {
        match self {
            Self::Pause => "Pause",
            Self::PlayLocal => "PlayLocal",
        }
    }
}

/// The reported post-sleep behavior. The action is retained while disabled.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SleepAudio {
    /// Whether audio switches when the device detects sleep, when the reported
    /// byte is one of the two confirmed values.
    pub enabled: Option<bool>,
    /// The action that is applied when it does.
    pub action: PostSleepAudio,
}

/// The writable part of the auto-stop timer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AutoStopTimerSetting {
    /// Whether the timer is armed.
    pub enabled: bool,
    /// Configured duration in minutes.
    pub duration_minutes: i16,
}

impl AutoStopTimerSetting {
    /// Rejects a duration outside the range the legacy setting handler accepts.
    pub fn validate(self) -> Result<(), ModelError> {
        if (AUTO_STOP_TIMER_MIN_MINUTES..=AUTO_STOP_TIMER_MAX_MINUTES)
            .contains(&self.duration_minutes)
        {
            Ok(())
        } else {
            Err(ModelError::InvalidAutoStopTimer)
        }
    }

    /// Whether a timer report carries this requested value.
    pub fn matches(self, timer: AutoStopTimer) -> bool {
        timer.enabled == Some(self.enabled) && timer.duration_minutes == self.duration_minutes
    }
}

/// The auto-stop timer state reported by the `15 03` reply.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AutoStopTimer {
    /// Whether the timer is armed; `None` when the reported byte is not one of
    /// the two confirmed values.
    pub enabled: Option<bool>,
    /// Configured duration in minutes.
    pub duration_minutes: i16,
    /// Unidentified byte the legacy driver preserves when writing the timer.
    pub unknown: u8,
    /// Seconds left before the device stops playback.
    pub time_left_seconds: i32,
}

impl AutoStopTimer {
    /// Parses the eight-byte `15 03` reply body.
    pub fn decode(body: &[u8]) -> Result<Self, ModelError> {
        let [
            enabled,
            duration_lo,
            duration_hi,
            unknown,
            left_0,
            left_1,
            left_2,
            left_3,
        ] = body
        else {
            return Err(ModelError::InvalidAutoStopTimer);
        };
        Ok(Self {
            enabled: decode_flag(*enabled),
            duration_minutes: i16::from_le_bytes([*duration_lo, *duration_hi]),
            unknown: *unknown,
            time_left_seconds: i32::from_le_bytes([*left_0, *left_1, *left_2, *left_3]),
        })
    }
}

/// One of the two bodies command `15 85` accepts.
///
/// The timer write repeats the enable flag, the duration and the unidentified
/// byte of the last `15 03` report. The post-sleep action write keeps the timer
/// fields as the three `FF` sentinels the official app sends.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SleepControlWrite {
    /// The timer write body.
    AutoStopTimer {
        /// The requested timer value.
        setting: AutoStopTimerSetting,
        /// The unidentified byte preserved from the current report.
        unknown: u8,
    },
    /// The post-sleep action write body.
    PostSleepAudio(PostSleepAudio),
}

impl SleepControlWrite {
    /// Encodes the write body for command `15 85`.
    pub fn encode(self) -> [u8; SLEEP_CONTROL_LENGTH] {
        match self {
            Self::AutoStopTimer { setting, unknown } => {
                let [duration_lo, duration_hi] = setting.duration_minutes.to_le_bytes();
                [u8::from(setting.enabled), duration_lo, duration_hi, unknown]
            }
            Self::PostSleepAudio(action) => [0xFF, 0xFF, 0xFF, action.wire()],
        }
    }

    /// Decodes a `15 85` body, keeping the two write shapes apart.
    pub fn decode(body: &[u8]) -> Result<Self, ModelError> {
        let [first, duration_lo, duration_hi, last] = body else {
            return Err(ModelError::InvalidSleepControl);
        };
        if [*first, *duration_lo, *duration_hi] == [0xFF; 3] {
            let action = PostSleepAudio::decode(*last).ok_or(ModelError::InvalidSleepControl)?;
            return Ok(Self::PostSleepAudio(action));
        }
        let enabled = decode_flag(*first).ok_or(ModelError::InvalidSleepControl)?;
        Ok(Self::AutoStopTimer {
            setting: AutoStopTimerSetting {
                enabled,
                duration_minutes: i16::from_le_bytes([*duration_lo, *duration_hi]),
            },
            unknown: *last,
        })
    }
}

/// Days of the week an alarm repeats on, matching the legacy bit flags.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AlarmRepeat(u8);

impl AlarmRepeat {
    /// Sunday, the highest bit.
    pub const SUNDAY: Self = Self(1 << 7);
    /// Monday.
    pub const MONDAY: Self = Self(1 << 6);
    /// Tuesday.
    pub const TUESDAY: Self = Self(1 << 5);
    /// Wednesday.
    pub const WEDNESDAY: Self = Self(1 << 4);
    /// Thursday.
    pub const THURSDAY: Self = Self(1 << 3);
    /// Friday.
    pub const FRIDAY: Self = Self(1 << 2);
    /// Saturday.
    pub const SATURDAY: Self = Self(1 << 1);

    /// Drops bits the legacy driver does not use.
    pub const fn from_bits_truncate(bits: u8) -> Self {
        Self(bits & 0b1111_1110)
    }

    /// Decodes the repeat byte, rejecting the bit no weekday uses.
    fn decode(bits: u8) -> Option<Self> {
        (bits & !0b1111_1110 == 0).then_some(Self(bits))
    }

    /// The raw repeat byte.
    pub const fn bits(self) -> u8 {
        self.0
    }

    /// Whether every day in `other` is set in this value.
    pub const fn contains(self, other: Self) -> bool {
        self.0 & other.0 == other.0
    }
}

impl std::ops::BitOr for AlarmRepeat {
    type Output = Self;

    fn bitor(self, rhs: Self) -> Self {
        Self(self.0 | rhs.0)
    }
}

/// The wake-up tune an alarm plays.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AlarmWakeUpTune {
    /// Nature.
    Nature,
    /// Glow.
    Glow,
    /// Rhythm.
    Rhythm,
    /// Bloom.
    Bloom,
}

impl AlarmWakeUpTune {
    const fn decode(byte: u8) -> Option<Self> {
        match byte {
            0 => Some(Self::Nature),
            1 => Some(Self::Glow),
            2 => Some(Self::Rhythm),
            3 => Some(Self::Bloom),
            _ => None,
        }
    }

    /// Encodes the tune accepted by the device.
    pub const fn wire(self) -> u8 {
        match self {
            Self::Nature => 0,
            Self::Glow => 1,
            Self::Rhythm => 2,
            Self::Bloom => 3,
        }
    }
}

/// One alarm record from the `14 01` alarm list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Alarm {
    /// Slot id; the legacy driver expects the list to be sorted by it.
    pub id: u8,
    /// Whether the alarm rings.
    pub enabled: bool,
    /// Wake-up time in minutes after midnight.
    pub time: i16,
    /// Days the alarm repeats on.
    pub repeat: AlarmRepeat,
    /// Tune the alarm plays.
    pub wake_up_tune: AlarmWakeUpTune,
    /// Volume percentage, clamped to the legacy range on decode.
    pub volume: u8,
    /// Snooze duration in minutes.
    pub snooze_duration_in_minutes: u8,
}

impl Alarm {
    /// The record the legacy driver creates for a new alarm.
    pub const fn default_with_id(id: u8) -> Self {
        Self {
            id,
            enabled: false,
            time: 0,
            repeat: AlarmRepeat::from_bits_truncate(0),
            wake_up_tune: AlarmWakeUpTune::Nature,
            volume: 50,
            snooze_duration_in_minutes: 10,
        }
    }

    /// Parses one eight-byte record.
    ///
    /// Every field is held to the confirmed format: an unrecognized enable
    /// byte, weekday bit, wake-up tune or out-of-range volume is an invalid
    /// measured record rather than a fallback value, so a read-back cannot
    /// confirm a write it does not actually report.
    pub fn decode(bytes: &[u8]) -> Result<Self, ModelError> {
        let [id, enabled, time_lo, time_hi, repeat, tune, volume, snooze] = bytes else {
            return Err(ModelError::InvalidAlarmList);
        };
        let enabled = decode_flag(*enabled).ok_or(ModelError::InvalidAlarmList)?;
        let repeat = AlarmRepeat::decode(*repeat).ok_or(ModelError::InvalidAlarmList)?;
        let wake_up_tune = AlarmWakeUpTune::decode(*tune).ok_or(ModelError::InvalidAlarmList)?;
        if *volume > ALARM_MAX_VOLUME {
            return Err(ModelError::InvalidAlarmList);
        }
        Ok(Self {
            id: *id,
            enabled,
            time: i16::from_le_bytes([*time_lo, *time_hi]),
            repeat,
            wake_up_tune,
            volume: *volume,
            snooze_duration_in_minutes: *snooze,
        })
    }

    /// Rejects a record outside the ranges the legacy setting handler exposes.
    pub fn validate_request(self) -> Result<(), ModelError> {
        if !(ALARM_MIN_TIME..=ALARM_MAX_TIME).contains(&self.time)
            || self.volume > ALARM_MAX_VOLUME
            || self.snooze_duration_in_minutes > ALARM_MAX_SNOOZE_MINUTES
        {
            return Err(ModelError::InvalidAlarmWrite);
        }
        Ok(())
    }

    /// Encodes the record carried by a `14 81` write.
    pub fn bytes(self) -> [u8; ALARM_LENGTH] {
        let [time_lo, time_hi] = self.time.to_le_bytes();
        [
            self.id,
            u8::from(self.enabled),
            time_lo,
            time_hi,
            self.repeat.bits(),
            self.wake_up_tune.wire(),
            self.volume,
            self.snooze_duration_in_minutes,
        ]
    }
}

/// Checks the alarm-list limits the session relies on.
///
/// The legacy handler creates at most [`MAX_ALARMS`] records and addresses them
/// by position, so a report is only usable when its ids are `0, 1, ...`.
fn validate_alarm_list(alarms: &[Alarm]) -> Result<(), ModelError> {
    if alarms.len() > MAX_ALARMS
        || alarms
            .iter()
            .enumerate()
            .any(|(index, alarm)| usize::from(alarm.id) != index)
    {
        return Err(ModelError::InvalidAlarmList);
    }
    Ok(())
}

/// Parses the `14 01` alarm list.
///
/// Every record is eight bytes, so any other body length is rejected rather
/// than silently truncated. A list beyond the five-record limit or with ids
/// that do not match an addressable slot is rejected as a whole: the session
/// addresses records by position and cannot publish or rewrite such a list.
pub fn decode_alarms(body: &[u8]) -> Result<Vec<Alarm>, ModelError> {
    let (records, remainder) = body.as_chunks::<ALARM_LENGTH>();
    if !remainder.is_empty() {
        return Err(ModelError::InvalidAlarmList);
    }
    let alarms: Vec<Alarm> = records
        .iter()
        .map(|record| Alarm::decode(record))
        .collect::<Result<_, _>>()?;
    validate_alarm_list(&alarms)?;
    Ok(alarms)
}

/// Encodes the body that creates or replaces the given alarm.
pub fn set_alarm_body(alarm: &Alarm) -> [u8; ALARM_LENGTH] {
    alarm.bytes()
}

/// Encodes the `14 82` body that deletes the alarm with this id.
pub fn delete_alarm_body(id: u8) -> [u8; 1] {
    [id]
}

/// Encodes the `15 85` body that sets the post-sleep action.
///
/// The timer fields are the three `FF` sentinels the official app sends so the
/// device leaves the timer alone. [`SleepControlWrite`] keeps this body apart
/// from the timer write, which shares the command.
pub fn post_sleep_audio_body(action: PostSleepAudio) -> [u8; SLEEP_CONTROL_LENGTH] {
    SleepControlWrite::PostSleepAudio(action).encode()
}

/// The alarm list the device reports after creating or replacing `alarm`.
///
/// A new alarm takes the next free id: the legacy handler only appends an alarm
/// when every earlier slot exists, and stops at [`MAX_ALARMS`].
pub fn alarms_after_set(alarms: &[Alarm], alarm: Alarm) -> Result<Vec<Alarm>, ModelError> {
    validate_alarm_list(alarms)?;
    let index = usize::from(alarm.id);
    let mut updated = alarms.to_vec();
    if index < updated.len() {
        updated[index] = alarm;
    } else if index == updated.len() && updated.len() < MAX_ALARMS {
        updated.push(alarm);
    } else {
        return Err(ModelError::InvalidAlarmWrite);
    }
    Ok(updated)
}

/// The alarm list the device reports after deleting the alarm at `id`.
///
/// The legacy driver documents that alarms after the deleted one shift down to
/// take its place and numbers its state by position, so the remaining ids are
/// renumbered.
pub fn alarms_after_delete(alarms: &[Alarm], id: u8) -> Result<Vec<Alarm>, ModelError> {
    validate_alarm_list(alarms)?;
    let index = usize::from(id);
    if index >= alarms.len() {
        return Err(ModelError::InvalidAlarmWrite);
    }
    let mut updated = alarms.to_vec();
    updated.remove(index);
    for (index, alarm) in updated.iter_mut().enumerate() {
        alarm.id = u8::try_from(index).map_err(|_| ModelError::InvalidAlarmList)?;
    }
    Ok(updated)
}

/// A D1301 setting the session can write and confirm from a fresh state.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum D1301Setting {
    /// The current listening mode.
    ListeningMode(ListeningMode),
    /// The listening mode the device selects when it powers on.
    DefaultListeningMode(ListeningMode),
    /// The noise canceling flag.
    NoiseCanceling(bool),
    /// The action applied after the device detects sleep.
    PostSleepAudio(PostSleepAudio),
    /// Whether audio switches once the device detects sleep.
    AutoSwitchOnceAsleep(bool),
    /// Whether the listening-mode prompt is enabled.
    ListeningModePrompt(bool),
    /// Whether the noise-canceling prompt is enabled.
    NoiseCancelingPrompt(bool),
    /// Whether calls are announced while the earbuds listen over Bluetooth.
    IncomingCallsDuringBluetoothMode(bool),
    /// Whether the auto-power-off prompt is enabled.
    AutoPowerOffPrompt(bool),
}

impl D1301Setting {
    /// The wire command that carries this write.
    pub const fn command(self) -> [u8; 2] {
        match self {
            Self::ListeningMode(_) => LISTENING_MODE_COMMAND,
            Self::DefaultListeningMode(_) => DEFAULT_LISTENING_MODE_COMMAND,
            Self::NoiseCanceling(_) => NOISE_CANCELING_COMMAND,
            Self::PostSleepAudio(_) => SLEEP_CONTROL_COMMAND,
            Self::AutoSwitchOnceAsleep(_) => AUTO_SWITCH_ONCE_ASLEEP_COMMAND,
            Self::ListeningModePrompt(_) => LISTENING_MODE_PROMPT_COMMAND,
            Self::NoiseCancelingPrompt(_) => NOISE_CANCELING_PROMPT_COMMAND,
            Self::IncomingCallsDuringBluetoothMode(_) => {
                INCOMING_CALLS_DURING_BLUETOOTH_MODE_COMMAND
            }
            Self::AutoPowerOffPrompt(_) => AUTO_POWER_OFF_PROMPT_COMMAND,
        }
    }

    /// The command body, taken from the legacy builders.
    pub fn write_body(self) -> Vec<u8> {
        match self {
            Self::ListeningMode(mode) => vec![mode.wire()],
            Self::DefaultListeningMode(mode) => vec![mode.wire()],
            Self::NoiseCanceling(enabled) => vec![u8::from(enabled)],
            Self::PostSleepAudio(action) => post_sleep_audio_body(action).to_vec(),
            Self::AutoSwitchOnceAsleep(enabled) => vec![u8::from(enabled)],
            Self::ListeningModePrompt(enabled)
            | Self::NoiseCancelingPrompt(enabled)
            | Self::IncomingCallsDuringBluetoothMode(enabled)
            | Self::AutoPowerOffPrompt(enabled) => vec![u8::from(enabled)],
        }
    }

    /// Whether the write has no acknowledgement and is confirmed by a fresh
    /// state read alone.
    ///
    /// The legacy driver sends these bulk flag writes without waiting for a
    /// response and confirms them by polling the state, so the session must not
    /// require an acknowledgement the driver never reads.
    pub const fn confirms_with_state_read(self) -> bool {
        matches!(
            self,
            Self::ListeningModePrompt(_)
                | Self::NoiseCancelingPrompt(_)
                | Self::IncomingCallsDuringBluetoothMode(_)
                | Self::AutoPowerOffPrompt(_)
        )
    }

    /// Whether the confirmed state carries this setting.
    pub fn is_reported(self, state: DeviceState) -> bool {
        self.observed(state).is_some()
    }

    /// The same setting as reported by a confirmed state.
    pub fn observed(self, state: DeviceState) -> Option<Self> {
        match self {
            Self::ListeningMode(_) => state.listening_mode.map(Self::ListeningMode),
            Self::DefaultListeningMode(_) => {
                state.default_listening_mode.map(Self::DefaultListeningMode)
            }
            Self::NoiseCanceling(_) => state.noise_canceling.map(Self::NoiseCanceling),
            Self::PostSleepAudio(_) => state
                .sleep_audio
                .map(|sleep_audio| Self::PostSleepAudio(sleep_audio.action)),
            Self::AutoSwitchOnceAsleep(_) => state
                .sleep_audio
                .and_then(|sleep_audio| sleep_audio.enabled)
                .map(Self::AutoSwitchOnceAsleep),
            Self::ListeningModePrompt(_) => state
                .settings
                .listening_mode_prompt
                .map(Self::ListeningModePrompt),
            Self::NoiseCancelingPrompt(_) => state
                .settings
                .noise_canceling_prompt
                .map(Self::NoiseCancelingPrompt),
            Self::IncomingCallsDuringBluetoothMode(_) => state
                .settings
                .incoming_calls_during_bluetooth_mode
                .map(Self::IncomingCallsDuringBluetoothMode),
            Self::AutoPowerOffPrompt(_) => state
                .settings
                .auto_power_off_prompt
                .map(Self::AutoPowerOffPrompt),
        }
    }

    /// Whether a confirmed state already reports the requested value.
    pub fn matches(self, state: DeviceState) -> bool {
        self.observed(state) == Some(self)
    }
}

/// Reads the TWS status of the measured layout.
///
/// The legacy parser rejects a host byte outside the two documented sides and
/// treats any non-one connected byte as `false`. A confirmed state keeps an
/// unrecognized connected byte unknown instead, because it cannot select a
/// button action half or serve as an availability answer.
fn decode_tws_status(body: &[u8]) -> Result<(Option<bool>, Option<HostDevice>), ModelError> {
    let [host, connected] = body
        .get(TWS_HOST..=TWS_CONNECTED)
        .and_then(|bytes| <[u8; 2]>::try_from(bytes).ok())
        .ok_or(ModelError::IncompleteState)?;
    let host = match host {
        0 => HostDevice::Left,
        1 => HostDevice::Right,
        _ => return Err(ModelError::InvalidTwsStatus),
    };
    Ok((optional_bool(connected), Some(host)))
}

/// Reads the four button action bytes of the measured layout.
///
/// A half that is neither one of the legacy actions nor the disabled sentinel
/// cannot confirm a write, so that button stays unknown while the other buttons
/// remain usable; an unreadable block reports no buttons at all.
fn decode_buttons(body: &[u8]) -> Option<FamilyButtonConfiguration> {
    let bytes = body.get(BUTTONS)?;
    let mut buttons = FamilyButtonConfiguration::new();
    for (button, byte) in BUTTON_ORDER.into_iter().zip(bytes) {
        let status = FamilyButtonStatus::tws_low_bits(None, *byte);
        let known =
            |action: u8| action == crate::DISABLED_ACTION || BUTTON_ACTION_IDS.contains(&action);
        if known(status.connected_action) && known(status.disconnected_action) {
            buttons.set(button, status);
        }
    }
    Some(buttons)
}

/// Reads the model serial from the measured state layout.
pub(crate) fn state_serial(body: &[u8]) -> Result<RedactedSerial<'_>, ModelError> {
    if body.len() < STATE_LENGTH {
        return Err(ModelError::IncompleteState);
    }
    RedactedSerial::parse(&body[STATE_SERIAL])
}

/// Whether the body has the measured 150-byte D1301 layout.
pub fn has_confirmed_layout(body: &[u8]) -> bool {
    body.len() == STATE_LENGTH
}

/// Decodes the state response of a device identified as D1301.
pub fn decode_state(body: &[u8]) -> Result<DeviceState, ModelError> {
    if body.len() < STATE_LENGTH {
        return Err(ModelError::IncompleteState);
    }
    if !state_serial(body)?.identifies(ModelDriver::D1301) {
        return Err(ModelError::UnknownModel);
    }
    let (tws_connected, host_device) = decode_tws_status(body)?;
    // The tap-controls flag is the inverted buttons-enabled setting of the
    // legacy registration, so the confirmed state stores the enabled value.
    let buttons_enabled = decode_flag(body[TAP_CONTROLS_DISABLED]).map(|disabled| !disabled);
    Ok(DeviceState {
        extended_sound_modes: None,
        anc_personalized_to_ear_canal: None,
        model: ModelDriver::D1301,
        battery: BatteryLevels {
            device: None,
            left: battery_percent(body[BATTERY_LEFT], BATTERY_SCALE, BATTERY_OFFSET)?,
            right: battery_percent(body[BATTERY_RIGHT], BATTERY_SCALE, BATTERY_OFFSET)?,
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
        tws_connected,
        host_device,
        buttons: None,
        family_buttons: decode_buttons(body),
        touch_tone: None,
        side_tone: None,
        gaming_mode: None,
        auto_power_off: None,
        listening_mode: ListeningMode::decode(body[LISTENING_MODE]),
        default_listening_mode: ListeningMode::decode(body[DEFAULT_LISTENING_MODE]),
        // Unrecognized flag bytes are unknown, not a confirmed off value.
        noise_canceling: decode_flag(body[NOISE_CANCELING]),
        sleep_audio: PostSleepAudio::decode(body[POST_SLEEP_AUDIO]).map(|action| SleepAudio {
            enabled: decode_flag(body[AUTO_SWITCH_ONCE_ASLEEP]),
            action,
        }),
        case_features: None,
        ldac: None,
        voice_prompt: None,
        wearing_detection: None,
        dual_connections: None,
        spatial_audio: None,
        sound_leak_compensation: None,
        surround_sound: None,
        touch_lock: None,
        case_language: None,
        press_sensitivity: None,
        firmware_device: None,
        firmware_left: FirmwareVersion::parse(&body[FIRMWARE_LEFT])?,
        firmware_right: FirmwareVersion::parse(&body[FIRMWARE_RIGHT])?,
        firmware_case: None,
        tws_status: None,
        dual_buttons: None,
        ambient_sound_mode_cycle: None,
        easy_chat: None,
        air_pressure: None,
        settings: SettingsSnapshot {
            buttons_enabled,
            low_battery_prompt: decode_flag(body[LOW_BATTERY_PROMPT]),
            auto_power_off_prompt: decode_flag(body[AUTO_POWER_OFF_PROMPT]),
            listening_mode_prompt: decode_flag(body[LISTENING_MODE_PROMPT]),
            noise_canceling_prompt: decode_flag(body[NOISE_CANCELING_PROMPT]),
            incoming_calls_during_bluetooth_mode: decode_flag(
                body[INCOMING_CALLS_DURING_BLUETOOTH_MODE],
            ),
            ..SettingsSnapshot::default()
        },
        paired: None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const PAUSE_STATE: &[u8] = include_bytes!("../../../data/d1301-post-sleep-pause.bin");

    fn state_body(fixture: &[u8]) -> &[u8] {
        assert_eq!(fixture[5..7], [0x01, 0x01]);
        &fixture[9..fixture.len() - 1]
    }

    #[test]
    fn decodes_the_captured_pause_state() {
        let body = state_body(PAUSE_STATE);
        assert_eq!(body.len(), STATE_LENGTH);
        let state = decode_state(body).expect("captured state");
        assert_eq!(state.model, ModelDriver::D1301);
        assert_eq!(state.battery.left, Some(100));
        assert_eq!(state.battery.right, Some(100));
        assert_eq!(
            state.firmware_left.map(|firmware| firmware.to_string()),
            Some("01.91".to_owned())
        );
        assert_eq!(
            state.firmware_right.map(|firmware| firmware.to_string()),
            Some("01.91".to_owned())
        );
        assert_eq!(state.listening_mode, Some(ListeningMode::Bluetooth));
        assert_eq!(state.default_listening_mode, Some(ListeningMode::Bluetooth));
        assert_eq!(state.noise_canceling, Some(false));
        assert_eq!(
            state.sleep_audio,
            Some(SleepAudio {
                enabled: Some(true),
                action: PostSleepAudio::Pause,
            })
        );
    }

    #[test]
    fn confirmed_layout_requires_the_captured_body_length() {
        let body = state_body(PAUSE_STATE);
        assert!(ModelDriver::D1301.decode_confirmed_state(body).is_some());
        assert!(
            ModelDriver::D1301
                .decode_confirmed_state(&body[..STATE_LENGTH - 1])
                .is_none()
        );
        let mut longer = body.to_vec();
        longer.push(0);
        assert!(ModelDriver::D1301.decode_confirmed_state(&longer).is_none());
    }

    #[test]
    fn rejects_a_state_whose_serial_is_not_the_model() {
        let mut body = state_body(PAUSE_STATE).to_vec();
        body[STATE_SERIAL].copy_from_slice(b"3949TEST00000000");
        assert_eq!(decode_state(&body), Err(ModelError::UnknownModel));
    }

    #[test]
    fn decodes_and_encodes_the_auto_stop_timer_reference() {
        let body = [0, 30, 0, 1, 60, 0, 0, 0];
        let timer = AutoStopTimer::decode(&body).expect("captured timer report");
        assert_eq!(
            timer,
            AutoStopTimer {
                enabled: Some(false),
                duration_minutes: 30,
                unknown: 1,
                time_left_seconds: 60,
            }
        );
        // The write preserves the captured unidentified byte and the duration.
        let setting = AutoStopTimerSetting {
            enabled: true,
            duration_minutes: 45,
        };
        assert_eq!(setting.validate(), Ok(()));
        assert!(setting.matches(AutoStopTimer {
            enabled: Some(true),
            duration_minutes: 45,
            ..timer
        }));
        assert!(
            !setting.matches(timer),
            "the old report does not confirm it"
        );
        assert_eq!(
            SleepControlWrite::AutoStopTimer {
                setting,
                unknown: timer.unknown,
            }
            .encode(),
            [1, 45, 0, 1],
            "the legacy builder repeats the saved final byte"
        );
        assert_eq!(
            SleepControlWrite::AutoStopTimer {
                setting: AutoStopTimerSetting {
                    enabled: false,
                    duration_minutes: 30,
                },
                unknown: 1,
            }
            .encode(),
            [0, 30, 0, 1],
            "disabling keeps the configured duration"
        );
        for duration_minutes in [0, 241] {
            assert_eq!(
                AutoStopTimerSetting {
                    enabled: true,
                    duration_minutes,
                }
                .validate(),
                Err(ModelError::InvalidAutoStopTimer)
            );
        }
    }

    #[test]
    fn an_undocumented_timer_flag_byte_is_unknown() {
        let timer = AutoStopTimer::decode(&[2, 30, 0, 1, 60, 0, 0, 0])
            .expect("the remaining fields still decode");
        assert_eq!(timer.enabled, None);
    }

    #[test]
    fn the_two_15_85_bodies_stay_apart() {
        let timer = SleepControlWrite::AutoStopTimer {
            setting: AutoStopTimerSetting {
                enabled: true,
                duration_minutes: 45,
            },
            unknown: 1,
        };
        let action = SleepControlWrite::PostSleepAudio(PostSleepAudio::Pause);
        assert_eq!(timer.encode(), [1, 45, 0, 1]);
        assert_eq!(action.encode(), [0xFF, 0xFF, 0xFF, 0]);
        assert_ne!(timer.encode(), action.encode());
        assert_eq!(SleepControlWrite::decode(&timer.encode()), Ok(timer));
        assert_eq!(SleepControlWrite::decode(&action.encode()), Ok(action));
        // The timer enable flag is one byte, so the sentinel shape is unique.
        assert_eq!(
            SleepControlWrite::decode(&[0xFF, 0xFF, 0xFF, 0]),
            Ok(SleepControlWrite::PostSleepAudio(PostSleepAudio::Pause))
        );
        assert_eq!(
            SleepControlWrite::decode(&[2, 45, 0, 1]),
            Err(ModelError::InvalidSleepControl)
        );
        assert_eq!(
            SleepControlWrite::decode(&[1]),
            Err(ModelError::InvalidSleepControl)
        );
    }

    #[test]
    fn an_undocumented_state_flag_is_unknown() {
        let mut body = state_body(PAUSE_STATE).to_vec();
        body[NOISE_CANCELING] = 0x7F;
        let state = decode_state(&body).expect("captured state with one unknown flag");
        assert_eq!(state.noise_canceling, None);
        assert_eq!(
            D1301Setting::NoiseCanceling(false).observed(state),
            None,
            "an unknown flag cannot confirm an off write"
        );

        let mut body = state_body(PAUSE_STATE).to_vec();
        body[AUTO_SWITCH_ONCE_ASLEEP] = 0x7F;
        let state = decode_state(&body).expect("captured state with one unknown flag");
        assert_eq!(
            state.sleep_audio,
            Some(SleepAudio {
                enabled: None,
                action: PostSleepAudio::Pause,
            })
        );
        assert_eq!(
            D1301Setting::AutoSwitchOnceAsleep(false).observed(state),
            None
        );

        let mut body = state_body(PAUSE_STATE).to_vec();
        body[POST_SLEEP_AUDIO] = 2;
        let state = decode_state(&body).expect("captured state with an unknown action");
        assert_eq!(state.sleep_audio, None);
    }

    #[test]
    fn unknown_alarm_fields_are_invalid_records() {
        // enable byte 2, tune 4, repeat bit 0 and volume 101 are not confirmed.
        for record in [
            [0, 2, 0, 0, 0, 0, 50, 10],
            [0, 1, 0, 0, 0, 4, 50, 10],
            [0, 1, 0, 0, 1, 0, 50, 10],
            [0, 1, 0, 0, 0, 0, 101, 10],
        ] {
            assert_eq!(decode_alarms(&record), Err(ModelError::InvalidAlarmList));
        }
    }

    #[test]
    fn alarm_requests_outside_the_legacy_ranges_are_rejected() {
        let base = Alarm {
            id: 0,
            enabled: true,
            time: 60,
            repeat: AlarmRepeat::from_bits_truncate(0),
            wake_up_tune: AlarmWakeUpTune::Nature,
            volume: 50,
            snooze_duration_in_minutes: 10,
        };
        assert_eq!(base.validate_request(), Ok(()));
        for invalid in [
            Alarm { time: -1, ..base },
            Alarm {
                time: 24 * 60,
                ..base
            },
            Alarm {
                snooze_duration_in_minutes: 11,
                ..base
            },
        ] {
            assert_eq!(
                invalid.validate_request(),
                Err(ModelError::InvalidAlarmWrite)
            );
        }
    }

    #[test]
    fn the_alarm_list_after_a_captured_write_matches_the_published_change() {
        let filled_body: &[u8] = &[0, 0, 149, 1, 0, 3, 50, 10, 1, 1, 149, 2, 128, 0, 75, 5];
        let filled = decode_alarms(filled_body).expect("captured alarm list");
        // `set_alarm_updates_an_existing_alarm` from the legacy builder tests.
        let updated = Alarm {
            id: 0,
            enabled: true,
            time: 465,
            repeat: AlarmRepeat::from_bits_truncate(0),
            wake_up_tune: AlarmWakeUpTune::Glow,
            volume: 50,
            snooze_duration_in_minutes: 5,
        };
        // `d1301-alarms-changed.bin` is the published, derived post-update list.
        let changed: &[u8] = &[0, 1, 209, 1, 0, 1, 50, 5, 1, 1, 149, 2, 128, 0, 75, 5];
        assert_eq!(
            alarms_after_set(&filled, updated),
            decode_alarms(changed),
            "the captured update replaces slot 0"
        );

        // The legacy driver only appends the next free id and caps the list.
        let created = Alarm {
            id: 2,
            ..Alarm::default_with_id(2)
        };
        assert_eq!(
            alarms_after_set(&filled, created).map(|alarms| alarms.len()),
            Ok(3)
        );
        assert_eq!(
            alarms_after_set(&filled, Alarm::default_with_id(4)),
            Err(ModelError::InvalidAlarmWrite),
            "a gap before the new alarm is not allowed"
        );
        let full: Vec<Alarm> = (0..MAX_ALARMS as u8).map(Alarm::default_with_id).collect();
        assert_eq!(
            alarms_after_set(&full, Alarm::default_with_id(MAX_ALARMS as u8)),
            Err(ModelError::InvalidAlarmWrite)
        );

        // Deleting the last alarm leaves the earlier list unchanged.
        assert_eq!(alarms_after_delete(&filled, 1), Ok(vec![filled[0]]));
        // Deleting the first alarm shifts the next record into its slot.
        assert_eq!(
            alarms_after_delete(&filled, 0),
            Ok(vec![Alarm { id: 0, ..filled[1] }])
        );
        assert_eq!(
            alarms_after_delete(&filled, 2),
            Err(ModelError::InvalidAlarmWrite)
        );
    }

    #[test]
    fn alarm_records_round_trip_the_captured_list() {
        let filled: &[u8] = &[0, 0, 149, 1, 0, 3, 50, 10, 1, 1, 149, 2, 128, 0, 75, 5];
        let alarms = decode_alarms(filled).expect("captured alarm list");
        assert_eq!(alarms.len(), 2);
        assert_eq!(
            alarms[0],
            Alarm {
                id: 0,
                enabled: false,
                time: 405,
                repeat: AlarmRepeat::from_bits_truncate(0),
                wake_up_tune: AlarmWakeUpTune::Bloom,
                volume: 50,
                snooze_duration_in_minutes: 10,
            }
        );
        assert_eq!(
            alarms[1],
            Alarm {
                id: 1,
                enabled: true,
                time: 661,
                repeat: AlarmRepeat::SUNDAY,
                wake_up_tune: AlarmWakeUpTune::Nature,
                volume: 75,
                snooze_duration_in_minutes: 5,
            }
        );
        let encoded: Vec<u8> = alarms.iter().flat_map(|alarm| alarm.bytes()).collect();
        assert_eq!(encoded, filled);
        assert_eq!(decode_alarms(&[]), Ok(Vec::new()));
    }

    #[test]
    fn captured_alarm_writes_match_the_legacy_bodies() {
        // `set_alarm_matches_a_captured_packet` from the legacy builder tests.
        let created = Alarm {
            id: 1,
            enabled: true,
            time: 560,
            repeat: AlarmRepeat::SATURDAY | AlarmRepeat::SUNDAY,
            wake_up_tune: AlarmWakeUpTune::Nature,
            volume: 50,
            snooze_duration_in_minutes: 10,
        };
        assert_eq!(
            set_alarm_body(&created),
            [0x01, 0x01, 0x30, 0x02, 0x82, 0x00, 0x32, 0x0A]
        );
        // `set_alarm_updates_an_existing_alarm` from the same tests.
        let updated = Alarm {
            id: 0,
            enabled: true,
            time: 465,
            repeat: AlarmRepeat::from_bits_truncate(0),
            wake_up_tune: AlarmWakeUpTune::Glow,
            volume: 50,
            snooze_duration_in_minutes: 5,
        };
        assert_eq!(
            set_alarm_body(&updated),
            [0x00, 0x01, 0xD1, 0x01, 0x00, 0x01, 0x32, 0x05]
        );
        assert_eq!(delete_alarm_body(1), [0x01]);
    }

    #[test]
    fn rejects_an_alarm_list_that_is_not_whole_records() {
        assert_eq!(decode_alarms(&[0; 7]), Err(ModelError::InvalidAlarmList));
        assert_eq!(decode_alarms(&[0; 9]), Err(ModelError::InvalidAlarmList));
    }

    #[test]
    fn rejects_an_alarm_list_that_exceeds_the_legacy_limit() {
        // The legacy handler creates at most MAX_ALARMS records, and a longer
        // list cannot be addressed by position or renumbered without overflow.
        let body: Vec<u8> = (0..=MAX_ALARMS as u8)
            .flat_map(|id| Alarm::default_with_id(id).bytes())
            .collect();
        assert_eq!(decode_alarms(&body), Err(ModelError::InvalidAlarmList));
    }

    #[test]
    fn rejects_an_alarm_list_whose_ids_are_not_sequential() {
        // A delete request carries the id, while the legacy list is addressed by
        // position: duplicate or gapped ids would remove the wrong record.
        for ids in [[0, 0], [1, 2], [0, 2]] {
            let body: Vec<u8> = ids
                .into_iter()
                .flat_map(|id| Alarm::default_with_id(id).bytes())
                .collect();
            assert_eq!(
                decode_alarms(&body),
                Err(ModelError::InvalidAlarmList),
                "ids {ids:?}"
            );
        }
    }

    #[test]
    fn write_helpers_reject_an_invalid_alarm_list_instead_of_panicking() {
        // The session only passes a decoded list, but the helpers must not trust
        // an id used as an index: renumbering 258 hand-built records used to
        // overflow u8 and panic.
        let oversized: Vec<Alarm> = (0..258u16)
            .map(|id| Alarm::default_with_id(id as u8))
            .collect();
        assert_eq!(
            alarms_after_delete(&oversized, 0),
            Err(ModelError::InvalidAlarmList)
        );
        assert_eq!(
            alarms_after_set(&oversized, Alarm::default_with_id(0)),
            Err(ModelError::InvalidAlarmList)
        );
        let duplicate = vec![Alarm::default_with_id(0), Alarm::default_with_id(0)];
        assert_eq!(
            alarms_after_delete(&duplicate, 0),
            Err(ModelError::InvalidAlarmList)
        );
    }

    #[test]
    fn post_sleep_audio_write_keeps_the_timer_sentinels() {
        assert_eq!(
            post_sleep_audio_body(PostSleepAudio::Pause),
            [0xFF, 0xFF, 0xFF, 0x00]
        );
        assert_eq!(
            post_sleep_audio_body(PostSleepAudio::PlayLocal),
            [0xFF, 0xFF, 0xFF, 0x01]
        );
    }

    #[test]
    fn settings_map_to_the_legacy_commands_and_bodies() {
        assert_eq!(
            D1301Setting::ListeningMode(ListeningMode::Local)
                .command()
                .to_vec(),
            [0x01, 0xA9]
        );
        assert_eq!(
            D1301Setting::DefaultListeningMode(ListeningMode::Local).write_body(),
            vec![1]
        );
        assert_eq!(D1301Setting::NoiseCanceling(true).write_body(), vec![1]);
        assert_eq!(
            D1301Setting::PostSleepAudio(PostSleepAudio::PlayLocal).write_body(),
            vec![0xFF, 0xFF, 0xFF, 1]
        );
        assert_eq!(
            D1301Setting::AutoSwitchOnceAsleep(false).write_body(),
            vec![0]
        );
    }

    #[test]
    fn setting_matches_only_the_reported_value() {
        let body = state_body(PAUSE_STATE);
        let state = decode_state(body).expect("captured state");
        assert!(D1301Setting::PostSleepAudio(PostSleepAudio::Pause).matches(state));
        assert!(!D1301Setting::PostSleepAudio(PostSleepAudio::PlayLocal).matches(state));
        assert!(D1301Setting::AutoSwitchOnceAsleep(true).matches(state));
        assert!(!D1301Setting::AutoSwitchOnceAsleep(false).matches(state));
        assert!(D1301Setting::ListeningMode(ListeningMode::Bluetooth).matches(state));
        assert!(!D1301Setting::ListeningMode(ListeningMode::Local).matches(state));
        assert!(D1301Setting::NoiseCanceling(false).matches(state));
        assert_eq!(
            D1301Setting::NoiseCanceling(true).observed(state),
            Some(D1301Setting::NoiseCanceling(false))
        );
    }
}

//! The alarm and auto-stop helpers of the setting catalog.

use std::borrow::Cow;

use itertools::Itertools;
use openscl4_models::{Alarm, AlarmRepeat, AlarmWakeUpTune, AutoStopTimerSetting};
use openscl4_session::SessionCommand;

use crate::{
    i18n::fl,
    settings::{Select, Setting, SettingId, Value},
};

use super::labels::localized_option_label;
use super::{CommandTranslationError, MAX_ALARMS, Readout, i32_range, select, toggle};

pub(super) fn targeted_setting(readout: &Readout, setting_id: SettingId) -> Option<Setting> {
    use SettingId as Id;
    match setting_id {
        Id::AutoStopTimer => {
            let timer = readout.auto_stop_timer?;
            let enabled = timer.enabled?;
            Some(toggle(enabled))
        }
        Id::AutoStopTimerDuration => {
            let timer = readout.auto_stop_timer?;
            // Writing the duration repeats the current enable flag. An unknown flag cannot be
            // confirmed, so neither a partial control nor a command that would be refused after the
            // click is published; the timer row itself is already absent in that case.
            let _enabled = timer.enabled?;
            Some(i32_range(
                1,
                i32::from(openscl4_models::d1301::AUTO_STOP_TIMER_MAX_MINUTES),
                1,
                i32::from(timer.duration_minutes),
            ))
        }
        Id::CreateAlarm => readout
            .alarms
            .as_ref()
            .filter(|alarms| alarms.len() < MAX_ALARMS)
            .map(|_| Setting::Action),
        _ => {
            let (index, field) = alarm_field(setting_id)?;
            let alarms = readout.alarms.as_ref()?;
            let alarm = alarms.get(index)?;
            Some(match field {
                AlarmField::Delete => Setting::Action,
                AlarmField::Enabled => toggle(alarm.enabled),
                AlarmField::Time => Setting::TimeOfDay {
                    minutes_after_midnight: i32::from(alarm.time),
                },
                // The alarm repeat days are a multi-select value: the command line writes the chosen codes through
                // `SetAlarm`, while the closed desktop pilot renders the confirmed list read-only because its row
                // model has no multi-select control. The limitation is declared in `desktop/src/pilot/app_settings.rs`
                // and `docs/development.md`; it is not a dropped setting.
                AlarmField::Repeat => Setting::MultiSelect {
                    setting: Select {
                        options: ALARM_DAYS.iter().map(|day| Cow::Borrowed(*day)).collect(),
                        localized_options: ALARM_DAYS
                            .iter()
                            .map(|day| localized_option_label(day))
                            .collect(),
                    },
                    values: ALARM_DAYS
                        .iter()
                        .zip(ALARM_DAY_BITS)
                        .filter(|(_, bit)| alarm.repeat.contains(*bit))
                        .map(|(day, _)| Cow::Borrowed(*day))
                        .collect(),
                },
                AlarmField::WakeUpTune => select(&ALARM_TUNES, alarm_tune_code(alarm.wake_up_tune)),
                AlarmField::Volume => i32_range(0, 100, 1, i32::from(alarm.volume)),
                AlarmField::SnoozeDuration => i32_range(
                    0,
                    i32::from(openscl4_models::d1301::ALARM_MAX_SNOOZE_MINUTES),
                    1,
                    i32::from(alarm.snooze_duration_in_minutes),
                ),
            })
        }
    }
}

pub(super) fn targeted_command(
    readout: &Readout,
    setting_id: SettingId,
    value: &Value,
) -> Result<SessionCommand, CommandTranslationError> {
    use SettingId as Id;
    match setting_id {
        Id::AutoStopTimer => {
            let timer = readout.auto_stop_timer.ok_or(CommandTranslationError)?;
            let enabled = value.try_as_bool().map_err(|_| CommandTranslationError)?;
            Ok(SessionCommand::SetAutoStopTimer(AutoStopTimerSetting {
                enabled,
                duration_minutes: timer.duration_minutes,
            }))
        }
        Id::AutoStopTimerDuration => {
            let timer = readout.auto_stop_timer.ok_or(CommandTranslationError)?;
            let enabled = timer.enabled.ok_or(CommandTranslationError)?;
            let duration_minutes =
                i16::try_from(value.try_as_i32().map_err(|_| CommandTranslationError)?)
                    .map_err(|_| CommandTranslationError)?;
            Ok(SessionCommand::SetAutoStopTimer(AutoStopTimerSetting {
                enabled,
                duration_minutes,
            }))
        }
        Id::CreateAlarm => {
            let alarms = readout.alarms.as_ref().ok_or(CommandTranslationError)?;
            if alarms.len() >= MAX_ALARMS {
                return Err(CommandTranslationError);
            }
            let id = u8::try_from(alarms.len()).map_err(|_| CommandTranslationError)?;
            Ok(SessionCommand::SetAlarm(Alarm::default_with_id(id)))
        }
        _ => {
            let (index, field) = alarm_field(setting_id).ok_or(CommandTranslationError)?;
            let alarms = readout.alarms.as_ref().ok_or(CommandTranslationError)?;
            let mut alarm = match alarms.get(index) {
                Some(alarm) => *alarm,
                None if index == alarms.len() && alarms.len() < MAX_ALARMS => {
                    Alarm::default_with_id(
                        u8::try_from(index).map_err(|_| CommandTranslationError)?,
                    )
                }
                None => return Err(CommandTranslationError),
            };
            match field {
                AlarmField::Delete => {
                    if index >= alarms.len() {
                        return Err(CommandTranslationError);
                    }
                    return Ok(SessionCommand::DeleteAlarm(
                        u8::try_from(index).map_err(|_| CommandTranslationError)?,
                    ));
                }
                AlarmField::Enabled => {
                    alarm.enabled = value.try_as_bool().map_err(|_| CommandTranslationError)?;
                }
                AlarmField::Time => {
                    alarm.time =
                        i16::try_from(value.try_as_i32().map_err(|_| CommandTranslationError)?)
                            .map_err(|_| CommandTranslationError)?;
                }
                AlarmField::Repeat => {
                    let days = match value {
                        Value::StringVec(days) => days,
                        _ => return Err(CommandTranslationError),
                    };
                    let mut repeat = AlarmRepeat::from_bits_truncate(0);
                    for day in days {
                        let bit = ALARM_DAYS
                            .iter()
                            .position(|name| name.eq_ignore_ascii_case(day))
                            .and_then(|position| ALARM_DAY_BITS.get(position))
                            .ok_or(CommandTranslationError)?;
                        repeat = repeat | *bit;
                    }
                    alarm.repeat = repeat;
                }
                AlarmField::WakeUpTune => {
                    let code = value.try_as_str().map_err(|_| CommandTranslationError)?;
                    alarm.wake_up_tune =
                        parse_alarm_wake_up_tune(code).ok_or(CommandTranslationError)?;
                }
                AlarmField::Volume => {
                    alarm.volume =
                        u8::try_from(value.try_as_i32().map_err(|_| CommandTranslationError)?)
                            .map_err(|_| CommandTranslationError)?;
                }
                AlarmField::SnoozeDuration => {
                    alarm.snooze_duration_in_minutes =
                        u8::try_from(value.try_as_i32().map_err(|_| CommandTranslationError)?)
                            .map_err(|_| CommandTranslationError)?;
                }
            }
            Ok(SessionCommand::SetAlarm(alarm))
        }
    }
}

/// The alarm days in the legacy repeat order.
const ALARM_DAYS: [&str; 7] = [
    "Sunday",
    "Monday",
    "Tuesday",
    "Wednesday",
    "Thursday",
    "Friday",
    "Saturday",
];

pub(super) fn localized_alarm_repeat(
    setting_id: SettingId,
    days: &[Cow<'_, str>],
) -> Option<String> {
    let (_, AlarmField::Repeat) = alarm_field(setting_id)? else {
        return None;
    };
    if days.is_empty() {
        return Some(fl!("none"));
    }
    Some(
        days.iter()
            .map(|day| {
                if ALARM_DAYS.contains(&day.as_ref()) {
                    localized_option_label(day)
                } else {
                    day.to_string()
                }
            })
            .join(", "),
    )
}

/// The repeat bit of every alarm day, in [`ALARM_DAYS`] order.
const ALARM_DAY_BITS: [AlarmRepeat; 7] = [
    AlarmRepeat::SUNDAY,
    AlarmRepeat::MONDAY,
    AlarmRepeat::TUESDAY,
    AlarmRepeat::WEDNESDAY,
    AlarmRepeat::THURSDAY,
    AlarmRepeat::FRIDAY,
    AlarmRepeat::SATURDAY,
];
/// The alarm wake-up tunes in the legacy identifier order.
const ALARM_TUNES: [&str; 4] = ["Nature", "Glow", "Rhythm", "Bloom"];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum AlarmField {
    Delete,
    Enabled,
    Time,
    Repeat,
    WakeUpTune,
    Volume,
    SnoozeDuration,
}

fn alarm_field(setting_id: SettingId) -> Option<(usize, AlarmField)> {
    use SettingId as Id;
    Some(match setting_id {
        Id::DeleteAlarm1 => (0, AlarmField::Delete),
        Id::DeleteAlarm2 => (1, AlarmField::Delete),
        Id::DeleteAlarm3 => (2, AlarmField::Delete),
        Id::DeleteAlarm4 => (3, AlarmField::Delete),
        Id::DeleteAlarm5 => (4, AlarmField::Delete),
        Id::Alarm1Enabled => (0, AlarmField::Enabled),
        Id::Alarm1Time => (0, AlarmField::Time),
        Id::Alarm1Repeat => (0, AlarmField::Repeat),
        Id::Alarm1WakeUpTune => (0, AlarmField::WakeUpTune),
        Id::Alarm1Volume => (0, AlarmField::Volume),
        Id::Alarm1SnoozeDuration => (0, AlarmField::SnoozeDuration),
        Id::Alarm2Enabled => (1, AlarmField::Enabled),
        Id::Alarm2Time => (1, AlarmField::Time),
        Id::Alarm2Repeat => (1, AlarmField::Repeat),
        Id::Alarm2WakeUpTune => (1, AlarmField::WakeUpTune),
        Id::Alarm2Volume => (1, AlarmField::Volume),
        Id::Alarm2SnoozeDuration => (1, AlarmField::SnoozeDuration),
        Id::Alarm3Enabled => (2, AlarmField::Enabled),
        Id::Alarm3Time => (2, AlarmField::Time),
        Id::Alarm3Repeat => (2, AlarmField::Repeat),
        Id::Alarm3WakeUpTune => (2, AlarmField::WakeUpTune),
        Id::Alarm3Volume => (2, AlarmField::Volume),
        Id::Alarm3SnoozeDuration => (2, AlarmField::SnoozeDuration),
        Id::Alarm4Enabled => (3, AlarmField::Enabled),
        Id::Alarm4Time => (3, AlarmField::Time),
        Id::Alarm4Repeat => (3, AlarmField::Repeat),
        Id::Alarm4WakeUpTune => (3, AlarmField::WakeUpTune),
        Id::Alarm4Volume => (3, AlarmField::Volume),
        Id::Alarm4SnoozeDuration => (3, AlarmField::SnoozeDuration),
        Id::Alarm5Enabled => (4, AlarmField::Enabled),
        Id::Alarm5Time => (4, AlarmField::Time),
        Id::Alarm5Repeat => (4, AlarmField::Repeat),
        Id::Alarm5WakeUpTune => (4, AlarmField::WakeUpTune),
        Id::Alarm5Volume => (4, AlarmField::Volume),
        Id::Alarm5SnoozeDuration => (4, AlarmField::SnoozeDuration),
        _ => return None,
    })
}

fn alarm_tune_code(tune: AlarmWakeUpTune) -> &'static str {
    match tune {
        AlarmWakeUpTune::Nature => "Nature",
        AlarmWakeUpTune::Glow => "Glow",
        AlarmWakeUpTune::Rhythm => "Rhythm",
        AlarmWakeUpTune::Bloom => "Bloom",
    }
}

fn parse_alarm_wake_up_tune(code: &str) -> Option<AlarmWakeUpTune> {
    [
        AlarmWakeUpTune::Nature,
        AlarmWakeUpTune::Glow,
        AlarmWakeUpTune::Rhythm,
        AlarmWakeUpTune::Bloom,
    ]
    .into_iter()
    .find(|tune| alarm_tune_code(*tune).eq_ignore_ascii_case(code))
}

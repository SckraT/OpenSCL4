//! Whether a setting can be changed in the device's current state, as the device reports it.

use openscq30_i18n_macros::Translate;

use crate::settings::{Setting, SettingId};

use super::{
    SettingMap,
    battery::{BOTH_EARBUDS_SETTING_IDS, is_only_one_earbud_connected},
};

/// Why a setting cannot be changed in the current state.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize, Translate)]
#[serde(rename_all = "camelCase")]
pub enum AvailabilityReason {
    #[translate("setting-availability-requires-both-earbuds")]
    RequiresBothEarbuds,
    #[translate("setting-availability-no-read-back")]
    NoReadBack,
    /// The client has no device state to decide from, such as before a snapshot reaches the client.
    #[translate("setting-availability-no-device-state")]
    NoDeviceState,
    /// The model reports the value read-only and exposes no write for it.
    #[translate("setting-availability-model-without-write")]
    ModelWithoutWrite,
}

/// What a setting allows in the device's current state.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SettingAvailability {
    Available,
    ReadOnly { reason: AvailabilityReason },
    Unavailable { reason: AvailabilityReason },
}

/// The availability of a setting reported by the device's current state.
pub fn setting_availability(settings: &SettingMap, setting_id: &str) -> SettingAvailability {
    if is_only_one_earbud_connected(settings) {
        if BOTH_EARBUDS_SETTING_IDS.contains(&setting_id) {
            return SettingAvailability::Unavailable {
                reason: AvailabilityReason::RequiresBothEarbuds,
            };
        }
        if setting_id == "ldac" {
            return SettingAvailability::ReadOnly {
                reason: AvailabilityReason::RequiresBothEarbuds,
            };
        }
    }
    if setting_id == "volumeAdjustments"
        && matches!(
            settings.get(&SettingId::VolumeAdjustments),
            Some(Setting::Equalizer {
                read_only: true,
                ..
            })
        )
    {
        return SettingAvailability::ReadOnly {
            reason: AvailabilityReason::ModelWithoutWrite,
        };
    }
    SettingAvailability::Available
}

/// The availability of LDAC from the confirmed facts a modular-core client holds.
///
/// The modular core reports the same measured facts as the legacy setting map: whether the model reports the
/// flag and whether a fresh read-back can confirm a change. Both clients decide from those facts, so the
/// read-only reason and its wording stay here instead of being copied into a client.
///
/// A state that reports no flag has no readable value, so it offers no control. A reported flag that cannot be
/// changed is read-only with [`AvailabilityReason::RequiresBothEarbuds`], the shared client rule for LDAC.
pub const fn ldac_availability(reports_value: bool, write_available: bool) -> SettingAvailability {
    if !reports_value {
        return SettingAvailability::Unavailable {
            reason: AvailabilityReason::NoReadBack,
        };
    }
    if write_available {
        SettingAvailability::Available
    } else {
        SettingAvailability::ReadOnly {
            reason: AvailabilityReason::RequiresBothEarbuds,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::{Setting, SettingId};

    fn information(value: &str) -> Setting {
        Setting::Information {
            value: value.to_string(),
            translated_value: value.to_string(),
        }
    }

    fn one_earbud() -> SettingMap {
        SettingMap::from([(SettingId::TwsStatus, information("Disconnected"))])
    }

    fn both_earbuds() -> SettingMap {
        SettingMap::from([(SettingId::TwsStatus, information("Connected"))])
    }

    fn with_multipoint(settings: &mut SettingMap, enabled: bool) {
        settings.insert(
            SettingId::DualConnections,
            Setting::Toggle { value: enabled },
        );
    }

    #[test]
    fn ldac_can_be_read_but_not_changed_with_one_earbud() {
        assert_eq!(
            SettingAvailability::ReadOnly {
                reason: AvailabilityReason::RequiresBothEarbuds
            },
            setting_availability(&one_earbud(), "ldac")
        );
    }

    #[test]
    fn equalizer_settings_are_unavailable_with_one_earbud() {
        for id in BOTH_EARBUDS_SETTING_IDS {
            assert_eq!(
                SettingAvailability::Unavailable {
                    reason: AvailabilityReason::RequiresBothEarbuds
                },
                setting_availability(&one_earbud(), id),
                "{id}"
            );
        }
    }

    #[test]
    fn every_other_setting_stays_available_with_one_earbud() {
        for id in [
            "ambientSoundMode",
            "transparencyMode",
            "noiseCanceling",
            "autoPowerOff",
            "wearingDetection",
            "limitHighVolume",
            "easyChat",
            "soundLeakCompensation",
            "dualConnections",
            "leftSinglePress",
            "voicePrompt",
            "findDevice",
            "fitTest",
            "somethingNew",
        ] {
            assert_eq!(
                SettingAvailability::Available,
                setting_availability(&one_earbud(), id),
                "{id}"
            );
        }
    }

    #[test]
    fn everything_is_available_with_both_earbuds() {
        for id in BOTH_EARBUDS_SETTING_IDS.into_iter().chain(["ldac"]) {
            assert_eq!(
                SettingAvailability::Available,
                setting_availability(&both_earbuds(), id),
                "{id}"
            );
        }
    }

    #[test]
    fn models_without_the_tws_status_keep_every_setting_available() {
        let settings = SettingMap::new();
        for id in BOTH_EARBUDS_SETTING_IDS.into_iter().chain(["ldac"]) {
            assert_eq!(
                SettingAvailability::Available,
                setting_availability(&settings, id),
                "{id}"
            );
        }
    }

    #[test]
    fn multipoint_does_not_gate_ldac_or_the_equalizer() {
        for enabled in [false, true] {
            let mut settings = one_earbud();
            with_multipoint(&mut settings, enabled);
            assert_eq!(
                SettingAvailability::ReadOnly {
                    reason: AvailabilityReason::RequiresBothEarbuds
                },
                setting_availability(&settings, "ldac"),
                "multipoint {enabled}"
            );
            for id in BOTH_EARBUDS_SETTING_IDS {
                assert_eq!(
                    SettingAvailability::Unavailable {
                        reason: AvailabilityReason::RequiresBothEarbuds
                    },
                    setting_availability(&settings, id),
                    "{id} with multipoint {enabled}"
                );
            }
        }
    }

    /// The modular core reports the same measured facts as the legacy setting map, so a core-backed client
    /// decides LDAC's availability with the same reason and wording instead of a local copy.
    #[test]
    fn modular_core_ldac_facts_use_the_shared_availability_reasons() {
        assert_eq!(
            SettingAvailability::Available,
            ldac_availability(true, true),
            "a reported flag whose write is admitted is available"
        );
        assert_eq!(
            SettingAvailability::ReadOnly {
                reason: AvailabilityReason::RequiresBothEarbuds
            },
            ldac_availability(true, false),
            "a reported flag that cannot be changed is read-only with the shared reason"
        );
        assert_eq!(
            SettingAvailability::Unavailable {
                reason: AvailabilityReason::NoReadBack
            },
            ldac_availability(false, false),
            "a state that reports no flag offers no control"
        );
        assert_eq!(
            SettingAvailability::Unavailable {
                reason: AvailabilityReason::NoReadBack
            },
            ldac_availability(false, true),
            "an unreported flag stays unavailable even if a write would be admitted"
        );
    }

    #[test]
    fn a_read_only_equalizer_is_read_only_with_the_shared_model_reason() {
        use std::borrow::Cow;

        let equalizer = |read_only| Setting::Equalizer {
            setting: crate::settings::Equalizer {
                band_hz: Cow::Owned(vec![100, 1_000]),
                fraction_digits: 1,
                min: -60,
                max: 60,
            },
            read_only,
            value: vec![0, 0],
        };
        let read_only = SettingMap::from([(SettingId::VolumeAdjustments, equalizer(true))]);
        assert_eq!(
            SettingAvailability::ReadOnly {
                reason: AvailabilityReason::ModelWithoutWrite
            },
            setting_availability(&read_only, "volumeAdjustments"),
            "a read-only curve is visible but the model cannot change it"
        );
        let writable = SettingMap::from([(SettingId::VolumeAdjustments, equalizer(false))]);
        assert_eq!(
            SettingAvailability::Available,
            setting_availability(&writable, "volumeAdjustments"),
            "a writable curve keeps the shared availability"
        );
        assert_eq!(
            SettingAvailability::Available,
            setting_availability(&read_only, "wearingDetection"),
            "the read-only curve does not change another setting's availability"
        );
    }
}

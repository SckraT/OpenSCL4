use anyhow::anyhow;
use clap::ArgMatches;
use indexmap::IndexMap;
use macaddr::MacAddr6;
use openscl4_session::{DeviceState, ModelDriver, SessionHandle};
use openscq30_lib::client::battery;
use openscq30_lib::client::catalog::{self, Readout};
use openscq30_lib::settings::{self, CategoryId, Setting, SettingId};
use openscq30_lib::storage::SavedDevicesStore;
use serde::Serialize;
use strum::VariantArray;
use tabled::{Table, Tabled};

use crate::{
    database_path,
    fmt::{CustomDisplaySetting, DisplayableValue},
    session::{self, LocalProfiles, execute},
};

pub async fn handle(matches: &ArgMatches) -> anyhow::Result<()> {
    let mac_address = *matches
        .get_one::<MacAddr6>("mac-address")
        .expect("mac address is required");
    let store = SavedDevicesStore::new(database_path()?);
    let saved = session::saved_device(&store, mac_address).await?;
    let handle = session::start(saved).await?;
    run_with_session(matches, handle, session::local_profiles).await
}

/// Runs the selected subcommand and releases the session and transport.
///
/// The session is closed on every path, including a state or profile failure:
/// an early return must never leave the link open. A close failure is reported
/// after the command result so it cannot hide the setting outcomes.
async fn run_with_session<F, Fut>(
    matches: &ArgMatches,
    handle: SessionHandle,
    open_profiles: F,
) -> anyhow::Result<()>
where
    F: FnOnce(ModelDriver) -> Fut,
    Fut: std::future::Future<Output = anyhow::Result<LocalProfiles>>,
{
    let confirmed = session::confirmed_state(&handle).await;
    let result = match &confirmed {
        Ok(state) => run_selected(matches, &handle, state, open_profiles).await,
        // A read-only state keeps the confirmed error and runs no command.
        Err(_) => Ok(()),
    };
    let closed = handle.close().await;
    confirmed?;
    result?;
    closed?;
    Ok(())
}

/// Runs the selected subcommand against the confirmed state.
///
/// The saved equalizer profiles are local data, so only the commands that show
/// or change them read the storage: an unreadable profile row must not break an
/// unrelated command such as `--get ambientSoundMode`.
async fn run_selected<F, Fut>(
    matches: &ArgMatches,
    handle: &SessionHandle,
    state: &DeviceState,
    open_profiles: F,
) -> anyhow::Result<()>
where
    F: FnOnce(ModelDriver) -> Fut,
    Fut: std::future::Future<Output = anyhow::Result<LocalProfiles>>,
{
    let commands = match matches.subcommand() {
        Some(("setting", matches)) => Some(collect_commands(matches)?),
        _ => None,
    };
    let needs_profiles = catalog::local_profiles_available(state)
        && match matches.subcommand_name() {
            // `list-settings` lists the saved profiles of the model.
            Some("list-settings") => true,
            Some("setting") => commands.as_deref().is_some_and(commands_need_profiles),
            _ => false,
        };
    let local = if needs_profiles {
        Some(open_profiles(state.model).await?)
    } else {
        None
    };
    let (readout, local) = read_targeted(handle, state, local).await?;
    match matches.subcommand().expect("a device subcommand") {
        ("list-settings", matches) => handle_list_settings(matches, state, &readout),
        ("setting", matches) => {
            handle_setting(
                matches,
                state,
                &readout,
                handle,
                commands.expect("a setting subcommand parsed its commands"),
                local,
            )
            .await
        }
        _ => unreachable!(),
    }
}

/// Whether one requested command reads or writes the local equalizer profiles.
fn commands_need_profiles(commands: &[execute::ExecCommand]) -> bool {
    commands.iter().any(|command| {
        let setting_id = match command {
            execute::ExecCommand::Get(setting_id) => *setting_id,
            execute::ExecCommand::Set(setting_id, _) => *setting_id,
        };
        matches!(
            setting_id,
            SettingId::CustomEqualizerProfile
                | SettingId::ImportCustomEqualizerProfiles
                | SettingId::ExportCustomEqualizerProfiles
                | SettingId::ExportCustomEqualizerProfilesOutput
        )
    })
}

/// The targeted reports and local profile storage the setting catalog needs.
async fn read_targeted(
    handle: &SessionHandle,
    state: &DeviceState,
    local: Option<LocalProfiles>,
) -> anyhow::Result<(Readout, Option<LocalProfiles>)> {
    let mut readout = Readout::default();
    if state.model.capabilities().auto_stop_timer {
        match execute::read_auto_stop_timer(handle).await {
            Ok(timer) => readout.auto_stop_timer = Some(timer),
            Err(error) => readout.auto_stop_timer_error = Some(error),
        }
    }
    if state.model.capabilities().alarms {
        match execute::read_alarms(handle).await {
            Ok(alarms) => readout.alarms = Some(alarms),
            Err(error) => readout.alarms_error = Some(error),
        }
    }
    if let Some(profiles) = &local {
        readout.profiles = Some(profiles.load().await?);
    }
    Ok((readout, local))
}

fn handle_list_settings(
    matches: &ArgMatches,
    state: &DeviceState,
    readout: &Readout,
) -> anyhow::Result<()> {
    let json = matches.get_flag("json");
    let no_categories = matches.get_flag("no-categories");
    let no_extended_info = matches.get_flag("no-extended-info");

    let categories = catalog::categories(state, readout);
    if json {
        match (no_categories, no_extended_info) {
            // all information
            (false, false) => {
                let settings = categories
                    .iter()
                    .map(|(category_id, setting_ids)| JsonCategory {
                        category_id: *category_id,
                        settings: setting_ids
                            .iter()
                            .filter_map(|setting_id| {
                                Some(JsonSettingWithId {
                                    setting_id: *setting_id,
                                    setting: catalog::setting(state, readout, *setting_id)?.into(),
                                })
                            })
                            .collect(),
                    })
                    .collect::<Vec<_>>();
                println!("{}", serde_json::to_string_pretty(&settings)?);
            }
            // no categories
            (true, false) => {
                let settings = categories
                    .iter()
                    .flat_map(|(_, setting_ids)| setting_ids)
                    .filter_map(|setting_id| {
                        Some((
                            *setting_id,
                            JsonSetting::from(catalog::setting(state, readout, *setting_id)?),
                        ))
                    })
                    .collect::<IndexMap<_, _>>();
                println!("{}", serde_json::to_string_pretty(&settings)?);
            }
            // no extended info
            (false, true) => {
                let setting_ids_by_category = categories
                    .iter()
                    .map(|(category_id, setting_ids)| JsonCategoryNoExtendedInfo {
                        category_id: *category_id,
                        setting_ids: setting_ids.clone(),
                    })
                    .collect::<Vec<_>>();
                println!(
                    "{}",
                    serde_json::to_string_pretty(&setting_ids_by_category)?
                );
            }
            // no categories or extended info
            (true, true) => {
                let setting_ids = categories
                    .iter()
                    .flat_map(|(_, setting_ids)| setting_ids)
                    .copied()
                    .collect::<Vec<_>>();
                println!("{}", serde_json::to_string_pretty(&setting_ids)?);
            }
        }
    } else {
        for (category_id, setting_ids) in &categories {
            if !no_categories {
                println!("-- {category_id} --");
            }
            for setting_id in setting_ids {
                // A setting the confirmed state no longer reports is not listed.
                if let Some(setting) = catalog::setting(state, readout, *setting_id) {
                    if no_extended_info {
                        println!("{setting_id}");
                    } else {
                        println!("{setting_id}: {}", CustomDisplaySetting(setting));
                    }
                }
            }
        }
    }

    Ok(())
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
struct JsonCategoryNoExtendedInfo {
    category_id: CategoryId,
    setting_ids: Vec<SettingId>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
struct JsonCategory {
    category_id: CategoryId,
    settings: Vec<JsonSettingWithId>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
struct JsonSettingWithId {
    setting_id: SettingId,
    #[serde(flatten)]
    setting: JsonSetting,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
enum JsonSetting {
    Toggle,
    I32Range { setting: settings::Range<i32> },
    Select { setting: settings::Select },
    OptionalSelect { setting: settings::Select },
    ModifiableSelect { setting: settings::Select },
    MultiSelect { setting: settings::Select },
    MultiSelectWithRemove { setting: settings::Select },
    Equalizer { setting: settings::Equalizer },
    HueColorPicker { hue: f32 },
    Information,
    ImportString,
    Action,
    ActionSelect { setting: settings::Select },
    TimeOfDay { hours: i32, minutes: i32 },
}

impl From<settings::Setting> for JsonSetting {
    fn from(setting: settings::Setting) -> Self {
        match setting {
            settings::Setting::Toggle { .. } => Self::Toggle,
            settings::Setting::I32Range { setting, .. } => Self::I32Range { setting },
            settings::Setting::Select { setting, .. } => Self::Select { setting },
            settings::Setting::OptionalSelect { setting, .. }
            | settings::Setting::PresetEqualizerProfileSelect {
                select: setting, ..
            } => Self::OptionalSelect { setting },
            settings::Setting::ModifiableSelect { setting, .. } => {
                Self::ModifiableSelect { setting }
            }
            settings::Setting::MultiSelect { setting, .. } => Self::MultiSelect { setting },
            settings::Setting::MultiSelectWithRemove { setting, .. } => {
                Self::MultiSelectWithRemove { setting }
            }
            settings::Setting::Equalizer { setting, .. } => Self::Equalizer { setting },
            settings::Setting::HueColorPicker { hue } => Self::HueColorPicker { hue },
            settings::Setting::Information { .. } => Self::Information,
            settings::Setting::ImportString { .. } => Self::ImportString,
            settings::Setting::Action => Self::Action,
            settings::Setting::ActionSelect { setting } => Self::ActionSelect { setting },
            settings::Setting::TimeOfDay {
                minutes_after_midnight,
            } => Self::TimeOfDay {
                hours: minutes_after_midnight / 60,
                minutes: minutes_after_midnight % 60,
            },
        }
    }
}

async fn handle_setting(
    matches: &ArgMatches,
    state: &DeviceState,
    readout: &Readout,
    handle: &SessionHandle,
    commands: Vec<execute::ExecCommand>,
    local: Option<LocalProfiles>,
) -> anyhow::Result<()> {
    let json = matches.get_flag("json");
    let execution =
        execute::execute(handle, *state, readout.clone(), commands, local.as_ref()).await;

    if json {
        let table_items = execution
            .table_items
            .iter()
            .map(|(setting_id, setting)| SettingIdValue {
                setting_id: *setting_id,
                value: reported_value(*setting_id, setting.clone()),
            })
            .collect::<Vec<_>>();
        println!("{}", serde_json::to_string_pretty(&table_items)?);
        // Keep stdout valid json; the outcomes are still shown, but on stderr.
        for line in execute::report_lines(&execution) {
            eprintln!("{line}");
        }
    } else {
        for line in execute::report_lines(&execution) {
            println!("{line}");
        }
        if !execution.table_items.is_empty() {
            let mut table =
                Table::new(execution.table_items.iter().map(|(setting_id, setting)| {
                    SettingIdValueTableItem::new(*setting_id, setting.clone())
                }));
            crate::fmt::apply_tabled_settings(&mut table);
            println!("{table}");
        } else if execution.error.is_none() && execution.reports.is_empty() {
            println!("OK");
        }
    }

    execute::ensure_applied(&execution)
}

#[derive(PartialEq, Eq, PartialOrd, Ord)]
struct ExecCommandWithIndex {
    index: usize,
    command: ExecCommand,
}

#[derive(PartialEq, Eq, PartialOrd, Ord)]
enum ExecCommand {
    Get(SettingId),
    Set(SettingId, Option<String>),
}

fn collect_commands(matches: &ArgMatches) -> anyhow::Result<Vec<execute::ExecCommand>> {
    let get_iter = matches
        .indices_of("get")
        .unwrap_or_default()
        .zip(matches.get_many::<String>("get").unwrap_or_default())
        .map(|(index, setting_id)| {
            Ok(ExecCommandWithIndex {
                index,
                command: ExecCommand::Get(setting_id_from_str(setting_id)?),
            })
        });

    let set_iter = matches
        .indices_of("set")
        .unwrap_or_default()
        .zip(matches.get_many::<String>("set").unwrap_or_default())
        .map(|(index, setting_id_to_value)| {
            let (setting_id, unparsed_value) = setting_id_to_value.split_once('=').map_or(
                (setting_id_to_value.as_str(), None),
                |(setting_id, unparsed_value)| (setting_id, Some(unparsed_value)),
            );
            Ok(ExecCommandWithIndex {
                index,
                command: ExecCommand::Set(
                    setting_id_from_str(setting_id)?,
                    unparsed_value.map(ToString::to_string),
                ),
            })
        });

    let mut commands = get_iter
        .chain(set_iter)
        .collect::<anyhow::Result<Vec<_>>>()?;
    commands.sort();
    Ok(commands
        .into_iter()
        .map(|with_index| match with_index.command {
            ExecCommand::Get(setting_id) => execute::ExecCommand::Get(setting_id),
            ExecCommand::Set(setting_id, value) => execute::ExecCommand::Set(setting_id, value),
        })
        .collect())
}

fn setting_id_from_str(setting_id: &str) -> anyhow::Result<SettingId> {
    Ok(*SettingId::VARIANTS
        .iter()
        .find(|variant| <&'static str>::from(*variant).eq_ignore_ascii_case(setting_id))
        .ok_or_else(|| anyhow!("setting id {setting_id} does not exist"))?)
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct SettingIdValue {
    setting_id: SettingId,
    value: settings::Value,
}

#[derive(Tabled)]
struct SettingIdValueTableItem {
    #[tabled(rename = "Setting ID")]
    setting_id: SettingId,
    #[tabled(rename = "Value")]
    value: DisplayableValue,
}

impl SettingIdValueTableItem {
    pub fn new(setting_id: SettingId, setting: settings::Setting) -> Self {
        let displayable_value = match setting {
            Setting::TimeOfDay {
                minutes_after_midnight,
            } => DisplayableValue::MinutesAfterMidnight(minutes_after_midnight),
            setting => DisplayableValue::Passthrough(reported_value(setting_id, setting)),
        };
        Self {
            setting_id,
            value: displayable_value,
        }
    }
}

/// The value the CLI reports for a setting read through the catalog.
///
/// Battery settings keep the model's raw fraction in `Setting::Information.value` so the shared
/// `battery_shape` reads the device's resolution; the CLI keeps printing the percentage the
/// catalog already computes in `translated_value`.
fn reported_value(setting_id: SettingId, setting: Setting) -> settings::Value {
    match setting {
        Setting::Information {
            translated_value, ..
        } if battery::is_battery_setting(setting_id) => {
            settings::Value::String(translated_value.into())
        }
        setting => setting.into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use openscl4_session::{ConnectionState, SessionCommand, SoundMode, SoundModeSetting};
    use openscl4_transport::{ConnectTarget, RedactedMac};

    async fn a3954_state() -> DeviceState {
        confirmed_state(ModelDriver::A3954).await
    }

    async fn confirmed_state(model: ModelDriver) -> DeviceState {
        let handle = crate::virtual_device::start(
            model,
            ConnectTarget {
                mac: RedactedMac::from_octets([0; 6]),
                service: None,
            },
        );
        let view = handle.confirmed_view().await.expect("confirmed state");
        handle.close().await.expect("close");
        let ConnectionState::Ready(state) = view.connection else {
            panic!("expected a ready state");
        };
        state
    }

    fn device_matches(arguments: &[&str]) -> ArgMatches {
        let mut argv = vec!["openscl4", "device", "--mac-address", "00:00:00:00:00:00"];
        argv.extend_from_slice(arguments);
        crate::cli::build("openscl4", true)
            .get_matches_from(argv)
            .subcommand_matches("device")
            .expect("the device subcommand")
            .clone()
    }

    fn virtual_a3954() -> SessionHandle {
        crate::virtual_device::start(
            ModelDriver::A3954,
            ConnectTarget {
                mac: RedactedMac::from_octets([0; 6]),
                service: None,
            },
        )
    }

    #[tokio::test]
    async fn an_unrelated_command_does_not_read_saved_profiles_and_still_closes() {
        let handle = virtual_a3954();
        let profiles = |_model: ModelDriver| async {
            Err::<LocalProfiles, _>(anyhow!("the saved equalizer profiles are unreadable"))
        };
        let result = run_with_session(
            &device_matches(&["setting", "--get", "ambientSoundMode"]),
            handle.clone(),
            profiles,
        )
        .await;
        assert!(
            result.is_ok(),
            "an unrelated command must not need the profile storage: {result:?}"
        );
        assert!(
            handle.subscribe().borrow().connection.is_terminal(),
            "the session must be released after the command"
        );
    }

    #[tokio::test]
    async fn a_refused_setting_still_closes_the_session() {
        let handle = virtual_a3954();
        let result = run_with_session(
            &device_matches(&["setting", "--get", "serialNumber"]),
            handle.clone(),
            session::local_profiles,
        )
        .await;
        let error = result.expect_err("the reserved identifier must be refused");
        assert!(error.to_string().contains("serialNumber"), "{error}");
        assert!(
            handle.subscribe().borrow().connection.is_terminal(),
            "the session must be released on the command failure too"
        );
    }

    #[tokio::test]
    async fn a_profile_load_failure_is_reported_and_still_closes_the_session() {
        let handle = virtual_a3954();
        let profiles = |_model: ModelDriver| async {
            Err::<LocalProfiles, _>(anyhow!(
                "failed to read the saved equalizer profiles: corrupt row"
            ))
        };
        let result = run_with_session(
            &device_matches(&["setting", "--set", "customEqualizerProfile=+Bass"]),
            handle.clone(),
            profiles,
        )
        .await;
        let error = result.expect_err("the profile command must report the storage failure");
        assert!(
            error.to_string().contains("saved equalizer profiles"),
            "{error}"
        );
        assert!(
            handle.subscribe().borrow().connection.is_terminal(),
            "the session must be released on the profile failure too"
        );
    }

    #[tokio::test]
    async fn the_catalog_lists_a3954_settings_through_the_session_state() {
        let state = a3954_state().await;
        let readout = Readout::default();
        let setting_ids = catalog::categories(&state, &readout)
            .into_iter()
            .flat_map(|(_, setting_ids)| setting_ids)
            .collect::<Vec<_>>();
        assert!(setting_ids.contains(&SettingId::AmbientSoundMode));
        assert!(
            setting_ids.contains(&SettingId::BatteryLevelLeft),
            "battery information should be readable"
        );
        assert!(
            !setting_ids.contains(&SettingId::SerialNumber),
            "serial numbers are reserved identifiers and must not be published"
        );
    }

    #[tokio::test]
    async fn the_extended_block_wind_detection_is_readable_where_the_state_carries_it() {
        for model in [ModelDriver::A3947, ModelDriver::A3955] {
            let state = confirmed_state(model).await;
            let setting =
                catalog::setting(&state, &Readout::default(), SettingId::WindNoiseDetected)
                    .unwrap_or_else(|| panic!("{model:?} should expose the wind-detection read"));
            assert!(
                matches!(setting, Setting::Information { .. }),
                "{model:?}: {setting:?}"
            );
        }
    }

    #[tokio::test]
    async fn the_a3959_anc_settings_read_the_legacy_values() {
        let state = confirmed_state(ModelDriver::A3959).await;
        let readout = Readout::default();

        let noise_canceling_mode =
            catalog::setting(&state, &readout, SettingId::NoiseCancelingMode)
                .expect("the A3959 reports its noise-canceling automation mode");
        assert!(
            matches!(
                &noise_canceling_mode,
                Setting::Select { setting, value }
                    if value == "Manual"
                        && setting
                            .options
                            .iter()
                            .map(|option| option.as_ref())
                            .collect::<Vec<&str>>()
                            == ["Manual", "Adaptive", "MultiScene"]
            ),
            "{noise_canceling_mode:?}"
        );

        let multi_scene = catalog::setting(&state, &readout, SettingId::MultiSceneNoiseCanceling)
            .expect("the A3959 reports its multi-scene scenario");
        assert!(
            matches!(
                &multi_scene,
                Setting::Select { setting, value }
                    if value == "Outdoor"
                        && setting
                            .options
                            .iter()
                            .map(|option| option.as_ref())
                            .collect::<Vec<&str>>()
                            == ["Transport", "Outdoor", "Indoor"]
            ),
            "{multi_scene:?}"
        );

        let adaptive = catalog::setting(&state, &readout, SettingId::AdaptiveNoiseCanceling)
            .expect("the A3959 reports its adaptive strength");
        assert!(
            matches!(
                adaptive,
                Setting::Information {
                    ref value,
                    ref translated_value,
                } if value == "5/5" && translated_value == "5/5"
            ),
            "{adaptive:?}"
        );
    }

    #[tokio::test]
    async fn a_family_slide_button_translates_to_its_command() {
        let state = a3954_state().await;
        let command = catalog::command(
            &state,
            &Readout::default(),
            SettingId::LeftSlideUp,
            &settings::Value::OptionalString(Some("VolumeUp".into())),
            &catalog::RememberedStrengths::from_state(&state),
        )
        .expect("slide-up command");
        assert_eq!(
            command,
            catalog::Command::Session(openscl4_session::SessionCommand::SetFamilyButtonAction {
                button: openscl4_models::FamilyButton::LeftSlideUp,
                action: Some(0),
            })
        );
    }

    #[tokio::test]
    async fn a_mode_command_targets_the_confirmed_scale_position() {
        let state = a3954_state().await;
        let command = catalog::command(
            &state,
            &Readout::default(),
            SettingId::AmbientSoundMode,
            &settings::Value::from("Normal"),
            &catalog::RememberedStrengths::from_state(&state),
        )
        .expect("sound mode command");
        assert_eq!(
            command,
            catalog::Command::Session(SessionCommand::SetSoundMode(SoundModeSetting {
                mode: SoundMode::Normal,
                position: 6,
            }))
        );
    }

    #[tokio::test]
    async fn the_a3954_manual_strengths_follow_the_confirmed_mode() {
        let handle = virtual_a3954();
        let view = handle.confirmed_view().await.expect("confirmed state");
        let ConnectionState::Ready(noise_canceling) = view.connection else {
            panic!("expected a ready A3954");
        };
        let readout = Readout::default();
        let manual = catalog::setting(&noise_canceling, &readout, SettingId::ManualNoiseCanceling)
            .expect("the noise-canceling mode lists its strength");
        assert!(
            matches!(manual, Setting::I32Range { ref setting, value } if setting.range == (1..=5) && value == 5),
            "{manual:?}"
        );
        assert!(
            catalog::setting(&noise_canceling, &readout, SettingId::ManualTransparency).is_none(),
            "the transparency strength is hidden while the confirmed mode differs"
        );
        assert_eq!(
            catalog::command(
                &noise_canceling,
                &readout,
                SettingId::ManualNoiseCanceling,
                &settings::Value::I32(2),
                &catalog::RememberedStrengths::from_state(&noise_canceling),
            )
            .expect("the noise-canceling strength command"),
            catalog::Command::Session(SessionCommand::SetSoundModeStrength(SoundModeSetting {
                mode: SoundMode::NoiseCanceling,
                position: 8,
            }))
        );

        // The transparency half is listed only while transparency is the
        // confirmed mode, with the mirrored strength mapping.
        let outcome = handle
            .dispatch(SessionCommand::SetSoundMode(SoundModeSetting {
                mode: SoundMode::Transparency,
                position: 2,
            }))
            .expect("queue the transparency mode")
            .wait()
            .await
            .expect("confirm the transparency mode");
        let openscl4_session::CommandOutcome::Applied(transparency) = outcome else {
            panic!("the transparency mode was not applied");
        };
        let manual = catalog::setting(&transparency, &readout, SettingId::ManualTransparency)
            .expect("the transparency mode lists its strength");
        assert!(
            matches!(manual, Setting::I32Range { ref setting, value } if setting.range == (1..=5) && value == 4),
            "{manual:?}"
        );
        assert_eq!(
            catalog::command(
                &transparency,
                &readout,
                SettingId::ManualTransparency,
                &settings::Value::I32(1),
                &catalog::RememberedStrengths::from_state(&transparency),
            )
            .expect("the transparency strength command"),
            catalog::Command::Session(SessionCommand::SetSoundModeStrength(SoundModeSetting {
                mode: SoundMode::Transparency,
                position: 5,
            }))
        );
        assert!(
            catalog::setting(&transparency, &readout, SettingId::ManualNoiseCanceling).is_none()
        );
        handle.close().await.expect("close the session");
    }

    #[tokio::test]
    async fn the_d1301_sleep_prompts_read_and_write_through_the_catalog() {
        let state = confirmed_state(ModelDriver::D1301).await;
        let readout = Readout::default();
        for (setting_id, expected) in [
            (SettingId::AutoPowerOffPrompt, false),
            (SettingId::ListeningModePrompt, true),
            (SettingId::NoiseCancelingPrompt, true),
            (SettingId::IncomingCallsDuringBluetoothMode, false),
        ] {
            let setting = catalog::setting(&state, &readout, setting_id)
                .unwrap_or_else(|| panic!("{setting_id:?} should be listed"));
            assert!(
                matches!(setting, Setting::Toggle { value } if value == expected),
                "{setting_id:?}: {setting:?}"
            );
        }
        assert_eq!(
            catalog::command(
                &state,
                &readout,
                SettingId::AutoPowerOffPrompt,
                &settings::Value::Bool(true),
                &catalog::RememberedStrengths::from_state(&state),
            )
            .expect("the auto-power-off prompt command"),
            catalog::Command::Session(SessionCommand::SetAutoPowerOffPrompt(true))
        );
        assert_eq!(
            catalog::command(
                &state,
                &readout,
                SettingId::IncomingCallsDuringBluetoothMode,
                &settings::Value::Bool(true),
                &catalog::RememberedStrengths::from_state(&state),
            )
            .expect("the incoming-calls prompt command"),
            catalog::Command::Session(SessionCommand::SetIncomingCallsDuringBluetoothMode(true))
        );
    }

    #[tokio::test]
    async fn the_extended_sound_modes_read_the_legacy_values() {
        fn select_value(state: &DeviceState, setting_id: SettingId) -> (Vec<String>, String) {
            let setting = catalog::setting(state, &Readout::default(), setting_id)
                .unwrap_or_else(|| panic!("{setting_id:?} should be listed"));
            match setting {
                Setting::Select { setting, value } => (
                    setting
                        .options
                        .iter()
                        .map(|option| option.to_string())
                        .collect(),
                    value.to_string(),
                ),
                other => panic!("{setting_id:?} is not a select: {other:?}"),
            }
        }

        let a3947 = confirmed_state(ModelDriver::A3947).await;
        assert_eq!(
            select_value(&a3947, SettingId::NoiseCancelingMode),
            (
                vec!["Manual".into(), "Adaptive".into(), "Transportation".into()],
                "Manual".into()
            )
        );
        assert_eq!(
            select_value(&a3947, SettingId::TransparencyMode),
            (
                vec!["FullyTransparent".into(), "VocalMode".into()],
                "VocalMode".into()
            )
        );
        assert_eq!(
            select_value(&a3947, SettingId::TransportationMode),
            (
                vec!["Plane".into(), "Train".into(), "Bus".into(), "Car".into()],
                "Car".into()
            )
        );
        assert!(matches!(
            catalog::setting(&a3947, &Readout::default(), SettingId::EnvironmentDetection),
            Some(Setting::Toggle { value: true })
        ));
        assert!(matches!(
            catalog::setting(&a3947, &Readout::default(), SettingId::AdaptiveNoiseCanceling),
            Some(Setting::Information { ref value, .. }) if value == "0/5"
        ));
        assert!(matches!(
            catalog::setting(
                &a3947,
                &Readout::default(),
                SettingId::ManualNoiseCanceling
            ),
            Some(Setting::I32Range { ref setting, value }) if setting.range == (1..=5) && value == 5
        ));

        let a3955 = confirmed_state(ModelDriver::A3955).await;
        assert_eq!(
            select_value(&a3955, SettingId::NoiseCancelingMode),
            (
                vec!["Manual".into(), "Adaptive".into(), "MultiScene".into()],
                "MultiScene".into()
            )
        );
        assert_eq!(
            select_value(&a3955, SettingId::MultiSceneNoiseCanceling),
            (
                vec!["Transport".into(), "Outdoor".into(), "Indoor".into()],
                "Outdoor".into()
            )
        );
        assert!(matches!(
            catalog::setting(&a3955, &Readout::default(), SettingId::AdaptiveNoiseCanceling),
            Some(Setting::Information { ref value, ref translated_value })
                if value == "Weak" && translated_value == "Weak"
        ));
        assert_eq!(
            catalog::command(
                &a3955,
                &Readout::default(),
                SettingId::MultiSceneNoiseCanceling,
                &settings::Value::from("Indoor"),
                &catalog::RememberedStrengths::from_state(&a3955),
            )
            .expect("the multi-scene command"),
            catalog::Command::Session(SessionCommand::SetExtendedMultiSceneNoiseCanceling(
                openscl4_models::MultiSceneNoiseCanceling::Indoor
            ))
        );
    }
}

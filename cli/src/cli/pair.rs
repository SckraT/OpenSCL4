use clap::ArgMatches;
use macaddr::MacAddr6;
use openscq30_lib::{
    DeviceModel,
    storage::{PairedDevice, SavedDevicesError, SavedDevicesStore},
};
use tabled::{Table, Tabled};

use crate::{database_path, fmt::YesOrNo, prepare_saved_devices};

pub async fn handle(matches: &ArgMatches) -> anyhow::Result<()> {
    let store = SavedDevicesStore::new(database_path()?);
    prepare_saved_devices(&store).await?;
    match matches.subcommand().unwrap() {
        ("add", matches) => handle_add(matches, &store).await?,
        ("remove", matches) => handle_remove(matches, &store).await?,
        ("list", matches) => handle_list(matches, &store).await?,
        _ => unreachable!(),
    }
    Ok(())
}

async fn handle_add(matches: &ArgMatches, store: &SavedDevicesStore) -> anyhow::Result<()> {
    store
        .add(PairedDevice {
            mac_address: *matches
                .get_one::<MacAddr6>("mac-address")
                .expect("mac address is required"),
            model: matches.get_one::<DeviceModel>("model").unwrap().to_owned(),
            is_demo: matches.get_flag("demo"),
        })
        .await?;
    println!("Paired");
    Ok(())
}

async fn handle_remove(matches: &ArgMatches, store: &SavedDevicesStore) -> anyhow::Result<()> {
    let mac_address = *matches
        .get_one::<MacAddr6>("mac-address")
        .expect("mac address is required");
    // Removing a missing record kept the former idempotent "Unpaired" result.
    match store.remove(mac_address).await {
        Ok(()) | Err(SavedDevicesError::NotFound) => {}
        Err(error) => return Err(error.into()),
    }
    println!("Unpaired");
    Ok(())
}

async fn handle_list(matches: &ArgMatches, store: &SavedDevicesStore) -> anyhow::Result<()> {
    let paired_devices = store.list().await?;
    if matches.get_flag("json") {
        let json = serde_json::to_string_pretty(&paired_devices)?;
        println!("{json}");
    } else {
        let mut table = Table::new(paired_devices.into_iter().map(PairedDeviceTableItem::from));
        crate::fmt::apply_tabled_settings(&mut table);
        println!("{table}");
    }
    Ok(())
}

#[derive(Tabled)]
struct PairedDeviceTableItem {
    #[tabled(rename = "Device Model")]
    model: DeviceModel,
    #[tabled(rename = "MAC Address")]
    mac_address: MacAddr6,
    #[tabled(rename = "Demo Mode")]
    demo_mode: YesOrNo,
}

impl From<PairedDevice> for PairedDeviceTableItem {
    fn from(value: PairedDevice) -> Self {
        Self {
            mac_address: value.mac_address,
            model: value.model,
            demo_mode: value.is_demo.into(),
        }
    }
}

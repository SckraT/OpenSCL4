use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    time::Duration,
};

use async_trait::async_trait;
use macaddr::MacAddr6;
use openscq30_i18n::Translate;
use openscq30_lib::DeviceModel;
use uuid::{Uuid, uuid};

use super::discovery::{
    ModularConnectionVariant, ModularDiscoveredDevice, ModularDiscovery, ModularDiscoveryError,
    ModularDiscoveryRequest, ModularDiscoverySource, modular_demo_descriptor,
};
use crate::serializable;

const D1202_SERVICE: Uuid = uuid!("0cf12d31-fac3-4553-bd80-d6832e7d1202");
const D1202C_SERVICE: Uuid = uuid!("0cf12d31-fac3-4553-bd80-d6832e71202c");
const SERIAL_PORT: Uuid = uuid!("00001101-0000-1000-8000-00805f9b34fb");
const VENDOR_A3954: Uuid = uuid!("0cf12d31-fac3-4553-bd80-d6832e7b3954");
const VENDOR_A3062: Uuid = uuid!("0cf12d31-fac3-4553-bd80-d6832e7b3062");
const ADDRESS: [u8; 6] = [0x02, 0x10, 0x20, 0x30, 0x40, 0x50];
const OTHER_ADDRESS: [u8; 6] = [0x02, 0x10, 0x20, 0x30, 0x40, 0x51];
const THIRD_ADDRESS: [u8; 6] = [0x02, 0x10, 0x20, 0x30, 0x40, 0x52];

fn mac(octets: [u8; 6]) -> serializable::MacAddr6 {
    serializable::MacAddr6(MacAddr6::from(octets))
}

fn discovered(octets: [u8; 6], name: &str, services: &[Uuid]) -> ModularDiscoveredDevice {
    ModularDiscoveredDevice {
        address: mac(octets),
        name: name.to_owned(),
        services: services.iter().copied().map(serializable::Uuid).collect(),
    }
}

fn request(
    requested_model: Option<DeviceModel>,
    name_query: Option<&str>,
) -> ModularDiscoveryRequest {
    ModularDiscoveryRequest {
        name_query: name_query.map(str::to_owned),
        requested_model: requested_model.map(serializable::DeviceModel),
    }
}

struct FixedSource {
    result: Result<Vec<ModularDiscoveredDevice>, ModularDiscoveryError>,
}

#[async_trait]
impl ModularDiscoverySource for FixedSource {
    async fn discover(&self) -> Result<Vec<ModularDiscoveredDevice>, ModularDiscoveryError> {
        self.result.clone()
    }
}

fn fixed(
    result: Result<Vec<ModularDiscoveredDevice>, ModularDiscoveryError>,
) -> Arc<ModularDiscovery> {
    ModularDiscovery::new(Arc::new(FixedSource { result }))
}

struct HeldSource {
    started: mpsc::Sender<()>,
    gate: tokio::sync::Notify,
    released: AtomicBool,
    devices: Vec<ModularDiscoveredDevice>,
}

#[async_trait]
impl ModularDiscoverySource for HeldSource {
    async fn discover(&self) -> Result<Vec<ModularDiscoveredDevice>, ModularDiscoveryError> {
        let _ = self.started.send(());
        self.gate.notified().await;
        self.released.store(true, Ordering::SeqCst);
        Ok(self.devices.clone())
    }
}

#[test]
fn search_applies_the_shared_service_and_model_rules_and_sorts_suggested_first() {
    let discovery = fixed(Ok(vec![
        discovered(
            OTHER_ADDRESS,
            "Soundcore Space One Pro",
            &[SERIAL_PORT, VENDOR_A3062],
        ),
        discovered(
            ADDRESS,
            "Soundcore Liberty 4 Pro",
            &[SERIAL_PORT, VENDOR_A3954],
        ),
        discovered(
            THIRD_ADDRESS,
            "soundcore P31i",
            &[SERIAL_PORT, D1202C_SERVICE],
        ),
    ]));

    let snapshot = discovery
        .search(request(Some(DeviceModel::SoundcoreA3954), None))
        .expect("a successful search");
    assert_eq!(snapshot.generation(), 1);
    let variants = snapshot.variants();
    assert_eq!(variants.len(), 3);
    assert!(variants[0].is_suggested, "the suggested model comes first");
    assert_eq!(
        variants[0].selected_model,
        Some(DeviceModel::SoundcoreA3954.to_string())
    );
    assert_eq!(variants[0].service_uuid.0, VENDOR_A3954);
    assert_eq!(variants[0].address.0, MacAddr6::from(ADDRESS));
    assert!(!variants[1].is_suggested);
    assert!(!variants[2].is_suggested);

    let p31i = snapshot
        .variant_for_address(mac(THIRD_ADDRESS))
        .expect("the P31i is present");
    assert_eq!(p31i.service_uuid.0, D1202C_SERVICE);
    assert_eq!(
        p31i.selected_model,
        Some(DeviceModel::SoundcoreD1202C.to_string())
    );
    assert!(p31i.ambiguous_models.is_empty());
    assert!(
        snapshot
            .variant_for_address(mac([0x02, 0, 0, 0, 0, 0xee]))
            .is_none()
    );
}

#[test]
fn contradictory_family_services_stay_ambiguous_in_the_bridge() {
    let discovery = fixed(Ok(vec![discovered(
        ADDRESS,
        "soundcore R60i NC",
        &[D1202C_SERVICE, D1202_SERVICE],
    )]));
    let snapshot = discovery
        .search(request(Some(DeviceModel::SoundcoreD1202C), None))
        .unwrap();
    let variant = &snapshot.variants()[0];
    assert_eq!(variant.service_uuid.0, D1202C_SERVICE);
    assert_eq!(variant.selected_model, None);
    assert_eq!(
        variant.ambiguous_models,
        vec![
            DeviceModel::SoundcoreD1202.to_string(),
            DeviceModel::SoundcoreD1202C.to_string(),
        ]
    );
    assert!(!variant.is_suggested);
}

#[test]
fn development_model_is_never_suggested_or_selected() {
    let discovery = fixed(Ok(vec![
        discovered(ADDRESS, "Soundcore Development", &[]),
        discovered(OTHER_ADDRESS, "Soundcore Liberty 4 Pro", &[]),
    ]));
    let snapshot = discovery
        .search(request(Some(DeviceModel::SoundcoreDevelopment), None))
        .unwrap();
    assert!(
        snapshot
            .variants()
            .iter()
            .all(|variant| !variant.is_suggested)
    );
    let development = DeviceModel::SoundcoreDevelopment.to_string();
    assert!(
        snapshot
            .variants()
            .iter()
            .all(|variant| { variant.selected_model.as_deref() != Some(development.as_str()) })
    );
}

#[test]
fn typed_platform_refusals_are_returned_without_a_demo_substitution() {
    for (error, expected) in [
        (
            ModularDiscoveryError::PermissionDenied,
            ModularDiscoveryError::PermissionDenied,
        ),
        (
            ModularDiscoveryError::BluetoothDisabled,
            ModularDiscoveryError::BluetoothDisabled,
        ),
        (
            ModularDiscoveryError::Unavailable,
            ModularDiscoveryError::Unavailable,
        ),
        (ModularDiscoveryError::Empty, ModularDiscoveryError::Empty),
        (
            ModularDiscoveryError::Cancelled,
            ModularDiscoveryError::Cancelled,
        ),
        (ModularDiscoveryError::Stale, ModularDiscoveryError::Stale),
    ] {
        let discovery = fixed(Err(error));
        let result = discovery.search(request(None, None));
        assert!(matches!(result, Err(ref returned) if *returned == expected));
    }

    let empty_source = fixed(Ok(Vec::new()));
    assert!(matches!(
        empty_source.search(request(None, None)),
        Err(ModularDiscoveryError::Empty)
    ));

    let filtered = fixed(Ok(vec![discovered(
        ADDRESS,
        "Soundcore Liberty 4 Pro",
        &[],
    )]));
    assert!(matches!(
        filtered.search(request(None, Some("not a device"))),
        Err(ModularDiscoveryError::Empty)
    ));
}

#[test]
fn the_name_filter_keeps_matching_devices() {
    let discovery = fixed(Ok(vec![
        discovered(ADDRESS, "Soundcore Liberty 4 Pro", &[VENDOR_A3954]),
        discovered(OTHER_ADDRESS, "Soundcore Space One Pro", &[VENDOR_A3062]),
    ]));
    let snapshot = discovery.search(request(None, Some("space"))).unwrap();
    let variants = snapshot.variants();
    assert_eq!(variants.len(), 1);
    assert_eq!(variants[0].address.0, MacAddr6::from(OTHER_ADDRESS));
}

#[test]
fn a_new_search_supersedes_the_old_snapshot_and_another_instance_rejects_it() {
    let first = fixed(Ok(vec![discovered(
        ADDRESS,
        "Soundcore Liberty 4 Pro",
        &[VENDOR_A3954],
    )]));
    let older = first.search(request(None, None)).unwrap();
    assert_eq!(first.validate(Arc::clone(&older)), Ok(()));

    let newer = first.search(request(None, None)).unwrap();
    assert_eq!(newer.generation(), 2);
    assert_eq!(
        first.validate(older),
        Err(ModularDiscoveryError::Stale),
        "a later search invalidates the older snapshot"
    );
    assert_eq!(first.validate(Arc::clone(&newer)), Ok(()));

    let other_instance = fixed(Ok(vec![discovered(
        OTHER_ADDRESS,
        "Soundcore Space One Pro",
        &[VENDOR_A3062],
    )]));
    assert_eq!(
        other_instance.validate(newer),
        Err(ModularDiscoveryError::Stale),
        "a snapshot from another instance does not validate"
    );
}

#[test]
fn cancelling_an_in_flight_search_returns_cancelled_and_drops_the_source() {
    let (started, started_rx) = mpsc::channel();
    let source = Arc::new(HeldSource {
        started,
        gate: tokio::sync::Notify::new(),
        released: AtomicBool::new(false),
        devices: vec![discovered(
            ADDRESS,
            "Soundcore Liberty 4 Pro",
            &[VENDOR_A3954],
        )],
    });
    let discovery = ModularDiscovery::new(source.clone());
    let searching = Arc::clone(&discovery);
    let handle = std::thread::spawn(move || searching.search(request(None, None)));
    started_rx
        .recv_timeout(Duration::from_secs(5))
        .expect("the source is polled");
    discovery.cancel();
    let result = handle.join().expect("the search thread completes");
    assert!(matches!(result, Err(ModularDiscoveryError::Cancelled)));
    assert!(
        !source.released.load(Ordering::SeqCst),
        "the cancelled platform future is dropped before it completes"
    );
}

#[test]
fn debug_output_redacts_addresses_and_names_and_errors_carry_no_identifier() {
    let address = MacAddr6::from(ADDRESS);
    let discovered_device = discovered(ADDRESS, "Soundcore Liberty 4 Pro", &[VENDOR_A3954]);
    let debug = format!("{discovered_device:?}");
    assert!(!debug.to_lowercase().contains(&address.to_string()));
    assert!(!debug.contains("Liberty"));

    let variant = ModularConnectionVariant {
        address: serializable::MacAddr6(address),
        name: "Soundcore Liberty 4 Pro".to_owned(),
        service_uuid: serializable::Uuid(VENDOR_A3954),
        selected_model: Some(DeviceModel::SoundcoreA3954.to_string()),
        ambiguous_models: Vec::new(),
        is_suggested: true,
    };
    let debug = format!("{variant:?}");
    assert!(!debug.to_lowercase().contains(&address.to_string()));
    assert!(!debug.contains("Liberty"));

    let discovery = fixed(Err(ModularDiscoveryError::PermissionDenied));
    let error = discovery.search(request(None, None)).err().unwrap();
    let text = format!("{error} {error:?}");
    assert!(!text.to_lowercase().contains(&address.to_string()));
    assert!(!text.contains("Liberty"));
    assert_eq!(error.to_string(), "bluetooth permission denied");
}

#[test]
fn only_a3954_has_a_modular_demo_descriptor() {
    let model = DeviceModel::SoundcoreA3954;
    let descriptor = modular_demo_descriptor(serializable::DeviceModel(model))
        .expect("the virtual A3954 demo is offered");
    assert_eq!(descriptor.0.mac_address, model.demo_mac_address());
    assert_eq!(descriptor.0.name, model.translate());

    assert!(
        modular_demo_descriptor(serializable::DeviceModel(DeviceModel::SoundcoreA3062)).is_none()
    );
    assert!(
        modular_demo_descriptor(serializable::DeviceModel(DeviceModel::SoundcoreDevelopment))
            .is_none()
    );
}

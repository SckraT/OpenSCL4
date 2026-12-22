use std::{
    collections::HashSet,
    path::{Path, PathBuf},
    sync::Arc,
};

use openscl4_models::ModelDriver;
use uuid::{Uuid, uuid};

use super::*;
use crate::DeviceModel as M;

fn mac(last: u8) -> RedactedMac {
    RedactedMac::from_octets([0x02, 0x00, 0x00, 0x00, 0x00, last])
}

fn device(last: u8, name: &str, services: &[Uuid]) -> DiscoveredDevice {
    DiscoveredDevice::new(mac(last), name, services.iter().copied())
}

async fn wait_for_calls(source: &StubDiscoverySource, expected: usize) {
    for _ in 0..10_000 {
        if source.calls() >= expected {
            return;
        }
        tokio::task::yield_now().await;
    }
    panic!("stub source was not polled {expected} times");
}

const D1202_SERVICE: Uuid = uuid!("0cf12d31-fac3-4553-bd80-d6832e7d1202");
const D1202C_SERVICE: Uuid = uuid!("0cf12d31-fac3-4553-bd80-d6832e71202c");
const SERIAL_PORT: Uuid = uuid!("00001101-0000-1000-8000-00805f9b34fb");
const VENDOR_A3954: Uuid = uuid!("0cf12d31-fac3-4553-bd80-d6832e7b3954");
const VENDOR_A3062: Uuid = uuid!("0cf12d31-fac3-4553-bd80-d6832e7b3062");
const VENDOR_A3949: Uuid = uuid!("0cf12d31-fac3-4553-bd80-d6832e7b3949");
const UNRELATED: Uuid = uuid!("11111111-2222-3333-4444-555555555555");

const PUBLIC_MODEL_CODES: [&str; 40] = [
    "A3004", "A3005", "A3027", "A3028", "A3029", "A3030", "A3031", "A3033", "A3035", "A3040",
    "A3062", "A3116", "A3330", "A3388", "A3876", "A3909", "A3926", "A3930", "A3931", "A3933",
    "A3936", "A3944", "A3945", "A3951", "A3952", "A3953", "A3939", "A3935", "A3954", "A3955",
    "A3957", "A3959", "A3968", "A3947", "A3948", "A3949", "D1101", "D1202", "D1202C", "D1301",
];

const FORBIDDEN_LEGACY_REFERENCES: &[&str] = &[
    "OpenSCQ30Session",
    "OpenSCQ30Database",
    "OpenSCQ30Device",
    "device_registry",
    "demo_device_registry",
    "demo_mac_address",
    "connection_backend",
    "crate::api",
    "crate::devices",
    "crate::storage",
    "RfcommBackend",
    "RfcommConnection",
    "ConnectionDescriptor",
    "PairedDevice",
];

fn legacy_references(source: &str) -> Vec<&'static str> {
    let code = source
        .lines()
        .filter(|line| !line.trim_start().starts_with("//"))
        .collect::<Vec<_>>()
        .join("\n");
    FORBIDDEN_LEGACY_REFERENCES
        .iter()
        .copied()
        .filter(|forbidden| code.contains(forbidden))
        .collect()
}

fn collect_rust_sources(directory: &Path, files: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(directory).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            collect_rust_sources(&path, files);
        } else if path.extension().is_some_and(|extension| extension == "rs") {
            files.push(path);
        }
    }
}

fn desktop_sample_devices() -> Vec<DiscoveredDevice> {
    vec![
        device(1, "Soundcore Liberty 4 Pro", &[SERIAL_PORT, VENDOR_A3954]),
        device(2, "Soundcore Space One Pro", &[SERIAL_PORT, VENDOR_A3062]),
        device(3, "soundcore P20i", &[SERIAL_PORT, VENDOR_A3949]),
        device(4, "Soundcore R50i NC", &[]),
        device(5, "Soundcore Q30", &[]),
    ]
}

#[test]
fn available_models_are_the_forty_registered_catalog_codes() {
    let models = available_models();
    let expected: Vec<M> = PUBLIC_MODEL_CODES
        .iter()
        .map(|code| format!("Soundcore{code}").parse::<M>().unwrap())
        .collect();
    assert_eq!(models, expected);
    let unique: HashSet<&str> = PUBLIC_MODEL_CODES.iter().copied().collect();
    assert_eq!(unique.len(), PUBLIC_MODEL_CODES.len());
    assert!(!models.contains(&M::SoundcoreDevelopment));
    assert_eq!(model_code(M::SoundcoreA3954), "A3954");
    assert_eq!(model_code(M::SoundcoreD1202), "D1202");
    assert_eq!(model_code(M::SoundcoreD1202C), "D1202C");
    assert_eq!(
        driver_for_model(M::SoundcoreA3954),
        Some(ModelDriver::A3954)
    );
    assert_eq!(
        driver_for_model(M::SoundcoreA3062),
        Some(ModelDriver::A3062)
    );
    assert_eq!(
        driver_for_model(M::SoundcoreA3949),
        Some(ModelDriver::A3949)
    );
    assert_eq!(
        driver_for_model(M::SoundcoreD1202),
        Some(ModelDriver::D1202)
    );
    assert_eq!(
        driver_for_model(M::SoundcoreD1202C),
        Some(ModelDriver::D1202C)
    );
    assert_eq!(driver_for_model(M::SoundcoreDevelopment), None);
}

#[test]
fn recorded_family_service_selects_d1202_or_d1202c_by_uuid_not_by_name() {
    let d1202c_services = [UNRELATED, SERIAL_PORT, D1202C_SERVICE];
    let selection = select_service(&d1202c_services);
    assert_eq!(selection.service(), D1202C_SERVICE);
    assert_eq!(
        selection.model(),
        &ModelResolution::Selected(M::SoundcoreD1202C)
    );
    assert_eq!(selection.model().selected_model(), Some(M::SoundcoreD1202C));
    assert_eq!(
        resolve_model("soundcore P31i", &d1202c_services),
        ModelResolution::Selected(M::SoundcoreD1202C)
    );

    let d1202_services = [D1202_SERVICE, SERIAL_PORT];
    assert_eq!(
        select_service(&d1202_services).model(),
        &ModelResolution::Selected(M::SoundcoreD1202)
    );
    assert_eq!(
        resolve_model("soundcore R60i NC", &d1202_services),
        ModelResolution::Selected(M::SoundcoreD1202)
    );

    let contradictory = [D1202C_SERVICE, D1202_SERVICE];
    let selection = select_service(&contradictory);
    assert_eq!(selection.service(), D1202C_SERVICE);
    assert_eq!(
        selection.model(),
        &ModelResolution::Ambiguous {
            candidates: vec![M::SoundcoreD1202, M::SoundcoreD1202C],
        }
    );
    assert_eq!(selection.model().selected_model(), None);
    assert_eq!(
        resolve_model("soundcore P31i", &contradictory),
        ModelResolution::Ambiguous {
            candidates: vec![M::SoundcoreD1202, M::SoundcoreD1202C],
        }
    );

    // Contradictory family metadata stays ambiguous even when another vendor
    // service is the one opened.
    let contradictory_with_generic = [VENDOR_A3954, D1202_SERVICE, D1202C_SERVICE];
    let selection = select_service(&contradictory_with_generic);
    assert_eq!(selection.service(), VENDOR_A3954);
    assert_eq!(
        selection.model(),
        &ModelResolution::Ambiguous {
            candidates: vec![M::SoundcoreD1202, M::SoundcoreD1202C],
        }
    );
}

#[test]
fn service_selection_matches_the_previous_vendor_then_serial_fallback() {
    let vendor = select_service(&[UNRELATED, SERIAL_PORT, VENDOR_A3954]);
    assert_eq!(vendor.service(), VENDOR_A3954);
    assert_eq!(vendor.model(), &ModelResolution::Unknown);
    assert_eq!(vendor.model().selected_model(), None);
    assert_eq!(
        resolve_model(
            "Soundcore Liberty 4 Pro",
            &[UNRELATED, SERIAL_PORT, VENDOR_A3954]
        ),
        ModelResolution::Selected(M::SoundcoreA3954)
    );

    // The previous Rust, Desktop and Windows rule takes the first Soundcore
    // vendor UUID in reported order; it does not prefer the recorded D1202
    // family over another vendor service.
    assert_eq!(
        select_service(&[VENDOR_A3954, VENDOR_A3062]).service(),
        VENDOR_A3954
    );
    assert_eq!(
        select_service(&[VENDOR_A3062, VENDOR_A3954]).service(),
        VENDOR_A3062
    );
    let generic_first = select_service(&[VENDOR_A3954, D1202C_SERVICE]);
    assert_eq!(generic_first.service(), VENDOR_A3954);
    assert_eq!(generic_first.model(), &ModelResolution::Unknown);
    assert_eq!(
        resolve_model("Soundcore Space One Pro", &[VENDOR_A3954, D1202C_SERVICE]),
        ModelResolution::Selected(M::SoundcoreA3062)
    );
    let family_first = select_service(&[D1202C_SERVICE, VENDOR_A3954]);
    assert_eq!(family_first.service(), D1202C_SERVICE);
    assert_eq!(
        family_first.model(),
        &ModelResolution::Selected(M::SoundcoreD1202C)
    );

    let fallback = select_service(&[UNRELATED, SERIAL_PORT]);
    assert_eq!(fallback.service(), SERIAL_PORT);
    assert_eq!(fallback.model(), &ModelResolution::Unknown);

    let empty = select_service(&[]);
    assert_eq!(empty.service(), SERIAL_PORT);
    assert_eq!(empty.model(), &ModelResolution::Unknown);
}

#[test]
fn name_matching_covers_a3954_a3062_a3949_and_selects_by_alias_not_by_overlap() {
    assert_eq!(
        resolve_model("Soundcore Liberty 4 Pro", &[]),
        ModelResolution::Selected(M::SoundcoreA3954)
    );
    assert_eq!(
        resolve_model("Soundcore Space One Pro", &[]),
        ModelResolution::Selected(M::SoundcoreA3062)
    );
    assert_eq!(
        resolve_model("soundcore P20i", &[]),
        ModelResolution::Selected(M::SoundcoreA3949)
    );
    assert_eq!(
        resolve_model("soundcore P25i", &[]),
        ModelResolution::Selected(M::SoundcoreA3949)
    );
    assert_eq!(
        resolve_model("Soundcore R50i", &[]),
        ModelResolution::Selected(M::SoundcoreA3949)
    );
    assert_eq!(
        resolve_model("Soundcore Q30", &[]),
        ModelResolution::Selected(M::SoundcoreA3028)
    );
    assert_eq!(
        resolve_model("Soundcore Life Q30", &[]),
        ModelResolution::Selected(M::SoundcoreA3028)
    );
    assert_eq!(
        resolve_model("Soundcore R50i NC", &[]),
        ModelResolution::Selected(M::SoundcoreA3959)
    );
    assert_eq!(
        resolve_model("Soundcore P30i", &[]),
        ModelResolution::Selected(M::SoundcoreA3959)
    );
    assert_eq!(
        resolve_model("Soundcore Mystery", &[]),
        ModelResolution::Unknown
    );
    assert_eq!(
        resolve_model("Soundcore Space One Pro Max", &[]),
        ModelResolution::Ambiguous {
            candidates: vec![M::SoundcoreA3035, M::SoundcoreA3062],
        }
    );

    assert_eq!(
        resolve_model("Soundcore R50i NC", &[]).selected_model(),
        Some(M::SoundcoreA3959)
    );
    assert_eq!(
        resolve_model("Soundcore Mystery", &[]).selected_model(),
        None
    );
    assert_eq!(
        resolve_model("Soundcore Space One Pro Max", &[]).selected_model(),
        None
    );

    // `R50i NC` is A3959, not A3949, even though A3949 lists `R50i` as an alias.
    assert!(!model_matches_name(M::SoundcoreA3949, "Soundcore R50i NC"));
    assert!(model_matches_name(M::SoundcoreA3959, "Soundcore R50i NC"));
    assert!(model_matches_name(M::SoundcoreA3949, "soundcore P20i"));
    assert!(model_matches_name(M::SoundcoreA3949, "Soundcore R50i"));
    assert!(!model_matches_name(M::SoundcoreA3949, "Soundcore Q30"));
    assert!(model_matches_name(
        M::SoundcoreA3954,
        "Soundcore Liberty 4 Pro"
    ));
    assert!(model_matches_name(
        M::SoundcoreA3062,
        "Soundcore Space One Pro"
    ));
    assert!(model_matches_name(M::SoundcoreA3028, "Soundcore Q30"));
    assert!(model_matches_name(M::SoundcoreA3028, "Soundcore Life Q30"));
    assert!(!model_matches_name(M::SoundcoreA3959, "soundcore P20i"));
    assert!(!model_matches_name(
        M::SoundcoreDevelopment,
        "Soundcore Development Information"
    ));

    assert!(matches_name_query("Soundcore Space One Pro", "SPACE ONE"));
    assert!(matches_name_query("soundcore P20i", "p20"));
    assert!(!matches_name_query("Soundcore Space One Pro", "Q30"));
    assert!(matches_name_query("Soundcore Space One Pro", ""));
}

#[test]
fn corrupted_fixtures_are_rejected_instead_of_silently_selected() {
    // A fixture that names A3954 but carries the R60i NC service is selected by
    // the service UUID, not silently kept as A3954.
    let corrupted = resolve_model("Soundcore Liberty 4 Pro", &[D1202C_SERVICE]);
    assert_eq!(corrupted, ModelResolution::Selected(M::SoundcoreD1202C));
    assert_ne!(corrupted, ModelResolution::Selected(M::SoundcoreA3954));

    // Adding the other recorded family UUID turns the fixture contradictory
    // instead of silently keeping the first code.
    let contradictory = resolve_model("soundcore R60i NC", &[D1202C_SERVICE, D1202_SERVICE]);
    assert_ne!(contradictory, ModelResolution::Selected(M::SoundcoreD1202C));
    assert_eq!(
        contradictory,
        ModelResolution::Ambiguous {
            candidates: vec![M::SoundcoreD1202, M::SoundcoreD1202C],
        }
    );

    // A fixture with an unsupported name stays unknown rather than falling
    // back to A3954 or a demo entry.
    assert_eq!(
        resolve_model("Soundcore Unknown Prototype", &[]),
        ModelResolution::Unknown
    );
}

#[test]
fn discovery_module_has_no_legacy_session_or_protocol_layer_references() {
    // The scanner must catch a forbidden reference and ignore comments, so a
    // future module file cannot slip a legacy path past this test.
    assert_eq!(
        legacy_references("use crate::devices::DeviceModel;"),
        vec!["crate::devices"]
    );
    assert_eq!(
        legacy_references("let session = OpenSCQ30Session::new();"),
        vec!["OpenSCQ30Session"]
    );
    assert!(legacy_references("// OpenSCQ30Session is intentionally not referenced").is_empty());

    let directory = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("src")
        .join("discovery");
    let mut files = Vec::new();
    collect_rust_sources(&directory, &mut files);
    files.sort();
    let relative: Vec<String> = files
        .iter()
        .map(|path| {
            path.strip_prefix(&directory)
                .unwrap()
                .to_string_lossy()
                .replace('\\', "/")
        })
        .collect();
    for expected in ["mod.rs", "rules.rs", "source.rs", "stub.rs"] {
        assert!(
            relative.iter().any(|file| file == expected),
            "{expected} missing from the scanned discovery module"
        );
    }
    for (path, name) in files.iter().zip(relative) {
        if name == "tests.rs" {
            continue;
        }
        let source = std::fs::read_to_string(path).unwrap();
        let found = legacy_references(&source);
        assert!(
            found.is_empty(),
            "{name} references forbidden legacy paths: {found:?}"
        );
    }
}

#[test]
fn redacted_mac_matches_the_transport_golden_contract() {
    let address = RedactedMac::from_octets([0x02, 0x11, 0x22, 0x33, 0x44, 0x55]);
    assert_eq!(address.octets(), [0x02, 0x11, 0x22, 0x33, 0x44, 0x55]);
    assert_eq!(format!("{address:?}"), "<redacted-mac>");
    assert_eq!(format!("{address}"), "<redacted-mac>");
    assert_eq!(address.to_string(), "<redacted-mac>");
    assert_eq!(format!("[{address:?}]"), "[<redacted-mac>]");
    assert_eq!(RedactedMac::from_octets(address.octets()), address);
    assert_ne!(
        address,
        RedactedMac::from_octets([0x02, 0x11, 0x22, 0x33, 0x44, 0x56])
    );
    let formatted = format!("{address} {address:?}");
    assert!(!formatted.contains("02:11"));
    assert!(!formatted.to_lowercase().contains("0211"));
}

#[test]
fn debug_records_redact_addresses_and_bluetooth_names() {
    let address = RedactedMac::from_octets([0x02, 0xaa, 0xbb, 0xcc, 0xdd, 0xee]);
    let name = "Synthetic Hidden Bluetooth Name";
    let discovered = DiscoveredDevice::new(address, name, [UNRELATED]);
    let debug = format!("{discovered:?}");
    assert!(!debug.to_lowercase().contains("hidden"));
    assert!(!debug.to_lowercase().contains("aa"));
    assert!(debug.contains("<redacted-mac>"));
    assert!(debug.contains("<redacted-name>"));
    assert_eq!(discovered.address(), address);
    assert_eq!(discovered.name(), name);
    assert_eq!(discovered.services(), &[UNRELATED]);

    for error in [
        DiscoveryError::PermissionDenied,
        DiscoveryError::BluetoothDisabled,
        DiscoveryError::Unavailable,
        DiscoveryError::Empty,
        DiscoveryError::Cancelled,
        DiscoveryError::Stale,
    ] {
        let text = format!("{error} {error:?}").to_lowercase();
        assert!(!text.contains("02:"));
        assert!(!text.contains("hidden"));
    }
}

#[tokio::test]
async fn failure_causes_are_typed_and_never_return_a_demo_device() {
    for error in [
        DiscoveryError::PermissionDenied,
        DiscoveryError::BluetoothDisabled,
        DiscoveryError::Unavailable,
    ] {
        let source = Arc::new(StubDiscoverySource::new());
        source.push_error(error);
        let discovery = Discovery::new(source);
        assert_eq!(discovery.search(DiscoveryRequest::new()).await, Err(error));
    }

    let source = Arc::new(StubDiscoverySource::new());
    source.push_devices(Vec::new());
    let discovery = Discovery::new(source);
    assert_eq!(
        discovery.search(DiscoveryRequest::new()).await,
        Err(DiscoveryError::Empty)
    );

    let source = Arc::new(StubDiscoverySource::new());
    source.push_devices(vec![device(1, "Soundcore Liberty 4 Pro", &[])]);
    let discovery = Discovery::new(source);
    assert_eq!(
        discovery
            .search(DiscoveryRequest::new().with_name_query("no-such-device"))
            .await,
        Err(DiscoveryError::Empty)
    );

    let source = Arc::new(StubDiscoverySource::new());
    source.push_devices(vec![device(2, "Soundcore Space One Pro", &[])]);
    let discovery = Discovery::new(source);
    let snapshot = discovery.search(DiscoveryRequest::new()).await.unwrap();
    assert_eq!(snapshot.variants().len(), 1);
    assert_eq!(snapshot.variants()[0].address(), mac(2));
    assert_eq!(
        snapshot.variants()[0].model(),
        &ModelResolution::Selected(M::SoundcoreA3062)
    );
    assert!(
        !snapshot
            .variants()
            .iter()
            .any(|variant| variant.address().octets()
                == M::SoundcoreA3062.demo_mac_address().into_array())
    );
}

#[tokio::test]
async fn held_stub_failure_is_returned_as_a_typed_cause() {
    let source = Arc::new(StubDiscoverySource::new());
    let gate = source.push_held();
    let discovery = Discovery::new(source.clone());
    let task = tokio::spawn({
        let discovery = discovery.clone();
        async move { discovery.search(DiscoveryRequest::new()).await }
    });
    wait_for_calls(&source, 1).await;
    assert!(gate.fail(DiscoveryError::BluetoothDisabled));
    assert_eq!(task.await.unwrap(), Err(DiscoveryError::BluetoothDisabled));

    let gate = source.push_held();
    let task = tokio::spawn({
        let discovery = discovery.clone();
        async move { discovery.search(DiscoveryRequest::new()).await }
    });
    wait_for_calls(&source, 2).await;
    discovery.cancel();
    assert_eq!(task.await.unwrap(), Err(DiscoveryError::Cancelled));
    assert!(!gate.fail(DiscoveryError::Unavailable));
}

#[tokio::test]
async fn suggested_follows_the_resolved_model_including_service_metadata() {
    let source = Arc::new(StubDiscoverySource::new());
    source.push_devices(desktop_sample_devices());
    let discovery = Discovery::new(source.clone());
    let snapshot = discovery
        .search(DiscoveryRequest::new().with_requested_model(M::SoundcoreA3949))
        .await
        .unwrap();
    let suggested: Vec<(u8, bool)> = snapshot
        .variants()
        .iter()
        .map(|variant| (variant.address().octets()[5], variant.is_suggested()))
        .collect();
    assert_eq!(
        suggested,
        vec![(3, true), (1, false), (2, false), (4, false), (5, false),]
    );
    let r50i_nc = snapshot.variant_for_address(mac(4)).unwrap();
    assert_eq!(
        r50i_nc.model(),
        &ModelResolution::Selected(M::SoundcoreA3959)
    );
    assert!(!r50i_nc.is_suggested());

    for (requested, expected_address) in [
        (M::SoundcoreA3959, 4u8),
        (M::SoundcoreA3028, 5),
        (M::SoundcoreA3949, 3),
        (M::SoundcoreA3954, 1),
        (M::SoundcoreA3062, 2),
    ] {
        source.push_devices(desktop_sample_devices());
        let snapshot = discovery
            .search(DiscoveryRequest::new().with_requested_model(requested))
            .await
            .unwrap();
        let suggested_addresses: Vec<u8> = snapshot
            .variants()
            .iter()
            .filter(|variant| variant.is_suggested())
            .map(|variant| variant.address().octets()[5])
            .collect();
        assert_eq!(
            suggested_addresses,
            vec![expected_address],
            "requested {requested:?}"
        );
    }
}

#[tokio::test]
async fn suggested_for_the_d1202_family_follows_the_service_uuid() {
    let source = Arc::new(StubDiscoverySource::new());
    source.push_devices(vec![
        device(7, "soundcore P31i", &[D1202_SERVICE]),
        device(8, "soundcore P31i", &[D1202C_SERVICE]),
        device(9, "soundcore R60i NC", &[D1202C_SERVICE, D1202_SERVICE]),
    ]);
    let discovery = Discovery::new(source);
    let snapshot = discovery
        .search(DiscoveryRequest::new().with_requested_model(M::SoundcoreD1202C))
        .await
        .unwrap();
    let d1202 = snapshot.variant_for_address(mac(7)).unwrap();
    assert_eq!(d1202.model(), &ModelResolution::Selected(M::SoundcoreD1202));
    assert!(!d1202.is_suggested());
    let d1202c = snapshot.variant_for_address(mac(8)).unwrap();
    assert_eq!(
        d1202c.model(),
        &ModelResolution::Selected(M::SoundcoreD1202C)
    );
    assert!(d1202c.is_suggested());
    let contradictory = snapshot.variant_for_address(mac(9)).unwrap();
    assert_eq!(
        contradictory.model(),
        &ModelResolution::Ambiguous {
            candidates: vec![M::SoundcoreD1202, M::SoundcoreD1202C],
        }
    );
    assert!(!contradictory.is_suggested());
}

#[tokio::test]
async fn desktop_source_search_suggests_and_filters_independent_devices() {
    let source = Arc::new(StubDiscoverySource::new());
    source.push_devices(desktop_sample_devices());
    let discovery = Discovery::new(source.clone());
    let request = DiscoveryRequest::new()
        .with_requested_model(M::SoundcoreA3062)
        .with_name_query("soundcore");
    let snapshot = discovery.search(request).await.unwrap();
    let order: Vec<(RedactedMac, ModelResolution, bool)> = snapshot
        .variants()
        .iter()
        .map(|variant| {
            (
                variant.address(),
                variant.model().clone(),
                variant.is_suggested(),
            )
        })
        .collect();
    assert_eq!(
        order,
        vec![
            (mac(2), ModelResolution::Selected(M::SoundcoreA3062), true),
            (mac(1), ModelResolution::Selected(M::SoundcoreA3954), false),
            (mac(3), ModelResolution::Selected(M::SoundcoreA3949), false),
            (mac(4), ModelResolution::Selected(M::SoundcoreA3959), false),
            (mac(5), ModelResolution::Selected(M::SoundcoreA3028), false),
        ]
    );
    assert_ne!(
        snapshot.variant_for_address(mac(1)).unwrap().service(),
        SERIAL_PORT
    );
    assert_ne!(
        snapshot.variant_for_address(mac(2)).unwrap().service(),
        SERIAL_PORT
    );
    assert_ne!(
        snapshot.variant_for_address(mac(3)).unwrap().service(),
        SERIAL_PORT
    );
    assert_eq!(
        snapshot.variant_for_address(mac(4)).unwrap().service(),
        SERIAL_PORT
    );
    assert_eq!(
        snapshot.variant_for_address(mac(5)).unwrap().service(),
        SERIAL_PORT
    );
    assert!(snapshot.variant_for_address(mac(2)).is_some());
    assert!(snapshot.variant_for_address(mac(99)).is_none());

    source.push_devices(desktop_sample_devices());
    let filtered = discovery
        .search(DiscoveryRequest::new().with_name_query("P20i"))
        .await
        .unwrap();
    assert_eq!(filtered.variants().len(), 1);
    assert_eq!(filtered.variants()[0].address(), mac(3));
    assert_eq!(
        filtered.variants()[0].model(),
        &ModelResolution::Selected(M::SoundcoreA3949)
    );
}

#[tokio::test]
async fn android_source_resolves_by_address_and_service_on_independent_inputs() {
    let source = Arc::new(StubDiscoverySource::new());
    source.push_devices(vec![
        device(0x21, "soundcore P31i", &[SERIAL_PORT, D1202C_SERVICE]),
        device(0x22, "soundcore R60i NC", &[D1202_SERVICE, D1202C_SERVICE]),
        device(0x23, "Soundcore Space One Pro", &[]),
        device(0x24, "Unrelated Speaker", &[UNRELATED]),
    ]);
    let discovery = Discovery::new(source);
    let snapshot = discovery.search(DiscoveryRequest::new()).await.unwrap();
    assert_eq!(snapshot.variants().len(), 4);

    let p31i = snapshot.variant_for_address(mac(0x21)).unwrap();
    assert_eq!(p31i.service(), D1202C_SERVICE);
    assert_eq!(p31i.model(), &ModelResolution::Selected(M::SoundcoreD1202C));

    let contradictory = snapshot.variant_for_address(mac(0x22)).unwrap();
    assert_eq!(contradictory.service(), D1202_SERVICE);
    assert_eq!(
        contradictory.model(),
        &ModelResolution::Ambiguous {
            candidates: vec![M::SoundcoreD1202, M::SoundcoreD1202C],
        }
    );

    let space = snapshot.variant_for_address(mac(0x23)).unwrap();
    assert_eq!(space.service(), SERIAL_PORT);
    assert_eq!(space.model(), &ModelResolution::Selected(M::SoundcoreA3062));

    let unrelated = snapshot.variant_for_address(mac(0x24)).unwrap();
    assert_eq!(unrelated.service(), SERIAL_PORT);
    assert_eq!(unrelated.model(), &ModelResolution::Unknown);
}

#[tokio::test]
async fn search_reports_redact_addresses_and_names() {
    let source = Arc::new(StubDiscoverySource::new());
    source.push_devices(vec![device(
        0x31,
        "Synthetic Hidden Bluetooth Name",
        &[UNRELATED],
    )]);
    let discovery = Discovery::new(source);
    let snapshot = discovery.search(DiscoveryRequest::new()).await.unwrap();
    assert_eq!(snapshot.variants().len(), 1);
    let text = format!("{snapshot:?}").to_lowercase();
    assert!(!text.contains("hidden"));
    assert!(!text.contains("02:00"));
    assert!(!text.contains("0200"));
    assert!(text.contains("redacted"));
}

#[tokio::test]
async fn cancel_reports_cancelled_and_drops_the_pending_platform_search() {
    let source = Arc::new(StubDiscoverySource::new());
    let gate = source.push_held();
    let discovery = Discovery::new(source.clone());
    let task = tokio::spawn({
        let discovery = discovery.clone();
        async move { discovery.search(DiscoveryRequest::new()).await }
    });
    wait_for_calls(&source, 1).await;
    discovery.cancel();
    assert_eq!(task.await.unwrap(), Err(DiscoveryError::Cancelled));
    assert!(!gate.release(vec![device(1, "Soundcore Liberty 4 Pro", &[])]));

    source.push_devices(vec![device(3, "Soundcore Space One Pro", &[])]);
    let snapshot = discovery.search(DiscoveryRequest::new()).await.unwrap();
    assert_eq!(snapshot.variants().len(), 1);
    assert_eq!(snapshot.variants()[0].address(), mac(3));
}

#[tokio::test]
async fn cancel_before_search_does_not_affect_the_next_search() {
    let source = Arc::new(StubDiscoverySource::new());
    source.push_devices(vec![device(4, "Soundcore Space One Pro", &[])]);
    let discovery = Discovery::new(source);
    discovery.cancel();
    let snapshot = discovery.search(DiscoveryRequest::new()).await.unwrap();
    assert_eq!(discovery.validate(&snapshot), Ok(()));
    let variants = snapshot.into_variants();
    assert_eq!(variants.len(), 1);
    assert_eq!(variants[0].address(), mac(4));
}

#[tokio::test]
async fn repeated_search_supersedes_old_results_and_rejects_old_targets() {
    let address = mac(9);
    let old_device = DiscoveredDevice::new(address, "soundcore P31i", [D1202_SERVICE]);
    let new_device = DiscoveredDevice::new(address, "soundcore P31i", [D1202C_SERVICE]);
    let source = Arc::new(StubDiscoverySource::new());
    let first_gate = source.push_held();
    let second_gate = source.push_held();
    let discovery = Discovery::new(source.clone());

    let first = tokio::spawn({
        let discovery = discovery.clone();
        async move { discovery.search(DiscoveryRequest::new()).await }
    });
    wait_for_calls(&source, 1).await;
    let second = tokio::spawn({
        let discovery = discovery.clone();
        async move { discovery.search(DiscoveryRequest::new()).await }
    });
    wait_for_calls(&source, 2).await;

    let _ = first_gate.release(vec![old_device]);
    assert_eq!(first.await.unwrap(), Err(DiscoveryError::Stale));

    assert!(second_gate.release(vec![new_device]));
    let snapshot = second.await.unwrap().unwrap();
    assert_eq!(snapshot.variants().len(), 1);
    assert_eq!(snapshot.variants()[0].address(), address);
    assert_eq!(snapshot.variants()[0].service(), D1202C_SERVICE);
    assert_eq!(
        snapshot.variants()[0].model(),
        &ModelResolution::Selected(M::SoundcoreD1202C)
    );
    assert_eq!(discovery.validate(&snapshot), Ok(()));
}

#[tokio::test]
async fn search_generation_sequence_advances_and_is_shared_by_clones() {
    let source = Arc::new(StubDiscoverySource::new());
    source.push_devices(vec![device(1, "Soundcore Liberty 4 Pro", &[])]);
    source.push_devices(vec![device(2, "Soundcore Space One Pro", &[])]);
    source.push_devices(vec![device(3, "soundcore P20i", &[])]);
    let discovery = Discovery::new(source);
    let first = discovery.search(DiscoveryRequest::new()).await.unwrap();
    assert_eq!(first.generation().sequence(), 1);
    let clone = discovery.clone();
    let second = clone.search(DiscoveryRequest::new()).await.unwrap();
    assert_eq!(second.generation().sequence(), 2);
    assert_ne!(first.generation(), second.generation());
    assert_eq!(discovery.validate(&first), Err(DiscoveryError::Stale));
    assert_eq!(discovery.validate(&second), Ok(()));
    assert_eq!(clone.validate(&second), Ok(()));
    discovery.cancel();
    let third = discovery.search(DiscoveryRequest::new()).await.unwrap();
    assert_eq!(third.generation().sequence(), 4);
    assert_eq!(discovery.validate(&third), Ok(()));
}

#[tokio::test]
async fn snapshot_from_another_discovery_instance_is_rejected() {
    let source_a = Arc::new(StubDiscoverySource::new());
    let source_b = Arc::new(StubDiscoverySource::new());
    source_a.push_devices(vec![device(1, "Soundcore Liberty 4 Pro", &[])]);
    source_b.push_devices(vec![device(2, "Soundcore Space One Pro", &[])]);
    let a = Discovery::new(source_a);
    let b = Discovery::new(source_b);
    let snap_a = a.search(DiscoveryRequest::new()).await.unwrap();
    let snap_b = b.search(DiscoveryRequest::new()).await.unwrap();
    assert_eq!(snap_a.generation().sequence(), 1);
    assert_eq!(snap_b.generation().sequence(), 1);
    assert_ne!(snap_a.generation(), snap_b.generation());
    assert_eq!(a.validate(&snap_a), Ok(()));
    assert_eq!(b.validate(&snap_b), Ok(()));
    assert_eq!(b.validate(&snap_a), Err(DiscoveryError::Stale));
    assert_eq!(a.validate(&snap_b), Err(DiscoveryError::Stale));
    let a_clone = a.clone();
    assert_eq!(a_clone.validate(&snap_a), Ok(()));
}

#[tokio::test]
async fn stale_snapshot_cannot_be_attached_to_a_later_search() {
    let source = Arc::new(StubDiscoverySource::new());
    let discovery = Discovery::new(source.clone());
    source.push_devices(vec![DiscoveredDevice::new(
        mac(10),
        "soundcore P31i",
        [D1202_SERVICE],
    )]);
    let first = discovery.search(DiscoveryRequest::new()).await.unwrap();
    assert_eq!(
        first.variants()[0].model(),
        &ModelResolution::Selected(M::SoundcoreD1202)
    );

    source.push_devices(vec![DiscoveredDevice::new(
        mac(10),
        "soundcore R60i NC",
        [D1202C_SERVICE],
    )]);
    let second = discovery.search(DiscoveryRequest::new()).await.unwrap();
    assert_eq!(
        second.variants()[0].model(),
        &ModelResolution::Selected(M::SoundcoreD1202C)
    );
    assert_eq!(discovery.validate(&first), Err(DiscoveryError::Stale));
    assert_eq!(discovery.validate(&second), Ok(()));

    discovery.cancel();
    assert_eq!(discovery.validate(&second), Err(DiscoveryError::Stale));
}

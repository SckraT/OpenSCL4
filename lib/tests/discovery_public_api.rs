//! Public discovery API exercised from outside the library crate.
//!
//! `ExternalSource` implements [`DiscoverySource`] in a separate crate, which
//! proves that a platform adapter can be wired through the exported contract
//! without the legacy session or protocol layer.

#[cfg(test)]
mod tests {
    use std::{
        collections::{HashSet, VecDeque},
        sync::{Arc, Mutex, PoisonError},
    };

    use async_trait::async_trait;
    use openscl4_models::ModelDriver;
    use openscl4_transport::ConnectTarget;
    use openscq30_lib::{
        DeviceModel, DiscoveredDevice, Discovery, DiscoveryError, DiscoveryRequest,
        DiscoverySource, ModelResolution, RedactedMac, SERIAL_PORT_UUID, StubDiscoveryGate,
        StubDiscoverySource, available_models, discovery, driver_for_model,
        is_soundcore_vendor_service, matches_name_query, model_code, model_matches_name,
        resolve_model, select_service,
    };
    use uuid::{Uuid, uuid};

    const D1202_SERVICE: Uuid = uuid!("0cf12d31-fac3-4553-bd80-d6832e7d1202");
    const D1202C_SERVICE: Uuid = uuid!("0cf12d31-fac3-4553-bd80-d6832e71202c");
    const VENDOR_A3949: Uuid = uuid!("0cf12d31-fac3-4553-bd80-d6832e7b3949");

    fn mac(last: u8) -> RedactedMac {
        RedactedMac::from_octets([0x02, 0x00, 0x00, 0x00, 0x00, last])
    }

    fn device(last: u8, name: &str, services: &[Uuid]) -> DiscoveredDevice {
        DiscoveredDevice::new(mac(last), name, services.iter().copied())
    }

    fn catalog() -> Vec<DiscoveredDevice> {
        vec![
            device(0x11, "soundcore P20i", &[SERIAL_PORT_UUID, VENDOR_A3949]),
            device(0x12, "Soundcore R50i NC", &[SERIAL_PORT_UUID]),
            device(0x13, "soundcore P31i", &[D1202_SERVICE]),
            device(0x14, "soundcore P31i", &[D1202C_SERVICE]),
        ]
    }

    struct ExternalSource {
        responses: Mutex<VecDeque<Result<Vec<DiscoveredDevice>, DiscoveryError>>>,
    }

    impl ExternalSource {
        fn new(
            responses: impl IntoIterator<Item = Result<Vec<DiscoveredDevice>, DiscoveryError>>,
        ) -> Self {
            Self {
                responses: Mutex::new(responses.into_iter().collect()),
            }
        }
    }

    #[async_trait]
    impl DiscoverySource for ExternalSource {
        async fn discover(&self) -> Result<Vec<DiscoveredDevice>, DiscoveryError> {
            self.responses
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .pop_front()
                .unwrap_or(Err(DiscoveryError::Unavailable))
        }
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

    #[tokio::test]
    async fn discovery_passes_the_same_redacted_address_to_the_transport() {
        let octets = [0x02, 0xab, 0xcd, 0xef, 0x54, 0x76];
        let address: discovery::RedactedMac = RedactedMac::from_octets(octets);
        let name = "Synthetic private soundcore P20i";
        let discovery = Discovery::new(ExternalSource::new([
            Ok(vec![DiscoveredDevice::new(address, name, [VENDOR_A3949])]),
            Err(DiscoveryError::PermissionDenied),
        ]));
        let snapshot = discovery.search(DiscoveryRequest::new()).await.unwrap();
        let variant = snapshot.variant_for_address(address).unwrap();
        let target =
            ConnectTarget::from_mac(variant.address()).with_service(*variant.service().as_bytes());
        assert_eq!(target.mac, address);
        assert_eq!(target.mac.octets(), octets);
        assert_eq!(target.service, Some(*VENDOR_A3949.as_bytes()));
        assert!(HashSet::from([address]).contains(&target.mac));

        let denied = discovery.search(DiscoveryRequest::new()).await.unwrap_err();
        assert_eq!(denied, DiscoveryError::PermissionDenied);
        let report = format!("{snapshot:?} {denied:?} {denied} {:?}", target.mac).to_lowercase();
        assert!(report.contains("<redacted-mac>"));
        assert!(report.contains("<redacted-name>"));
        for secret in [
            "synthetic private",
            "02:ab:cd:ef:54:76",
            "02-ab-cd-ef-54-76",
            "02abcdef5476",
            "[2, 171, 205, 239, 84, 118]",
        ] {
            assert!(
                !report.contains(secret),
                "a discovery report exposed private data"
            );
        }
    }

    #[tokio::test]
    async fn external_source_searches_and_validates_through_the_public_api() {
        let source = Arc::new(ExternalSource::new([
            Ok(catalog()),
            Ok(catalog()),
            Ok(catalog()),
            Err(DiscoveryError::PermissionDenied),
        ]));
        let discovery = Discovery::new(source);

        let snapshot = discovery
            .search(DiscoveryRequest::new().with_requested_model(DeviceModel::SoundcoreA3949))
            .await
            .unwrap();
        assert_eq!(snapshot.variants().len(), 4);
        let p20i = snapshot.variant_for_address(mac(0x11)).unwrap();
        assert_eq!(p20i.service(), VENDOR_A3949);
        assert_eq!(
            p20i.model(),
            &ModelResolution::Selected(DeviceModel::SoundcoreA3949)
        );
        assert!(p20i.is_suggested());
        let r50i_nc = snapshot.variant_for_address(mac(0x12)).unwrap();
        assert_eq!(r50i_nc.service(), SERIAL_PORT_UUID);
        assert_eq!(
            r50i_nc.model(),
            &ModelResolution::Selected(DeviceModel::SoundcoreA3959)
        );
        assert!(!r50i_nc.is_suggested());
        assert_eq!(discovery.validate(&snapshot), Ok(()));

        let debug = format!("{snapshot:?}");
        assert!(!debug.contains("P20i"));
        assert!(!debug.contains("R50i NC"));
        assert!(debug.contains("<redacted-name>"));
        assert!(debug.contains("<redacted-mac>"));

        let d1202c_snapshot = discovery
            .search(DiscoveryRequest::new().with_requested_model(DeviceModel::SoundcoreD1202C))
            .await
            .unwrap();
        let d1202 = d1202c_snapshot.variant_for_address(mac(0x13)).unwrap();
        assert_eq!(d1202.service(), D1202_SERVICE);
        assert_eq!(
            d1202.model(),
            &ModelResolution::Selected(DeviceModel::SoundcoreD1202)
        );
        assert!(!d1202.is_suggested());
        let d1202c = d1202c_snapshot.variant_for_address(mac(0x14)).unwrap();
        assert_eq!(d1202c.service(), D1202C_SERVICE);
        assert_eq!(
            d1202c.model(),
            &ModelResolution::Selected(DeviceModel::SoundcoreD1202C)
        );
        assert!(d1202c.is_suggested());
        assert_eq!(discovery.validate(&snapshot), Err(DiscoveryError::Stale));
        assert_eq!(discovery.validate(&d1202c_snapshot), Ok(()));

        let filtered = discovery
            .search(DiscoveryRequest::new().with_name_query("p31i"))
            .await
            .unwrap();
        assert_eq!(filtered.variants().len(), 2);
        let filtered_names: Vec<&str> = filtered
            .variants()
            .iter()
            .map(|variant| variant.name())
            .collect();
        assert_eq!(filtered_names, vec!["soundcore P31i", "soundcore P31i"]);
        let filtered_addresses: Vec<[u8; 6]> = filtered
            .variants()
            .iter()
            .map(|variant| variant.address().octets())
            .collect();
        assert_eq!(
            filtered_addresses,
            vec![
                [0x02, 0x00, 0x00, 0x00, 0x00, 0x13],
                [0x02, 0x00, 0x00, 0x00, 0x00, 0x14],
            ]
        );
        assert_eq!(
            filtered.variants()[0].model(),
            &ModelResolution::Selected(DeviceModel::SoundcoreD1202)
        );
        assert_eq!(
            filtered.variants()[1].model(),
            &ModelResolution::Selected(DeviceModel::SoundcoreD1202C)
        );

        assert_eq!(
            discovery.search(DiscoveryRequest::new()).await,
            Err(DiscoveryError::PermissionDenied)
        );
    }

    #[tokio::test]
    async fn external_source_refusals_are_typed_and_never_return_a_demo_device() {
        for error in [
            DiscoveryError::PermissionDenied,
            DiscoveryError::BluetoothDisabled,
            DiscoveryError::Unavailable,
            DiscoveryError::Empty,
            DiscoveryError::Cancelled,
            DiscoveryError::Stale,
        ] {
            let source = Arc::new(ExternalSource::new([Err(error)]));
            let discovery = Discovery::new(source);
            assert_eq!(discovery.search(DiscoveryRequest::new()).await, Err(error));
        }
        let source = Arc::new(ExternalSource::new([Ok(Vec::new())]));
        let discovery = Discovery::new(source);
        assert_eq!(
            discovery.search(DiscoveryRequest::new()).await,
            Err(DiscoveryError::Empty)
        );
    }

    #[tokio::test]
    async fn public_stub_gate_releases_devices_and_typed_failures() {
        let source = Arc::new(StubDiscoverySource::new());
        let discovery = Discovery::new(source.clone());
        let gate: StubDiscoveryGate = source.push_held();
        let task = tokio::spawn({
            let discovery = discovery.clone();
            async move { discovery.search(DiscoveryRequest::new()).await }
        });
        wait_for_calls(&source, 1).await;
        assert!(gate.release(vec![device(0x21, "Soundcore Space One Pro", &[])]));
        let snapshot = task.await.unwrap().unwrap();
        assert_eq!(
            snapshot.variants()[0].model(),
            &ModelResolution::Selected(DeviceModel::SoundcoreA3062)
        );

        let gate = source.push_held();
        let task = tokio::spawn({
            let discovery = discovery.clone();
            async move { discovery.search(DiscoveryRequest::new()).await }
        });
        wait_for_calls(&source, 2).await;
        assert!(gate.fail(DiscoveryError::BluetoothDisabled));
        assert_eq!(task.await.unwrap(), Err(DiscoveryError::BluetoothDisabled));

        let gate = source.push_held();
        let task = tokio::spawn({
            let discovery = discovery.clone();
            async move { discovery.search(DiscoveryRequest::new()).await }
        });
        wait_for_calls(&source, 3).await;
        discovery.cancel();
        assert_eq!(task.await.unwrap(), Err(DiscoveryError::Cancelled));
        assert!(!gate.release(vec![device(0x22, "Soundcore Space One Pro", &[])]));
        assert_eq!(discovery.validate(&snapshot), Err(DiscoveryError::Stale));
    }

    #[tokio::test]
    async fn snapshot_from_another_discovery_instance_is_rejected_through_the_public_api() {
        let source_a = Arc::new(StubDiscoverySource::new());
        source_a.push_devices(catalog());
        let a = Discovery::new(source_a);
        let b = Discovery::new(StubDiscoverySource::new());
        let snapshot = a.search(DiscoveryRequest::new()).await.unwrap();
        assert_eq!(b.validate(&snapshot), Err(DiscoveryError::Stale));
        assert_eq!(a.validate(&snapshot), Ok(()));
        a.cancel();
        assert_eq!(a.validate(&snapshot), Err(DiscoveryError::Stale));
    }

    #[test]
    fn public_helpers_expose_models_and_services() {
        let models = available_models();
        assert_eq!(models.len(), 40);
        assert!(!models.contains(&DeviceModel::SoundcoreDevelopment));
        assert_eq!(model_code(DeviceModel::SoundcoreA3954), "A3954");
        assert_eq!(
            driver_for_model(DeviceModel::SoundcoreA3954),
            Some(ModelDriver::A3954)
        );
        assert_eq!(driver_for_model(DeviceModel::SoundcoreDevelopment), None);
        assert_eq!(
            resolve_model("Soundcore R50i NC", &[]),
            ModelResolution::Selected(DeviceModel::SoundcoreA3959)
        );
        assert!(!model_matches_name(
            DeviceModel::SoundcoreA3949,
            "Soundcore R50i NC"
        ));
        assert!(model_matches_name(
            DeviceModel::SoundcoreA3959,
            "Soundcore R50i NC"
        ));
        assert!(matches_name_query("Soundcore Space One Pro", "SPACE ONE"));
        assert!(!matches_name_query("Soundcore Space One Pro", "Q30"));
        assert!(is_soundcore_vendor_service(VENDOR_A3949));
        assert!(!is_soundcore_vendor_service(SERIAL_PORT_UUID));
        let selected = select_service(&[SERIAL_PORT_UUID, D1202C_SERVICE]);
        assert_eq!(selected.service(), D1202C_SERVICE);
        assert_eq!(
            selected.model(),
            &ModelResolution::Selected(DeviceModel::SoundcoreD1202C)
        );
        let fallback = select_service(&[]);
        assert_eq!(fallback.service(), SERIAL_PORT_UUID);
        assert_eq!(fallback.model(), &ModelResolution::Unknown);
    }
}

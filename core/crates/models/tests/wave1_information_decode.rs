#![forbid(unsafe_code)]

//! Wave-1 information decode: the measured battery charging flags and the TWS
//! host device.
//!
//! Every value comes from an existing `core/data` state fixture and follows the
//! legacy parser the fixture documents: the single-battery models read the
//! charging byte after their level, the dual-battery models read the two flags
//! that follow the left and right levels in the legacy four-byte `DualBattery`
//! block, and the models whose legacy registration mounts the `tws_status`
//! module read the leading host byte. The reference-body families whose state
//! lives in a JSON reference assert the same fields in their own test files
//! (`a3028_family.rs`, `a3931_family.rs`, `a3933_family.rs`).

#[cfg(test)]
mod tests {
    use openscl4_models::{HostDevice, ModelDriver};

    /// The frame header is nine bytes and the checksum is the last one.
    fn body(fixture: &[u8]) -> &[u8] {
        assert_eq!(fixture[5..7], [0x01, 0x01]);
        &fixture[9..fixture.len() - 1]
    }

    fn state(model: ModelDriver, fixture: &[u8]) -> openscl4_models::DeviceState {
        model
            .decode_confirmed_state(body(fixture))
            .unwrap_or_else(|| panic!("{model:?} rejected its fixture"))
    }

    const A3004: &[u8] = include_bytes!("../../../data/a3004-pilot-state.bin");
    const A3005: &[u8] = include_bytes!("../../../data/a3005-pilot-state.bin");
    const A3027: &[u8] = include_bytes!("../../../data/a3027-state.bin");
    const A3030: &[u8] = include_bytes!("../../../data/a3030-state.bin");
    const A3033: &[u8] = include_bytes!("../../../data/a3033-pilot-state.bin");
    const A3062: &[u8] = include_bytes!("../../../data/a3062-pilot-state.bin");
    const A3116: &[u8] = include_bytes!("../../../data/a3116-pilot-state.bin");

    const A3031: &[u8] = include_bytes!("../../../data/a3031-state.bin");
    const A3909: &[u8] = include_bytes!("../../../data/a3909-state.bin");
    const A3926: &[u8] = include_bytes!("../../../data/a3926-state.bin");
    const A3930: &[u8] = include_bytes!("../../../data/a3930-state.bin");
    const A3936: &[u8] = include_bytes!("../../../data/a3936-pilot-state.bin");
    const A3944: &[u8] = include_bytes!("../../../data/a3944-pilot-state.bin");
    const A3945: &[u8] = include_bytes!("../../../data/a3945-pilot-state.bin");
    const A3947: &[u8] = include_bytes!("../../../data/a3947-pilot-state.bin");
    const A3948: &[u8] = include_bytes!("../../../data/a3948-pilot-state.bin");
    const A3949: &[u8] = include_bytes!("../../../data/a3949-pilot-state.bin");
    const A3951: &[u8] = include_bytes!("../../../data/a3951-state.bin");
    const A3952: &[u8] = include_bytes!("../../../data/a3952-pilot-state.bin");
    const A3953: &[u8] = include_bytes!("../../../data/a3953-pilot-state.bin");
    const A3954: &[u8] = include_bytes!("../../../data/a3954-pilot-state.bin");
    const A3955: &[u8] = include_bytes!("../../../data/a3955-pilot-state.bin");
    const A3957: &[u8] = include_bytes!("../../../data/a3957-pilot-state.bin");
    const A3959: &[u8] = include_bytes!("../../../data/a3959-pilot-state.bin");
    const A3968: &[u8] = include_bytes!("../../../data/a3968-pilot-state.bin");
    const D1202: &[u8] = include_bytes!("../../../data/d1202-pilot-state.bin");
    const D1202C: &[u8] = include_bytes!("../../../data/d1202c-pilot-state.bin");

    #[test]
    fn the_single_battery_models_report_the_measured_charging_flag() {
        // The captured reference states report the charging byte as zero, which
        // the legacy `IsBatteryCharging` parser reads as "not charging".
        for (model, fixture) in [
            (ModelDriver::A3004, A3004),
            (ModelDriver::A3005, A3005),
            (ModelDriver::A3027, A3027),
            (ModelDriver::A3030, A3030),
            (ModelDriver::A3033, A3033),
            (ModelDriver::A3062, A3062),
        ] {
            let state = state(model, fixture);
            assert_eq!(
                state.battery_charging,
                Some(false),
                "{model:?} reports its measured charging byte"
            );
            assert_eq!(
                (state.battery_charging_left, state.battery_charging_right),
                (None, None),
                "{model:?} has no per-side charging flags"
            );
        }
        // The A3116 frame layout has no trailing checksum after the state body.
        let a3116 = ModelDriver::A3116
            .decode_confirmed_state(&A3116[9..])
            .expect("the A3116 pilot state");
        assert_eq!(a3116.battery_charging, Some(false));
        assert_eq!(
            (a3116.battery_charging_left, a3116.battery_charging_right),
            (None, None)
        );
    }

    #[test]
    fn the_dual_battery_models_report_the_measured_per_side_charging_flags() {
        for (model, fixture, left, right) in [
            (ModelDriver::A3031, A3031, false, true),
            (ModelDriver::A3909, A3909, false, false),
            (ModelDriver::A3926, A3926, false, true),
            (ModelDriver::A3930, A3930, false, false),
            (ModelDriver::A3936, A3936, true, true),
            (ModelDriver::A3944, A3944, false, false),
            (ModelDriver::A3945, A3945, false, false),
            (ModelDriver::A3947, A3947, false, false),
            (ModelDriver::A3948, A3948, false, false),
            (ModelDriver::A3949, A3949, false, false),
            (ModelDriver::A3951, A3951, true, false),
            (ModelDriver::A3952, A3952, false, false),
            (ModelDriver::A3953, A3953, false, false),
            (ModelDriver::A3954, A3954, false, false),
            (ModelDriver::A3955, A3955, false, true),
            (ModelDriver::A3957, A3957, false, false),
            (ModelDriver::A3959, A3959, false, false),
            (ModelDriver::A3968, A3968, false, false),
            (ModelDriver::D1202, D1202, false, false),
            (ModelDriver::D1202C, D1202C, false, false),
        ] {
            let state = state(model, fixture);
            assert_eq!(
                state.battery_charging_left,
                Some(left),
                "{model:?} reports its measured left charging flag"
            );
            assert_eq!(
                state.battery_charging_right,
                Some(right),
                "{model:?} reports its measured right charging flag"
            );
            assert_eq!(
                state.battery_charging, None,
                "{model:?} reports the pair through its per-side flags"
            );
        }
    }

    #[test]
    fn the_tws_status_models_report_the_measured_host_device() {
        for (model, fixture, host) in [
            (ModelDriver::A3031, A3031, Some(HostDevice::Left)),
            (ModelDriver::A3926, A3926, Some(HostDevice::Left)),
            (ModelDriver::A3930, A3930, Some(HostDevice::Right)),
            (ModelDriver::A3936, A3936, Some(HostDevice::Right)),
            (ModelDriver::A3945, A3945, Some(HostDevice::Left)),
            (ModelDriver::A3947, A3947, Some(HostDevice::Right)),
            (ModelDriver::A3948, A3948, Some(HostDevice::Left)),
            (ModelDriver::A3949, A3949, Some(HostDevice::Right)),
            (ModelDriver::A3951, A3951, Some(HostDevice::Left)),
            (ModelDriver::A3952, A3952, Some(HostDevice::Right)),
            (ModelDriver::A3953, A3953, Some(HostDevice::Right)),
            (ModelDriver::A3954, A3954, Some(HostDevice::Right)),
            (ModelDriver::A3955, A3955, Some(HostDevice::Left)),
            (ModelDriver::A3957, A3957, Some(HostDevice::Left)),
            (ModelDriver::A3959, A3959, Some(HostDevice::Right)),
            (ModelDriver::A3968, A3968, Some(HostDevice::Left)),
            (ModelDriver::D1202, D1202, Some(HostDevice::Right)),
            (ModelDriver::D1202C, D1202C, Some(HostDevice::Right)),
        ] {
            assert_eq!(
                state(model, fixture).host_device,
                host,
                "{model:?} reports its measured TWS host"
            );
        }
    }

    #[test]
    fn a_model_without_the_legacy_tws_status_module_reports_no_host() {
        // The A3909 state starts with the shared TWS status bytes, but its legacy
        // registration mounts no `tws_status` module, so the release window never
        // exposed a host device. The modular state follows that registration.
        assert_eq!(state(ModelDriver::A3909, A3909).host_device, None);
        assert_eq!(state(ModelDriver::A3944, A3944).host_device, None);
    }

    #[test]
    fn an_unrecognized_host_or_charging_byte_stays_unconfirmed_or_not_charging() {
        // The legacy parser rejects a host byte outside the two sides, while a
        // charging byte outside one is "not charging": each fixture documents
        // its own mapping, and the modular decode keeps it.
        let mut dual = body(A3936).to_vec();
        dual[0] = 2;
        let state = ModelDriver::A3936
            .decode_confirmed_state(&dual)
            .expect("the other fields stay readable");
        assert_eq!(state.host_device, None);
        assert_eq!(state.tws_status, None);

        let mut single = body(A3004).to_vec();
        single[1] = 2;
        let state = ModelDriver::A3004
            .decode_confirmed_state(&single)
            .expect("the other fields stay readable");
        assert_eq!(state.battery_charging, Some(false));
    }
}

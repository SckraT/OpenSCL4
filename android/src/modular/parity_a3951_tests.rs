//! A6.1.4 (#469) virtual acceptance for the A3951 sound-mode sub-modes.
//!
//! The virtual A3951 serves the derived 84-byte state fixture and applies the
//! legacy `SoundModesStateModifier` bug plus the ordered temporary noise
//! canceling workaround. The assertions check the actual outbound `06 81`
//! bodies, the additional `01 01` read-back after the acknowledgement, and the
//! confirmed bridge snapshot without reading any implementation builder.

use std::sync::Arc;

use openscl4_transport_mock::{VirtualA3909, VirtualA3926, VirtualA3930, VirtualA3951};
use openscq30_lib::settings::Setting;

use super::{
    parity_contract::{
        BoxedProvider, OpenCase, RewriteProvider, catalog_entry, i32_json, open_case_with,
        parity_target, rewrite_state_body_byte, snapshot_of, string_json, wait_for, write_setting,
    },
    types::{
        ModularCommandFailure, ModularConnection, ModularReadOnlyReason, ModularRejection,
        ModularSnapshot, ModularWriteResult,
    },
};

const SOUND_MODE_COMMAND: [u8; 2] = [0x06, 0x81];
const STATE_COMMAND: [u8; 2] = [0x01, 0x01];

fn open_a3951() -> OpenCase {
    open_case_with(VirtualA3951, parity_target("A3951"))
}

fn select_value(snapshot: &ModularSnapshot, id: &str) -> String {
    let entry = catalog_entry(snapshot, id).unwrap_or_else(|| panic!("{id} is in the catalog"));
    match &entry.setting.0 {
        Setting::Select { value, .. } => value.to_string(),
        other => panic!("{id} must be a select, got {other:?}"),
    }
}

fn select_options(snapshot: &ModularSnapshot, id: &str) -> Vec<String> {
    let entry = catalog_entry(snapshot, id).unwrap_or_else(|| panic!("{id} is in the catalog"));
    match &entry.setting.0 {
        Setting::Select { setting, .. } => {
            setting.options.iter().map(ToString::to_string).collect()
        }
        other => panic!("{id} must be a select, got {other:?}"),
    }
}

fn range_value(snapshot: &ModularSnapshot, id: &str) -> (i32, i32, i32, i32) {
    let entry = catalog_entry(snapshot, id).unwrap_or_else(|| panic!("{id} is in the catalog"));
    match &entry.setting.0 {
        Setting::I32Range { setting, value } => (
            *setting.range.start(),
            *setting.range.end(),
            setting.step,
            *value,
        ),
        other => panic!("{id} must be an i32 range, got {other:?}"),
    }
}

fn next_view(open: &OpenCase, after_revision: u64) -> super::types::ModularSessionView {
    wait_for(&open.service, |view| {
        view.revision > after_revision && matches!(view.connection, ModularConnection::Ready { .. })
    })
}

fn applied_snapshot(result: ModularWriteResult, context: &str) -> ModularSnapshot {
    match result {
        ModularWriteResult::Applied { snapshot } => snapshot,
        other => panic!("{context}: expected Applied, got {other:?}"),
    }
}

#[test]
fn a3951_unknown_custom_byte_is_not_published_as_an_available_level_ten() {
    let service = super::service::ModularSessionService::new();
    let directory = tempfile::tempdir().expect("a temporary profile directory");
    service.set_profile_store(directory.path().join("profiles.json").display().to_string());
    service
        .open_with(
            RewriteProvider {
                inner: VirtualA3951,
                rewrite: Arc::new(|bytes| rewrite_state_body_byte(bytes, 80, 0x0B)),
            },
            parity_target("A3951"),
        )
        .expect("open the virtual A3951");
    let view = wait_for(&service, |view| {
        matches!(
            &view.connection,
            ModularConnection::ReadOnly {
                reason: ModularReadOnlyReason::IncompatibleState,
                model: Some(model),
                last_confirmed: None,
            } if model == "A3951"
        )
    });
    assert!(matches!(
        view.connection,
        ModularConnection::ReadOnly {
            reason: ModularReadOnlyReason::IncompatibleState,
            ..
        }
    ));
    assert_eq!(
        write_setting(&service, &view, "customNoiseCanceling", &i32_json(10)),
        ModularWriteResult::Rejected {
            reason: ModularRejection::ReadOnly
        },
        "raw 0x0B never becomes an Available customNoiseCanceling=10 catalog control"
    );
    assert!(matches!(
        service.current_view().connection,
        ModularConnection::ReadOnly {
            reason: ModularReadOnlyReason::IncompatibleState,
            ..
        }
    ));
    let _ = service.close_session();
}

fn patched_a3951(patches: &'static [(usize, u8)]) -> OpenCase {
    open_case_with(
        RewriteProvider {
            inner: VirtualA3951,
            rewrite: Arc::new(move |bytes| {
                for &(offset, value) in patches {
                    rewrite_state_body_byte(bytes, offset, value);
                }
            }),
        },
        parity_target("A3951"),
    )
}

#[test]
fn a3951_reconstructed_fixture_variants_execute_their_declared_scenarios() {
    // a3951.noise-canceling-mode.outdoor-reconstruction
    let open = patched_a3951(&[(77, 0), (79, 1), (80, 0)]);
    let initial = snapshot_of(&open.ready).clone();
    assert_eq!(select_value(&initial, "ambientSoundMode"), "NoiseCanceling");
    assert_eq!(select_value(&initial, "noiseCancelingMode"), "Transport");
    assert_eq!(select_value(&initial, "transparencyMode"), "VocalMode");
    assert_eq!(range_value(&initial, "customNoiseCanceling").3, 0);
    let result = write_setting(
        &open.service,
        &open.ready,
        "noiseCancelingMode",
        &string_json("Outdoor"),
    );
    let changed = applied_snapshot(result, "fixture noise-canceling Outdoor");
    assert_eq!(
        open.frames.bodies(SOUND_MODE_COMMAND),
        vec![vec![0, 1, 1, 0]]
    );
    assert_eq!(select_value(&changed, "ambientSoundMode"), "NoiseCanceling");
    assert_eq!(select_value(&changed, "noiseCancelingMode"), "Outdoor");
    assert_eq!(select_value(&changed, "transparencyMode"), "VocalMode");
    assert_eq!(range_value(&changed, "customNoiseCanceling").3, 0);
    assert_eq!(changed.equalizer, initial.equalizer);

    // a3951.transparency-mode.fully-transparent-reconstruction
    let open = patched_a3951(&[(77, 1), (78, 0), (80, 0)]);
    let initial = snapshot_of(&open.ready).clone();
    assert_eq!(select_value(&initial, "ambientSoundMode"), "Transparency");
    assert_eq!(select_value(&initial, "noiseCancelingMode"), "Transport");
    assert_eq!(select_value(&initial, "transparencyMode"), "VocalMode");
    assert_eq!(range_value(&initial, "customNoiseCanceling").3, 0);
    let result = write_setting(
        &open.service,
        &open.ready,
        "transparencyMode",
        &string_json("FullyTransparent"),
    );
    let changed = applied_snapshot(result, "fixture transparency FullyTransparent");
    assert_eq!(
        open.frames.bodies(SOUND_MODE_COMMAND),
        vec![vec![1, 0, 0, 0]]
    );
    assert_eq!(select_value(&changed, "ambientSoundMode"), "Transparency");
    assert_eq!(select_value(&changed, "noiseCancelingMode"), "Transport");
    assert_eq!(
        select_value(&changed, "transparencyMode"),
        "FullyTransparent"
    );
    assert_eq!(range_value(&changed, "customNoiseCanceling").3, 0);
    assert_eq!(changed.equalizer, initial.equalizer);

    // a3951.custom-noise-canceling.level-ten-reconstruction
    let open = patched_a3951(&[(77, 0), (78, 3), (79, 1)]);
    let initial = snapshot_of(&open.ready).clone();
    assert_eq!(select_value(&initial, "ambientSoundMode"), "NoiseCanceling");
    assert_eq!(select_value(&initial, "noiseCancelingMode"), "Custom");
    assert_eq!(select_value(&initial, "transparencyMode"), "VocalMode");
    assert_eq!(range_value(&initial, "customNoiseCanceling").3, 0);
    let result = write_setting(
        &open.service,
        &open.ready,
        "customNoiseCanceling",
        &i32_json(10),
    );
    let changed = applied_snapshot(result, "fixture custom level ten");
    assert_eq!(
        open.frames.bodies(SOUND_MODE_COMMAND),
        vec![vec![0, 3, 1, 10]]
    );
    assert_eq!(select_value(&changed, "ambientSoundMode"), "NoiseCanceling");
    assert_eq!(select_value(&changed, "noiseCancelingMode"), "Custom");
    assert_eq!(select_value(&changed, "transparencyMode"), "VocalMode");
    assert_eq!(range_value(&changed, "customNoiseCanceling").3, 10);
    assert_eq!(changed.equalizer, initial.equalizer);

    // a3951.custom-noise-canceling.absent-ff
    let open = patched_a3951(&[(77, 0), (78, 3), (79, 1), (80, u8::MAX)]);
    let initial = snapshot_of(&open.ready);
    assert_eq!(select_value(initial, "ambientSoundMode"), "NoiseCanceling");
    assert_eq!(select_value(initial, "noiseCancelingMode"), "Custom");
    assert_eq!(select_value(initial, "transparencyMode"), "VocalMode");
    assert_eq!(catalog_entry(initial, "customNoiseCanceling"), None);
    assert_eq!(
        write_setting(
            &open.service,
            &open.ready,
            "customNoiseCanceling",
            &i32_json(0)
        ),
        ModularWriteResult::Rejected {
            reason: ModularRejection::UnsupportedSetting
        },
        "the 0xFF fixture has no custom level row and refuses before a frame"
    );
    assert!(open.frames.bodies(SOUND_MODE_COMMAND).is_empty());
}

#[test]
fn a3951_submodes_confirm_from_fresh_state_and_preserve_neighbours_and_eq() {
    let open = open_a3951();
    let initial_snapshot = snapshot_of(&open.ready).clone();
    let initial_equalizer = initial_snapshot.equalizer.clone();
    assert_eq!(
        select_options(&initial_snapshot, "noiseCancelingMode"),
        vec!["Transport", "Indoor", "Outdoor", "Custom"],
        "the A3951 registration order, including its own Custom mode"
    );
    assert_eq!(
        select_options(&initial_snapshot, "transparencyMode"),
        vec!["FullyTransparent", "VocalMode"]
    );
    assert_eq!(
        select_value(&initial_snapshot, "noiseCancelingMode"),
        "Transport"
    );
    assert_eq!(
        select_value(&initial_snapshot, "transparencyMode"),
        "VocalMode"
    );
    assert_eq!(
        range_value(&initial_snapshot, "customNoiseCanceling"),
        (0, 10, 1, 0)
    );
    for id in [
        "noiseCancelingMode",
        "transparencyMode",
        "customNoiseCanceling",
    ] {
        let entry = catalog_entry(&initial_snapshot, id).expect("A3951 sub-mode catalog row");
        assert_eq!(entry.category.0.to_string(), "soundModes");
        assert_eq!(entry.kind, super::catalog::ModularSettingKind::Control);
        assert_eq!(
            entry.availability,
            crate::client::ClientSettingAvailability::Available
        );
    }

    let mut view = open.ready.clone();
    let mut expected_bodies: Vec<Vec<u8>> = Vec::new();
    let reads_before = open.frames.with_command(STATE_COMMAND).len();

    let result = write_setting(
        &open.service,
        &view,
        "noiseCancelingMode",
        &string_json("Outdoor"),
    );
    let after_outdoor = applied_snapshot(result, "Outdoor from Normal");
    expected_bodies.extend([vec![0, 0, 1, 0], vec![0, 1, 1, 0], vec![2, 1, 1, 0]]);
    assert_eq!(open.frames.bodies(SOUND_MODE_COMMAND), expected_bodies);
    assert!(
        open.frames.with_command(STATE_COMMAND).len() >= reads_before + 2,
        "an ACK must be followed by a fresh 01 01 read-back"
    );
    assert_eq!(
        select_value(&after_outdoor, "noiseCancelingMode"),
        "Outdoor"
    );
    assert_eq!(select_value(&after_outdoor, "ambientSoundMode"), "Normal");
    assert_eq!(
        select_value(&after_outdoor, "transparencyMode"),
        "VocalMode"
    );
    assert_eq!(range_value(&after_outdoor, "customNoiseCanceling").3, 0);
    assert_eq!(after_outdoor.equalizer, initial_equalizer);
    view = next_view(&open, view.revision);

    let result = write_setting(
        &open.service,
        &view,
        "transparencyMode",
        &string_json("FullyTransparent"),
    );
    let after_transparency = applied_snapshot(result, "FullyTransparent");
    expected_bodies.push(vec![2, 1, 0, 0]);
    assert_eq!(open.frames.bodies(SOUND_MODE_COMMAND), expected_bodies);
    assert_eq!(
        select_value(&after_transparency, "transparencyMode"),
        "FullyTransparent"
    );
    assert_eq!(
        select_value(&after_transparency, "noiseCancelingMode"),
        "Outdoor"
    );
    assert_eq!(
        range_value(&after_transparency, "customNoiseCanceling").3,
        0
    );
    assert_eq!(after_transparency.equalizer, initial_equalizer);
    view = next_view(&open, view.revision);

    let result = write_setting(
        &open.service,
        &view,
        "noiseCancelingMode",
        &string_json("Custom"),
    );
    let after_custom_mode = applied_snapshot(result, "Custom submode");
    expected_bodies.extend([vec![0, 1, 0, 0], vec![0, 3, 0, 0], vec![2, 3, 0, 0]]);
    assert_eq!(open.frames.bodies(SOUND_MODE_COMMAND), expected_bodies);
    assert_eq!(
        select_value(&after_custom_mode, "noiseCancelingMode"),
        "Custom"
    );
    assert_eq!(
        select_value(&after_custom_mode, "ambientSoundMode"),
        "Normal"
    );
    assert_eq!(range_value(&after_custom_mode, "customNoiseCanceling").3, 0);
    assert_eq!(after_custom_mode.equalizer, initial_equalizer);
    view = next_view(&open, view.revision);

    let result = write_setting(&open.service, &view, "customNoiseCanceling", &i32_json(10));
    let after_custom_level = applied_snapshot(result, "custom level ten");
    expected_bodies.push(vec![2, 3, 0, 10]);
    assert_eq!(open.frames.bodies(SOUND_MODE_COMMAND), expected_bodies);
    assert_eq!(
        range_value(&after_custom_level, "customNoiseCanceling").3,
        10
    );
    assert_eq!(
        select_value(&after_custom_level, "noiseCancelingMode"),
        "Custom"
    );
    assert_eq!(
        select_value(&after_custom_level, "transparencyMode"),
        "FullyTransparent"
    );
    assert_eq!(after_custom_level.equalizer, initial_equalizer);
    view = next_view(&open, view.revision);

    let result = write_setting(
        &open.service,
        &view,
        "noiseCancelingMode",
        &string_json("Indoor"),
    );
    let after_indoor = applied_snapshot(result, "Indoor submode");
    expected_bodies.extend([vec![0, 3, 0, 10], vec![0, 2, 0, 10], vec![2, 2, 0, 10]]);
    assert_eq!(open.frames.bodies(SOUND_MODE_COMMAND), expected_bodies);
    assert_eq!(select_value(&after_indoor, "noiseCancelingMode"), "Indoor");
    assert_eq!(range_value(&after_indoor, "customNoiseCanceling").3, 10);
    assert_eq!(after_indoor.equalizer, initial_equalizer);
    view = next_view(&open, view.revision);

    let result = write_setting(
        &open.service,
        &view,
        "noiseCancelingMode",
        &string_json("Transport"),
    );
    let after_transport = applied_snapshot(result, "Transport restore");
    expected_bodies.extend([vec![0, 2, 0, 10], vec![0, 0, 0, 10], vec![2, 0, 0, 10]]);
    assert_eq!(open.frames.bodies(SOUND_MODE_COMMAND), expected_bodies);
    assert_eq!(
        select_value(&after_transport, "noiseCancelingMode"),
        "Transport"
    );
    view = next_view(&open, view.revision);

    let result = write_setting(
        &open.service,
        &view,
        "transparencyMode",
        &string_json("VocalMode"),
    );
    let after_vocal = applied_snapshot(result, "VocalMode restore");
    expected_bodies.push(vec![2, 0, 1, 10]);
    assert_eq!(open.frames.bodies(SOUND_MODE_COMMAND), expected_bodies);
    assert_eq!(select_value(&after_vocal, "transparencyMode"), "VocalMode");
    view = next_view(&open, view.revision);

    let result = write_setting(&open.service, &view, "customNoiseCanceling", &i32_json(0));
    let restored = applied_snapshot(result, "custom level zero restore");
    expected_bodies.push(vec![2, 0, 1, 0]);
    assert_eq!(open.frames.bodies(SOUND_MODE_COMMAND), expected_bodies);
    assert_eq!(range_value(&restored, "customNoiseCanceling").3, 0);
    assert_eq!(
        restored, initial_snapshot,
        "all A3951 sub-mode fields and EQ are restored"
    );
}

#[test]
fn a3951_unknown_and_out_of_range_values_are_rejected_before_a_frame() {
    let open = open_a3951();
    let initial_frames = open.frames.count();
    for (id, value) in [
        ("noiseCancelingMode", string_json("Bogus")),
        ("transparencyMode", string_json("Bogus")),
        ("customNoiseCanceling", i32_json(11)),
    ] {
        assert_eq!(
            write_setting(&open.service, &open.ready, id, &value),
            ModularWriteResult::Rejected {
                reason: ModularRejection::InvalidValue
            },
            "{id}"
        );
    }
    assert_eq!(open.frames.count(), initial_frames);
    assert!(open.frames.bodies(SOUND_MODE_COMMAND).is_empty());
}

#[test]
fn a3951_ack_alone_does_not_confirm_a_contradictory_read_back() {
    let open = open_case_with(
        RewriteProvider {
            inner: VirtualA3951,
            rewrite: Arc::new(|bytes| rewrite_state_body_byte(bytes, 78, 0)),
        },
        parity_target("A3951"),
    );
    let reads_before = open.frames.with_command(STATE_COMMAND).len();
    let result = write_setting(
        &open.service,
        &open.ready,
        "noiseCancelingMode",
        &string_json("Outdoor"),
    );
    assert_eq!(
        result,
        ModularWriteResult::Failed {
            failure: ModularCommandFailure::Unconfirmed
        },
        "the device ACKed, but every fresh state read still reports Transport"
    );
    assert_eq!(
        open.frames.bodies(SOUND_MODE_COMMAND),
        vec![vec![0, 0, 1, 0], vec![0, 1, 1, 0], vec![2, 1, 1, 0]]
    );
    assert!(
        open.frames.with_command(STATE_COMMAND).len() > reads_before + 1,
        "the bridge keeps reading 01 01 after the ACK instead of trusting it"
    );
}

#[test]
fn a3951_absent_custom_marker_is_not_zero_and_survives_neighbour_writes() {
    let open = open_case_with(
        RewriteProvider {
            inner: VirtualA3951,
            rewrite: Arc::new(|bytes| rewrite_state_body_byte(bytes, 80, u8::MAX)),
        },
        parity_target("A3951"),
    );
    let initial = snapshot_of(&open.ready).clone();
    assert_eq!(catalog_entry(&initial, "customNoiseCanceling"), None);
    assert_eq!(select_value(&initial, "noiseCancelingMode"), "Transport");
    assert_eq!(select_value(&initial, "transparencyMode"), "VocalMode");
    assert!(open.frames.bodies(SOUND_MODE_COMMAND).is_empty());
    assert_eq!(
        write_setting(
            &open.service,
            &open.ready,
            "customNoiseCanceling",
            &i32_json(0)
        ),
        ModularWriteResult::Rejected {
            reason: ModularRejection::UnsupportedSetting
        },
        "an absent custom marker is not a readable zero level"
    );
    assert!(open.frames.bodies(SOUND_MODE_COMMAND).is_empty());

    let result = write_setting(
        &open.service,
        &open.ready,
        "transparencyMode",
        &string_json("FullyTransparent"),
    );
    let changed = applied_snapshot(result, "transparent with absent custom");
    assert_eq!(
        open.frames.bodies(SOUND_MODE_COMMAND),
        vec![vec![2, 0, 0, u8::MAX]],
        "unrelated writes echo 0xFF instead of turning it into zero"
    );
    assert_eq!(
        select_value(&changed, "transparencyMode"),
        "FullyTransparent"
    );
    assert_eq!(catalog_entry(&changed, "customNoiseCanceling"), None);
    let view = next_view(&open, open.ready.revision);

    let result = write_setting(
        &open.service,
        &view,
        "noiseCancelingMode",
        &string_json("Indoor"),
    );
    let changed = applied_snapshot(result, "noise mode with absent custom");
    assert_eq!(
        open.frames.bodies(SOUND_MODE_COMMAND),
        vec![
            vec![2, 0, 0, u8::MAX],
            vec![0, 0, 0, u8::MAX],
            vec![0, 2, 0, u8::MAX],
            vec![2, 2, 0, u8::MAX],
        ]
    );
    assert_eq!(select_value(&changed, "noiseCancelingMode"), "Indoor");
    assert_eq!(catalog_entry(&changed, "customNoiseCanceling"), None);
}

#[test]
fn separate_identity_neighbours_do_not_gain_a3951_submodes() {
    for (code, provider) in [
        ("A3909", BoxedProvider(Box::new(VirtualA3909))),
        ("A3926", BoxedProvider(Box::new(VirtualA3926))),
        ("A3930", BoxedProvider(Box::new(VirtualA3930))),
    ] {
        let open = open_case_with(provider, parity_target(code));
        let snapshot = snapshot_of(&open.ready);
        assert_eq!(snapshot.model, code);
        for id in [
            "noiseCancelingMode",
            "transparencyMode",
            "customNoiseCanceling",
        ] {
            assert_eq!(catalog_entry(snapshot, id), None, "{code}/{id}");
        }
        assert_eq!(
            write_setting(
                &open.service,
                &open.ready,
                "noiseCancelingMode",
                &string_json("Outdoor")
            ),
            ModularWriteResult::Rejected {
                reason: ModularRejection::UnsupportedSetting
            },
            "{code}"
        );
        assert!(
            open.frames.bodies(SOUND_MODE_COMMAND).is_empty(),
            "{code} sends no sound-mode frame for an unsupported sub-mode"
        );
    }
}

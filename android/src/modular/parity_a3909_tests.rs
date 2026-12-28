//! A6.1.2 (#467): Liberty 2 Pro (A3909) `batteryLevelLeft` virtual acceptance.
//!
//! The original masked capture (`core/data/a3909-state.bin`) keeps TWS
//! disconnected and carries the left battery absence marker `0xFF` with the
//! right side at raw step `5/5`.  The legacy driver's `DualBattery` module
//! (`lib/src/devices/soundcore/common/modules/dual_battery/setting_handler.rs`)
//! publishes a side only when its raw level is not `255`, formats the level on
//! the registered `dual_battery(5)` scale and reports `raw * 100 / 5` percent.
//! The shared family layout places the two levels and charging bytes at body
//! offsets 2..6 (`core/data/README.md`, `Separate-identity TWS reference`).
//!
//! The variants below are **reconstructions**, not hardware captures: each one
//! starts from that captured 36-byte state body and rewrites only the
//! documented TWS-connected byte and the two DualBattery level bytes with
//! recomputed checksums.  Expected percentages are literal table values
//! independent of the production decoder.  No physical A3909 capture reports a
//! left level; these variants exist because the owner decision of 17.12.2026
//! allows independently derived protocol reconstructions for this model.
//!
//! The tests drive the real `ModularSessionService`/`SessionRunner`/bridge,
//! assert the recovered frames and the no-extra-write boundary, and keep the
//! existing equalizer availability rule tied only to the TWS flag.

use std::sync::Arc;

use openscl4_transport_mock::VirtualA3909;
use openscq30_lib::settings::Setting;

use super::{
    catalog::{ModularCatalogEntry, ModularSettingKind},
    parity_contract::{
        OpenCase, RewriteProvider, SentFrames, catalog_entry, open_case_with, open_recording,
        parity_target, rewrite_state_body_byte, snapshot_of, string_json, wait_for, write_setting,
    },
    types::{ModularConnection, ModularSnapshot, ModularWriteResult},
};
use crate::{client::ClientSettingAvailability, serializable::AvailabilityReason};

/// Wire commands of the separate-identity A3909 session.
const A3909_IDENTITY_READ: [u8; 2] = [0x01, 0x05];
const A3909_STATE_READ: [u8; 2] = [0x01, 0x01];
/// The A3909 equalizer write command (`lib/src/devices/soundcore/a3909.rs`).
const A3909_PRESET_WRITE: [u8; 2] = [0x02, 0x81];

/// Body offsets in the separate-identity state layout: the two-byte TWS status
/// (`host`, `connected`) followed by `DualBattery` (`left level`, `right level`,
/// `left charging`, `right charging`).
const TWS_CONNECTED: usize = 1;
const BATTERY_LEFT: usize = 2;
const BATTERY_RIGHT: usize = 3;
/// Legacy `DualBattery` marks a side whose level is `255` as disconnected/absent.
const LEVEL_ABSENT: u8 = 0xFF;

/// Independent literal table for the registered `dual_battery(5)` scale:
/// raw step `0..=5` maps to `0%, 20%, 40%, 60%, 80%, 100%` (legacy `raw * 100 / 5`).
const PERCENT_TEXT: [&str; 6] = ["0%", "20%", "40%", "60%", "80%", "100%"];
const PERCENT_NUMBER: [i32; 6] = [0, 20, 40, 60, 80, 100];

fn expected_percent(raw: u8) -> Option<(&'static str, i32)> {
    match raw {
        0..=5 => {
            let index = usize::from(raw);
            Some((PERCENT_TEXT[index], PERCENT_NUMBER[index]))
        }
        LEVEL_ABSENT => None,
        other => panic!("the variant table only uses raw levels 0..=5 or 0xFF, got {other}"),
    }
}

/// Opens the captured A3909 virtual transport with only the documented TWS
/// status and DualBattery level bytes reconstructed for one variant.
///
/// The other bytes of the masked capture (firmware identity response, preset
/// id, buttons) stay as captured.  The rewrite is applied to every `01 01`
/// reply, including write read-backs, so read-back confirmation observes the
/// same variant that was requested.
fn open_a3909_variant(left: u8, right: u8, tws_connected: bool) -> OpenCase {
    open_case_with(
        RewriteProvider {
            inner: VirtualA3909,
            rewrite: Arc::new(move |bytes| {
                rewrite_state_body_byte(bytes, TWS_CONNECTED, u8::from(tws_connected));
                rewrite_state_body_byte(bytes, BATTERY_LEFT, left);
                rewrite_state_body_byte(bytes, BATTERY_RIGHT, right);
            }),
        },
        parity_target("A3909"),
    )
}

fn information_setting(entry: &ModularCatalogEntry) -> (&str, &str) {
    match &entry.setting.0 {
        Setting::Information {
            value,
            translated_value,
        } => (value, translated_value),
        other => panic!("expected an information row, got {other:?}"),
    }
}

fn assert_eq_availability(snapshot: &ModularSnapshot, tws_connected: bool) {
    let expected_equalizer = if tws_connected {
        ClientSettingAvailability::Available
    } else {
        ClientSettingAvailability::Unavailable {
            reason: AvailabilityReason::RequiresBothEarbuds,
        }
    };
    for id in [
        "presetEqualizerProfile",
        "customEqualizerProfile",
        "volumeAdjustments",
    ] {
        let entry =
            catalog_entry(snapshot, id).unwrap_or_else(|| panic!("{id} is in the A3909 catalog"));
        assert_eq!(
            entry.availability, expected_equalizer,
            "{id}: the equalizer availability follows the TWS flag, not the battery levels"
        );
    }
}

fn assert_tws_status(snapshot: &ModularSnapshot, connected: bool) {
    let entry = catalog_entry(snapshot, "twsStatus").expect("the A3909 reports its TWS status");
    assert_eq!(ModularSettingKind::Information, entry.kind);
    let (value, translated) = information_setting(entry);
    let expected = if connected {
        "Connected"
    } else {
        "Disconnected"
    };
    assert_eq!(expected, value, "twsStatus value");
    assert_eq!(expected, translated, "twsStatus translated value");
}

/// Asserts both battery levels, the snapshot battery fields and the catalog
/// rows for one reconstructed variant.  The values are literal legacy table
/// expectations, never computed by the production decoder or the mock.
fn assert_battery_variant(
    snapshot: &ModularSnapshot,
    context: &str,
    left: u8,
    right: u8,
    tws_connected: bool,
) {
    assert_eq!(snapshot.model, "A3909", "{context}: model");
    assert_eq!(
        snapshot.battery.device, None,
        "{context}: no single device battery"
    );
    assert_eq!(snapshot.battery.case, None, "{context}: no case battery");
    assert_tws_status(snapshot, tws_connected);

    for (id, raw, observed) in [
        ("batteryLevelLeft", left, snapshot.battery.left),
        ("batteryLevelRight", right, snapshot.battery.right),
    ] {
        let expected = expected_percent(raw);
        assert_eq!(
            expected.map(|(_, number)| number),
            observed,
            "{context}/{id}: snapshot battery percentage for raw {raw:#04x}"
        );
        match (expected, catalog_entry(snapshot, id)) {
            (None, None) => {}
            (Some((text, _)), Some(entry)) => {
                assert_eq!(
                    ModularSettingKind::Information,
                    entry.kind,
                    "{context}/{id}: battery rows are information"
                );
                assert_eq!(
                    ClientSettingAvailability::Available,
                    entry.availability,
                    "{context}/{id}: a reported information row is available"
                );
                let (value, translated) = information_setting(entry);
                assert_eq!(
                    format!("{raw}/5"),
                    value,
                    "{context}/{id}: raw battery fraction on the model's five-step scale"
                );
                assert_eq!(text, translated, "{context}/{id}: translated value");
            }
            (expected, entry) => panic!(
                "{context}/{id}: raw {raw:#04x} expects {expected:?} but catalog has {entry:?}"
            ),
        }
    }

    assert_eq_availability(snapshot, tws_connected);
}

fn recorded_commands(frames: &SentFrames) -> Vec<[u8; 2]> {
    frames
        .0
        .lock()
        .expect("the recorded frames are never poisoned")
        .iter()
        .map(|frame| {
            assert!(frame.len() >= 7, "a complete recorded frame: {frame:02x?}");
            [frame[5], frame[6]]
        })
        .collect()
}

/// The captured state keeps the absent left level and never invents a value.
#[test]
fn a3909_captured_disconnected_capture_keeps_left_level_absent() {
    let open = open_case_with(VirtualA3909, parity_target("A3909"));
    let snapshot = snapshot_of(&open.ready);
    assert_battery_variant(
        snapshot,
        "captured disconnected pair",
        LEVEL_ABSENT,
        5,
        false,
    );
    assert_eq!(
        catalog_entry(snapshot, "batteryLevelLeft"),
        None,
        "the 0xFF left level marker omits the left battery row"
    );
    let right = catalog_entry(snapshot, "batteryLevelRight").expect("the right level is reported");
    assert_eq!(("5/5", "100%"), information_setting(right));
    assert_eq!(
        vec![A3909_IDENTITY_READ, A3909_STATE_READ],
        recorded_commands(&open.frames),
        "reading the captured state sends only the identity and state reads"
    );
    let _ = open.service.close_session();
}

/// Covers the full legacy five-step scale on both sides, including both
/// different values and the swapped pair so side mix-ups fail.
#[test]
fn a3909_battery_scale_covers_every_step_without_swapping_sides() {
    for raw in 0..=5u8 {
        let left = open_a3909_variant(raw, 5 - raw, true);
        let snapshot = snapshot_of(&left.ready);
        assert_battery_variant(
            snapshot,
            &format!("left raw {raw}, right raw {}", 5 - raw),
            raw,
            5 - raw,
            true,
        );
        assert_eq!(
            vec![A3909_IDENTITY_READ, A3909_STATE_READ],
            recorded_commands(&left.frames),
            "raw {raw}: battery reads send no write frame"
        );
        let _ = left.service.close_session();

        let swapped = open_a3909_variant(5 - raw, raw, true);
        assert_battery_variant(
            snapshot_of(&swapped.ready),
            &format!("swapped left raw {}, right raw {raw}", 5 - raw),
            5 - raw,
            raw,
            true,
        );
        let _ = swapped.service.close_session();
    }
}

/// The TWS flag alone neither proves nor erases a battery level: the level
/// marker `0xFF` is the absence signal, and a genuine raw 0 is `0%` while
/// absence is no row at all.
#[test]
fn a3909_tws_flag_does_not_imply_a_level_and_absence_is_never_zero_percent() {
    let cases: &[(&str, bool, u8, u8)] = &[
        (
            "connected flag, both levels absent",
            true,
            LEVEL_ABSENT,
            LEVEL_ABSENT,
        ),
        ("disconnected flag, both levels reported", false, 2, 4),
        (
            "connected flag, left absent and right truly 0%",
            true,
            LEVEL_ABSENT,
            0,
        ),
        (
            "disconnected flag, left truly 0% and right absent",
            false,
            0,
            LEVEL_ABSENT,
        ),
        ("connected flag, only right reported", true, LEVEL_ABSENT, 3),
        ("connected flag, only left reported", true, 2, LEVEL_ABSENT),
        ("disconnected flag, both different levels", false, 4, 1),
    ];
    for &(context, tws_connected, left, right) in cases {
        let open = open_a3909_variant(left, right, tws_connected);
        let snapshot = snapshot_of(&open.ready);
        assert_battery_variant(snapshot, context, left, right, tws_connected);
        for (id, raw) in [("batteryLevelLeft", left), ("batteryLevelRight", right)] {
            if raw == LEVEL_ABSENT {
                assert_eq!(
                    catalog_entry(snapshot, id),
                    None,
                    "{context}/{id}: an absent side has no row, not 0%"
                );
            }
        }
        assert_eq!(
            vec![A3909_IDENTITY_READ, A3909_STATE_READ],
            recorded_commands(&open.frames),
            "{context}: presenting battery rows never sends a write frame"
        );
        let _ = open.service.close_session();
    }
}

enum MissingSide {
    Right,
    Left,
}

/// Within one open session: both levels reported, then one side goes absent
/// after the device reports `0xFF`, then both return with different values.
/// The only device writes are the explicit preset writes that request a fresh
/// read-back; the battery rows themselves send no frames, never keep the stale
/// value, never become `0%` and never swap sides.
#[test]
fn a3909_battery_transitions_both_one_both_within_one_session_leave_no_stale_value() {
    for missing in [MissingSide::Right, MissingSide::Left] {
        let direction = match missing {
            MissingSide::Right => "right-only",
            MissingSide::Left => "left-only",
        };
        let frames = SentFrames::default();
        let rewrite_frames = frames.clone();
        let stage_direction = matches!(missing, MissingSide::Right);
        let provider = RewriteProvider {
            inner: VirtualA3909,
            rewrite: Arc::new(move |bytes: &mut [u8]| {
                let writes = rewrite_frames.with_command(A3909_PRESET_WRITE).len();
                let (left, right) = match (writes, stage_direction) {
                    (0, _) => (1u8, 4u8),
                    (1, true) => (LEVEL_ABSENT, 2u8),
                    (1, false) => (3u8, LEVEL_ABSENT),
                    _ => (5u8, 2u8),
                };
                rewrite_state_body_byte(bytes, TWS_CONNECTED, 1);
                rewrite_state_body_byte(bytes, BATTERY_LEFT, left);
                rewrite_state_body_byte(bytes, BATTERY_RIGHT, right);
            }),
        };
        let open = open_recording(provider, parity_target("A3909"), frames);
        let first = open.ready.clone();
        assert_battery_variant(
            snapshot_of(&first),
            &format!("{direction}: initial pair"),
            1,
            4,
            true,
        );

        let first_write = write_setting(
            &open.service,
            &first,
            "presetEqualizerProfile",
            &string_json("SoundcoreSignature"),
        );
        let middle_snapshot = match first_write {
            ModularWriteResult::Applied { snapshot } => snapshot,
            other => panic!("{direction}: the first preset write is confirmed: {other:?}"),
        };
        let middle_expected = match missing {
            MissingSide::Right => (LEVEL_ABSENT, 2u8),
            MissingSide::Left => (3u8, LEVEL_ABSENT),
        };
        assert_battery_variant(
            &middle_snapshot,
            &format!("{direction}: one side absent after first read-back"),
            middle_expected.0,
            middle_expected.1,
            true,
        );
        let middle_view = wait_for(&open.service, |view| {
            view.revision > first.revision
                && matches!(view.connection, ModularConnection::Ready { .. })
        });
        assert_battery_variant(
            snapshot_of(&middle_view),
            &format!("{direction}: published middle session view"),
            middle_expected.0,
            middle_expected.1,
            true,
        );
        assert_eq!(
            1,
            open.frames.with_command(A3909_PRESET_WRITE).len(),
            "{direction}: one explicit preset write so far"
        );
        assert_eq!(
            vec![
                A3909_IDENTITY_READ,
                A3909_STATE_READ,
                A3909_STATE_READ,
                A3909_PRESET_WRITE,
                A3909_STATE_READ
            ],
            recorded_commands(&open.frames),
            "{direction}: the transition uses only reads plus the explicit preset write"
        );

        let second_write = write_setting(
            &open.service,
            &middle_view,
            "presetEqualizerProfile",
            &string_json("Acoustic"),
        );
        let final_snapshot = match second_write {
            ModularWriteResult::Applied { snapshot } => snapshot,
            other => panic!("{direction}: the second preset write is confirmed: {other:?}"),
        };
        assert_battery_variant(
            &final_snapshot,
            &format!("{direction}: both sides return with new values"),
            5,
            2,
            true,
        );
        let final_view = wait_for(&open.service, |view| {
            view.revision > middle_view.revision
                && matches!(view.connection, ModularConnection::Ready { .. })
        });
        assert_battery_variant(
            snapshot_of(&final_view),
            &format!("{direction}: published final session view"),
            5,
            2,
            true,
        );
        assert_eq!(
            2,
            open.frames.with_command(A3909_PRESET_WRITE).len(),
            "{direction}: exactly two explicit preset writes in the whole session"
        );
        assert_eq!(
            vec![
                A3909_IDENTITY_READ,
                A3909_STATE_READ,
                A3909_STATE_READ,
                A3909_PRESET_WRITE,
                A3909_STATE_READ,
                A3909_STATE_READ,
                A3909_PRESET_WRITE,
                A3909_STATE_READ,
            ],
            recorded_commands(&open.frames),
            "{direction}: the session sends no battery or other write command"
        );
        let _ = open.service.close_session();
    }
}

/// Changing battery presence and levels leaves every non-battery row
/// (including the three equalizer availability decisions) exactly as the
/// captured state reports them for the same TWS flag.
#[test]
fn a3909_battery_variants_do_not_change_equalizer_availability_or_other_rows() {
    let baseline = open_case_with(VirtualA3909, parity_target("A3909"));
    let baseline_snapshot = snapshot_of(&baseline.ready);
    let equalizer_ids = [
        "presetEqualizerProfile",
        "customEqualizerProfile",
        "volumeAdjustments",
    ];
    for (variant, tws_connected, left, right) in [
        ("disconnected both present", false, 3u8, 2u8),
        (
            "disconnected both absent",
            false,
            LEVEL_ABSENT,
            LEVEL_ABSENT,
        ),
        ("connected 20/80", true, 1u8, 4u8),
        ("connected right only", true, LEVEL_ABSENT, 2u8),
    ] {
        let open = open_a3909_variant(left, right, tws_connected);
        let snapshot = snapshot_of(&open.ready);
        assert_battery_variant(snapshot, variant, left, right, tws_connected);
        let baseline_ids: std::collections::BTreeSet<String> = baseline_snapshot
            .catalog
            .iter()
            .map(|entry| entry.setting_id.0.to_string())
            .filter(|id| id != "batteryLevelLeft" && id != "batteryLevelRight")
            .collect();
        let variant_ids: std::collections::BTreeSet<String> = snapshot
            .catalog
            .iter()
            .map(|entry| entry.setting_id.0.to_string())
            .filter(|id| id != "batteryLevelLeft" && id != "batteryLevelRight")
            .collect();
        assert_eq!(
            baseline_ids, variant_ids,
            "{variant}: battery variants add or remove no non-battery row"
        );
        let expected_equalizer = if tws_connected {
            ClientSettingAvailability::Available
        } else {
            ClientSettingAvailability::Unavailable {
                reason: AvailabilityReason::RequiresBothEarbuds,
            }
        };
        for entry in &snapshot.catalog {
            let id = entry.setting_id.0.to_string();
            if id == "batteryLevelLeft" || id == "batteryLevelRight" {
                continue;
            }
            let baseline_entry = catalog_entry(baseline_snapshot, &id)
                .unwrap_or_else(|| panic!("{variant}/{id}: baseline row exists"));
            if equalizer_ids.contains(&id.as_str()) {
                assert_eq!(
                    entry.setting, baseline_entry.setting,
                    "{variant}/{id}: equalizer value is unchanged"
                );
                assert_eq!(
                    entry.availability, expected_equalizer,
                    "{variant}/{id}: equalizer availability follows only the TWS flag"
                );
            } else if id == "twsStatus" {
                assert_tws_status(snapshot, tws_connected);
            } else {
                assert_eq!(
                    entry, baseline_entry,
                    "{variant}/{id}: non-battery row is unchanged by the battery variant"
                );
            }
        }
        assert_eq!(
            vec![A3909_IDENTITY_READ, A3909_STATE_READ],
            recorded_commands(&open.frames),
            "{variant}: battery variants need no device writes"
        );
        let _ = open.service.close_session();
    }
    let _ = baseline.service.close_session();
}

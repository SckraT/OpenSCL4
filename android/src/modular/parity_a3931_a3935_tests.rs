//! A6.1.3 (#468) virtual-acceptance tests for the A3931/A3935 six-gesture rows.
//!
//! The oracle lives outside the code under test:
//! - `core/data/a3931-a3935-state-reference.json` holds the legacy faker
//!   `01 01` response with every button disabled (the original capture layout),
//!   the synthetic `01 05` identities and the golden outbound frames.
//! - `docs/model-parity-android-legacy-demo.json` lists the legacy Android demo
//!   catalog ids.
//! - `docs/model-parity-1.2.json` is the legacy capability registry.
//!
//! Enabled and mixed-button states are explicit reconstructions: the reference
//! body with the documented enabled flag and action bytes replaced. The expected
//! outbound bytes are literal protocol facts built by the test's own frame
//! encoder and checked against the committed reference fixture. Nothing here
//! treats a responder under test or a legacy default as proof of a real state.
//!
//! Every scenario runs through the real `ModularSessionService` over a virtual
//! transport (`SessionRunner`/`SessionHandle` -> Rust bridge), which is the same
//! path the generated Kotlin bindings call. The JVM/app tests added for this
//! family drive the generated bindings and the Compose/notification/widget
//! projections separately.

use std::collections::{BTreeMap, BTreeSet};

use async_trait::async_trait;
use bytes::Bytes;
use openscl4_models::{Button, Gesture};
use openscl4_protocol::{Direction, FrameDecoder};
use openscl4_transport::{
    ConnectTarget, LinkRx, LinkTx, TransportError, TransportLink, TransportProvider,
};
use openscq30_lib::settings::Setting;
use tokio::sync::mpsc;

use super::{
    catalog::ModularCatalogEntry,
    parity_contract::{
        OpenCase, SnapshotVariant, assert_catalog_absence, catalog_entry, open_case_with,
        parity_target, snapshot_of, string_json, wait_for, write_setting,
    },
    types::{
        ModularCommandFailure, ModularConnection, ModularRejection, ModularSnapshot,
        ModularWriteResult,
    },
};

/// The separately-requested identity response carried in the committed reference.
const STATE_COMMAND: [u8; 2] = [0x01, 0x01];
const IDENTITY_COMMAND: [u8; 2] = [0x01, 0x05];
/// The legacy per-button action command (`04 81`) and number of sequence frames.
const BUTTON_ACTION_COMMAND: [u8; 2] = [0x04, 0x81];
/// The legacy enabled-flag command (`04 83`) that follows enabling a disabled button.
const BUTTON_ENABLED_COMMAND: [u8; 2] = [0x04, 0x83];
/// The reference body length and key layout offsets from the committed fixture.
const STATE_LENGTH: usize = 44;
const BUTTON_BLOCK_START: usize = 24;
const BUTTON_ENTRY_COUNT: usize = 6;
const TWS_CONNECTED_OFFSET: usize = 1;
const LEFT_BATTERY_OFFSET: usize = 2;

/// The legacy action names the shared catalog publishes for the family's
/// `COMMON_BUTTON_ACTIONS` table (`[0, 1, 2, 3, 4, 5, 6]`).
const GESTURE_OPTIONS: [&str; 7] = [
    "VolumeUp",
    "VolumeDown",
    "PreviousSong",
    "NextSong",
    "AmbientSoundMode",
    "VoiceAssistant",
    "PlayPause",
];

/// One of the six family gesture entries, with the documented state offsets,
/// wire address, and the literals of the enabled reconstruction.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct GestureCase {
    id: &'static str,
    button: Button,
    gesture: Gesture,
    /// Legacy `04 81`/`04 83` side byte: 0 left, 1 right.
    side: u8,
    /// Legacy `04 81`/`04 83` button id byte.
    button_id: u8,
    enabled_offset: usize,
    action_offset: usize,
    /// The first four entries carry the packed connected/disconnected halves.
    packed: bool,
    /// The action byte in the enabled reconstruction.
    reconstructed_action: u8,
    /// The displayed action of the enabled reconstruction on a connected pair.
    initial_value: &'static str,
    /// The requested action used by write/restore tests (`PlayPause`, id 6).
    requested_value: &'static str,
    /// The action byte after writing `PlayPause` into the connected half.
    requested_action: u8,
    /// The `04 81` body that writes `PlayPause` to this entry.
    requested_body: [u8; 3],
}

const GESTURES: [GestureCase; 6] = [
    GestureCase {
        id: "leftDoublePress",
        button: Button::Left,
        gesture: Gesture::Double,
        side: 0,
        button_id: 0,
        enabled_offset: 24,
        action_offset: 25,
        packed: true,
        reconstructed_action: 0x21,
        initial_value: "VolumeDown",
        requested_value: "PlayPause",
        requested_action: 0x26,
        requested_body: [0, 0, 0x26],
    },
    GestureCase {
        id: "leftLongPress",
        button: Button::Left,
        gesture: Gesture::Long,
        side: 0,
        button_id: 1,
        enabled_offset: 26,
        action_offset: 27,
        packed: true,
        reconstructed_action: 0x32,
        initial_value: "PreviousSong",
        requested_value: "PlayPause",
        requested_action: 0x36,
        requested_body: [0, 1, 0x36],
    },
    GestureCase {
        id: "rightDoublePress",
        button: Button::Right,
        gesture: Gesture::Double,
        side: 1,
        button_id: 0,
        enabled_offset: 28,
        action_offset: 29,
        packed: true,
        reconstructed_action: 0x43,
        initial_value: "NextSong",
        requested_value: "PlayPause",
        requested_action: 0x46,
        requested_body: [1, 0, 0x46],
    },
    GestureCase {
        id: "rightLongPress",
        button: Button::Right,
        gesture: Gesture::Long,
        side: 1,
        button_id: 1,
        enabled_offset: 30,
        action_offset: 31,
        packed: true,
        reconstructed_action: 0x54,
        initial_value: "AmbientSoundMode",
        requested_value: "PlayPause",
        requested_action: 0x56,
        requested_body: [1, 1, 0x56],
    },
    GestureCase {
        id: "leftSinglePress",
        button: Button::Left,
        gesture: Gesture::Single,
        side: 0,
        button_id: 2,
        enabled_offset: 32,
        action_offset: 33,
        packed: false,
        reconstructed_action: 0x05,
        initial_value: "VoiceAssistant",
        requested_value: "PlayPause",
        requested_action: 0x06,
        requested_body: [0, 2, 0x06],
    },
    GestureCase {
        id: "rightSinglePress",
        button: Button::Right,
        gesture: Gesture::Single,
        side: 1,
        button_id: 2,
        enabled_offset: 34,
        action_offset: 35,
        packed: false,
        reconstructed_action: 0x02,
        initial_value: "PreviousSong",
        requested_value: "PlayPause",
        requested_action: 0x06,
        requested_body: [1, 2, 0x06],
    },
];

const GESTURE_IDS: [&str; 6] = [
    "leftDoublePress",
    "leftLongPress",
    "rightDoublePress",
    "rightLongPress",
    "leftSinglePress",
    "rightSinglePress",
];

const MODEL_CODES: [&str; 2] = ["A3931", "A3935"];

fn reference_json() -> serde_json::Value {
    let text = std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../core/data/a3931-a3935-state-reference.json"
    ))
    .expect("the committed A3931/A3935 reference fixture is readable");
    serde_json::from_str(&text).expect("the A3931/A3935 reference fixture is valid JSON")
}

fn hex(text: &str) -> Vec<u8> {
    text.split_whitespace()
        .map(|byte| u8::from_str_radix(byte, 16).expect("a hex byte"))
        .collect()
}

/// Independent frame writer for the documented Soundcore wire format.
fn wire_frame(prefix: [u8; 5], command: [u8; 2], body: &[u8]) -> Vec<u8> {
    let length = 9 + body.len() + 1;
    let mut frame = Vec::with_capacity(length);
    frame.extend_from_slice(&prefix);
    frame.extend_from_slice(&command);
    frame.extend_from_slice(&(u16::try_from(length).expect("frame length fits u16")).to_le_bytes());
    frame.extend_from_slice(body);
    let checksum = frame.iter().fold(0u8, |sum, byte| sum.wrapping_add(*byte));
    frame.push(checksum);
    frame
}

fn inbound_frame(command: [u8; 2], body: &[u8]) -> Vec<u8> {
    wire_frame([0x09, 0xFF, 0x00, 0x00, 0x01], command, body)
}

fn outbound_frame(command: [u8; 2], body: &[u8]) -> Vec<u8> {
    wire_frame([0x08, 0xEE, 0x00, 0x00, 0x00], command, body)
}

fn identity_frame(code: &str) -> Vec<u8> {
    let reference = reference_json();
    hex(reference["inbound"]["identities"][code]
        .as_str()
        .expect("the reference carries both public identities"))
}

fn reference_state_body() -> Vec<u8> {
    let reference = reference_json();
    let body = hex(reference["inbound"]["state"]
        .as_str()
        .expect("the reference carries its state frame"));
    // Strip the test-built inbound frame of the committed reference frame so
    // the reference body and the frame writer are anchored to one another.
    let body = body[9..body.len() - 1].to_vec();
    assert_eq!(body.len(), STATE_LENGTH);
    body
}

/// Builds a reconstructed state from the reference body and explicit flags and
/// per-entry action bytes in the family press order.
fn reconstructed_body(enabled_flags: [u8; BUTTON_ENTRY_COUNT]) -> Vec<u8> {
    let mut body = reference_state_body();
    for (index, (case, enabled)) in GESTURES.iter().zip(enabled_flags).enumerate() {
        let base = BUTTON_BLOCK_START + 2 * index;
        assert_eq!(case.enabled_offset, base, "{}", case.id);
        assert_eq!(case.action_offset, base + 1, "{}", case.id);
        body[case.enabled_offset] = enabled;
        body[case.action_offset] = case.reconstructed_action;
    }
    body
}

fn enabled_body() -> Vec<u8> {
    reconstructed_body([1, 1, 1, 1, 1, 1])
}

fn mixed_body() -> Vec<u8> {
    // Left double, right double and left single stay enabled; each disabled
    // gesture remains hidden regardless of its action byte.
    reconstructed_body([1, 0, 1, 0, 1, 0])
}

fn body_with_gesture_byte(body: &[u8], offset: usize, value: u8) -> Vec<u8> {
    let mut changed = body.to_vec();
    changed[offset] = value;
    changed
}

/// Builds the state written by a button action for one gesture at `offset`.
fn body_with_action(body: &[u8], case: GestureCase, action: u8) -> Vec<u8> {
    body_with_gesture_byte(body, case.action_offset, action)
}

/// A virtual device whose replies are fixed inbound frames captured or derived
/// from the committed reference. It never builds a state reply from the request
/// it receives; only the selected acknowledgement is chosen by command.
#[derive(Clone)]
struct ScriptedDevice {
    identity: Vec<u8>,
    states: Vec<Vec<u8>>,
    acknowledgements: Vec<([u8; 2], usize)>,
}

impl ScriptedDevice {
    fn new(code: &str, bodies: impl IntoIterator<Item = Vec<u8>>) -> Self {
        let states: Vec<Vec<u8>> = bodies
            .into_iter()
            .map(|body| inbound_frame(STATE_COMMAND, &body))
            .collect();
        assert!(!states.is_empty(), "a scripted device needs a state");
        Self {
            identity: identity_frame(code),
            states,
            acknowledgements: Vec::new(),
        }
    }

    fn reference(code: &str) -> Self {
        Self::new(code, [reference_state_body()])
    }

    fn acknowledge(mut self, command: [u8; 2]) -> Self {
        self.acknowledgements.push((command, usize::MAX));
        self
    }
}

#[async_trait]
impl TransportProvider for ScriptedDevice {
    async fn connect(
        &self,
        _target: &ConnectTarget,
    ) -> Result<Box<dyn TransportLink>, TransportError> {
        let (replies, incoming) = mpsc::unbounded_channel();
        Ok(Box::new(ScriptedLink {
            tx: ScriptedTx {
                decoder: FrameDecoder::default(),
                replies,
                state_index: 0,
                identity: self.identity.clone(),
                states: self.states.clone(),
                acknowledgements: self.acknowledgements.clone(),
            },
            rx: ScriptedRx(incoming),
        }))
    }
}

struct ScriptedLink {
    tx: ScriptedTx,
    rx: ScriptedRx,
}

impl TransportLink for ScriptedLink {
    fn split(self: Box<Self>) -> (Box<dyn LinkTx>, Box<dyn LinkRx>) {
        (Box::new(self.tx), Box::new(self.rx))
    }
}

struct ScriptedTx {
    decoder: FrameDecoder,
    replies: mpsc::UnboundedSender<Bytes>,
    state_index: usize,
    identity: Vec<u8>,
    states: Vec<Vec<u8>>,
    acknowledgements: Vec<([u8; 2], usize)>,
}

#[async_trait]
impl LinkTx for ScriptedTx {
    async fn send(&mut self, request: Bytes) -> Result<(), TransportError> {
        self.decoder.push(&request);
        while let Some(frame) = self.decoder.next_frame().map_err(|_| TransportError::Io)? {
            if frame.direction != Direction::Outbound {
                continue;
            }
            let Some(reply) = self.reply(&frame) else {
                continue;
            };
            self.replies
                .send(Bytes::from(reply))
                .map_err(|_| TransportError::Closed)?;
        }
        Ok(())
    }

    async fn close(&mut self) {}
}

impl ScriptedTx {
    fn reply(&mut self, frame: &openscl4_protocol::Frame) -> Option<Vec<u8>> {
        if frame.command == IDENTITY_COMMAND && frame.body.is_empty() {
            return Some(self.identity.clone());
        }
        if frame.command == STATE_COMMAND && frame.body.is_empty() {
            let reply = self
                .states
                .get(self.state_index)
                .or_else(|| self.states.last())?
                .clone();
            self.state_index = (self.state_index + 1).min(self.states.len());
            return Some(reply);
        }
        let (_, remaining) = self
            .acknowledgements
            .iter_mut()
            .find(|(command, _)| *command == frame.command)?;
        if *remaining == 0 {
            return None;
        }
        if *remaining != usize::MAX {
            *remaining -= 1;
        }
        Some(inbound_frame(frame.command, &[]))
    }
}

struct ScriptedRx(mpsc::UnboundedReceiver<Bytes>);

#[async_trait]
impl LinkRx for ScriptedRx {
    async fn recv(&mut self) -> Result<Bytes, TransportError> {
        self.0.recv().await.ok_or(TransportError::Closed)
    }
}

fn open_scripted(code: &str, device: ScriptedDevice) -> OpenCase {
    open_case_with(device, parity_target(code))
}

fn legacy_demo_ids(code: &str) -> BTreeSet<String> {
    let text = std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../docs/model-parity-android-legacy-demo.json"
    ))
    .expect("the committed legacy demo snapshot is readable");
    let json: serde_json::Value =
        serde_json::from_str(&text).expect("the legacy demo snapshot is valid JSON");
    json["models"][code]["settings"]
        .as_array()
        .unwrap_or_else(|| panic!("{code}: the legacy demo settings are an array"))
        .iter()
        .map(|setting| {
            setting["id"]
                .as_str()
                .expect("a reference setting id")
                .to_owned()
        })
        .collect()
}

fn optional_select_entry<'a>(snapshot: &'a ModularSnapshot, id: &str) -> &'a ModularCatalogEntry {
    let entry = catalog_entry(snapshot, id).unwrap_or_else(|| panic!("{id} is in the catalog"));
    assert!(
        matches!(entry.setting.0, Setting::OptionalSelect { .. }),
        "{id} is an optional select, got {:?}",
        entry.setting.0
    );
    entry
}

fn gesture_selected(snapshot: &ModularSnapshot, id: &str) -> Option<String> {
    let Setting::OptionalSelect { value, .. } = &optional_select_entry(snapshot, id).setting.0
    else {
        unreachable!("the helper asserted the optional select variant");
    };
    value.as_deref().map(str::to_owned)
}

fn gesture_options(snapshot: &ModularSnapshot, id: &str) -> Vec<String> {
    let Setting::OptionalSelect { setting, .. } = &optional_select_entry(snapshot, id).setting.0
    else {
        unreachable!("the helper asserted the optional select variant");
    };
    setting
        .options
        .iter()
        .map(|option| option.to_string())
        .collect()
}

fn info_value(snapshot: &ModularSnapshot, id: &str) -> Option<String> {
    match catalog_entry(snapshot, id).map(|entry| &entry.setting.0) {
        Some(Setting::Information { value, .. }) => Some(value.to_string()),
        _ => None,
    }
}

fn gesture_values(snapshot: &ModularSnapshot) -> BTreeMap<&'static str, Option<String>> {
    GESTURES
        .iter()
        .filter_map(|case| {
            catalog_entry(snapshot, case.id).map(|_| (case.id, gesture_selected(snapshot, case.id)))
        })
        .collect()
}

fn assert_options_are_the_family_table(snapshot: &ModularSnapshot, id: &str) {
    assert_eq!(
        gesture_options(snapshot, id),
        GESTURE_OPTIONS,
        "{id}: the enabled control offers exactly the legacy COMMON_ACTIONS table"
    );
}

fn assert_neighbours_are_unchanged(
    before: &ModularSnapshot,
    after: &ModularSnapshot,
    context: &str,
) {
    // The equalizer rows are not compared here: the disconnected TWS state in
    // the TWS-change scenario legitimately hides the both-earbuds equalizer
    // rows. Their preservation is asserted in the connected scenarios.
    for id in [
        "ambientSoundMode",
        "noiseCancelingMode",
        "transparencyMode",
        "autoPowerOff",
        "touchTone",
        "resetButtonsToDefault",
    ] {
        assert_eq!(
            catalog_entry(before, id).map(|entry| entry.setting.0.clone()),
            catalog_entry(after, id).map(|entry| entry.setting.0.clone()),
            "{context}: neighbouring {id} must keep its confirmed value"
        );
    }
}

fn assert_selected(snapshot: &ModularSnapshot, expected: &BTreeMap<&'static str, Option<String>>) {
    for (id, value) in expected {
        assert_eq!(
            &gesture_selected(snapshot, id),
            value,
            "{id}: the fresh snapshot reports the confirmed selection"
        );
    }
}

fn expect_applied(result: ModularWriteResult, context: &str) -> ModularSnapshot {
    match result {
        ModularWriteResult::Applied { snapshot } => snapshot,
        other => panic!("{context}: expected a read-back confirmed Applied, got {other:?}"),
    }
}

/// The committed reference fixture and the independent wire writers agree.
#[test]
fn a3931_a3935_reference_wire_oracle_matches_the_committed_fixture() {
    let reference = reference_json();
    let state_frame = hex(reference["inbound"]["state"]
        .as_str()
        .expect("the reference state frame"));
    let state_body = reference_state_body();
    assert_eq!(state_frame, inbound_frame(STATE_COMMAND, &state_body));
    assert_eq!(reference["stateLength"].as_u64(), Some(STATE_LENGTH as u64));
    assert_eq!(
        reference["stateBodyOffsets"]["buttonConfiguration"].as_u64(),
        Some(BUTTON_BLOCK_START as u64)
    );
    assert_eq!(
        reference["inbound"]["acknowledgements"]["buttonAction"]
            .as_str()
            .map(hex),
        Some(inbound_frame(BUTTON_ACTION_COMMAND, &[]))
    );
    assert_eq!(
        reference["outbound"]["writeButtonLeftDoubleAction4"]
            .as_str()
            .map(hex),
        Some(outbound_frame(BUTTON_ACTION_COMMAND, &[0, 0, 4]))
    );
    for code in MODEL_CODES {
        let identity = identity_frame(code);
        let body = &identity[9..identity.len() - 1];
        assert_eq!(identity, inbound_frame(IDENTITY_COMMAND, body));
        assert_eq!(body.len(), 26);
    }
    // The reference state has every button flag off and every action zero.
    for case in GESTURES {
        assert_eq!(state_body[case.enabled_offset], 0, "{}", case.id);
        assert_eq!(state_body[case.action_offset], 0, "{}", case.id);
    }
}

/// The original disabled-button snapshot hides all six gestures and refuses
/// writes to them before a frame, while keeping the other controls.
#[test]
fn a3931_a3935_reference_disabled_snapshot_hides_every_gesture_before_a_frame() {
    for code in MODEL_CODES {
        let open = open_scripted(code, ScriptedDevice::reference(code));
        let ready = &open.ready;
        let snapshot = snapshot_of(ready);
        assert_eq!(snapshot.model, code);
        let reference_ids = legacy_demo_ids(code);
        let mut expected_absent = BTreeSet::from(["serialNumber".to_owned()]);
        expected_absent.extend(GESTURE_IDS.iter().map(|id| (*id).to_owned()));
        let variant = SnapshotVariant::new(
            code,
            "reference-disabled-buttons-v1",
            expected_absent.iter().cloned(),
        );
        let actual_ids: BTreeSet<String> = snapshot
            .catalog
            .iter()
            .map(|entry| entry.setting_id.0.to_string())
            .collect();
        assert_catalog_absence(&variant, &reference_ids, &actual_ids);

        assert_eq!(
            info_value(snapshot, "twsStatus").as_deref(),
            Some("Connected")
        );
        assert_eq!(info_value(snapshot, "hostDevice").as_deref(), Some("Left"));
        for id in [
            "ambientSoundMode",
            "noiseCancelingMode",
            "transparencyMode",
            "presetEqualizerProfile",
            "volumeAdjustments",
            "autoPowerOff",
            "touchTone",
            "resetButtonsToDefault",
        ] {
            assert!(
                catalog_entry(snapshot, id).is_some(),
                "{code}: the disabled buttons leave {id} in the catalog"
            );
        }
        assert_eq!(
            open.frames.count(),
            2,
            "{code}: identity and one state read"
        );
        for case in GESTURES {
            assert!(
                catalog_entry(snapshot, case.id).is_none(),
                "{code}/{}: a disabled button is hidden and cannot be invented in the UI",
                case.id
            );
            let before = open.frames.count();
            assert_eq!(
                write_setting(
                    &open.service,
                    ready,
                    case.id,
                    &string_json(case.requested_value),
                ),
                ModularWriteResult::Rejected {
                    reason: ModularRejection::UnsupportedSetting,
                },
                "{code}/{}: a hidden gesture is not a catalog setting",
                case.id
            );
            assert_eq!(
                open.frames.count(),
                before,
                "{code}/{}: the refusal sends no frame",
                case.id
            );
        }
        let _ = open.service.close_session();
    }
}

/// Every gesture of the enabled reconstruction is visible with the seven
/// legacy actions; writing it confirms from fresh state, keeps the other
/// gestures/controls, refuses a supported-scope disable before a frame and
/// restores the original selection.
#[test]
fn a3931_a3935_enabled_reconstruction_confirms_writes_refuses_disable_and_restores() {
    let initial = enabled_body();
    for code in MODEL_CODES {
        for case in GESTURES {
            let applied = body_with_action(&initial, case, case.requested_action);
            let device = ScriptedDevice::new(
                code,
                [
                    initial.clone(),
                    initial.clone(),
                    applied.clone(),
                    applied.clone(),
                    initial.clone(),
                ],
            )
            .acknowledge(BUTTON_ACTION_COMMAND);
            let open = open_scripted(code, device);
            let ready = open.ready.clone();
            let snapshot = snapshot_of(&ready).clone();

            for other in GESTURES {
                assert!(
                    catalog_entry(&snapshot, other.id).is_some(),
                    "{code}/{}: every reconstructed enabled gesture is visible",
                    other.id
                );
                assert_options_are_the_family_table(&snapshot, other.id);
            }
            assert_eq!(
                gesture_selected(&snapshot, case.id).as_deref(),
                Some(case.initial_value),
                "{code}/{}: connected pair reads the low half on packed entries",
                case.id
            );
            for other in GESTURES {
                assert_eq!(
                    gesture_selected(&snapshot, other.id).as_deref(),
                    Some(other.initial_value),
                    "{code}/{}: initial value",
                    other.id
                );
            }
            let before = gesture_values(&snapshot);

            // A disable request is outside the A3931/A3935 registration
            // (`ButtonDisableMode::NotDisablable`): typed refusal, no frame.
            let frame_count = open.frames.count();
            assert_eq!(
                write_setting(
                    &open.service,
                    &ready,
                    case.id,
                    "{\"type\":\"optionalString\",\"value\":null}",
                ),
                ModularWriteResult::Rejected {
                    reason: ModularRejection::UnavailableSetting,
                },
                "{code}/{}: disabling through the setting is not admitted",
                case.id
            );
            assert_eq!(
                open.frames.count(),
                frame_count,
                "{code}/{}: the refused disable sends no frame",
                case.id
            );
            assert_eq!(gesture_values(snapshot_of(&ready)), before);
            // A requested action outside the seven reported options is a
            // typed value refusal before any frame as well.
            assert_eq!(
                write_setting(
                    &open.service,
                    &ready,
                    case.id,
                    &string_json("NotAFamilyAction"),
                ),
                ModularWriteResult::Rejected {
                    reason: ModularRejection::InvalidValue,
                },
                "{code}/{}: an unknown requested action is refused before a frame",
                case.id
            );
            assert_eq!(
                open.frames.count(),
                frame_count,
                "{code}/{}: the unknown requested action sends no frame",
                case.id
            );

            let written = expect_applied(
                write_setting(
                    &open.service,
                    &ready,
                    case.id,
                    &string_json(case.requested_value),
                ),
                &format!("{code}/{} write", case.id),
            );
            assert_eq!(
                gesture_selected(&written, case.id).as_deref(),
                Some(case.requested_value)
            );
            let mut after_write = before.clone();
            after_write.insert(case.id, Some(case.requested_value.to_owned()));
            assert_selected(&written, &after_write);
            assert_neighbours_are_unchanged(&snapshot, &written, &format!("{code}/{}", case.id));
            assert_eq!(
                open.frames.with_command(BUTTON_ACTION_COMMAND),
                vec![outbound_frame(BUTTON_ACTION_COMMAND, &case.requested_body)],
                "{code}/{}: one action frame carries the literal packed body",
                case.id
            );
            assert!(
                open.frames.with_command(BUTTON_ENABLED_COMMAND).is_empty(),
                "{code}/{}: an already-enabled button needs no 04 83 frame",
                case.id
            );

            let fresh = wait_for(&open.service, |view| {
                view.revision > ready.revision
                    && matches!(view.connection, ModularConnection::Ready { .. })
            });
            assert_eq!(
                gesture_selected(snapshot_of(&fresh), case.id).as_deref(),
                Some(case.requested_value),
                "{code}/{}: the published fresh revision confirms the selection",
                case.id
            );
            assert_selected(snapshot_of(&fresh), &after_write);

            let restored = expect_applied(
                write_setting(
                    &open.service,
                    &fresh,
                    case.id,
                    &string_json(case.initial_value),
                ),
                &format!("{code}/{} restore", case.id),
            );
            assert_selected(&restored, &before);
            assert_neighbours_are_unchanged(
                &snapshot,
                &restored,
                &format!("{code}/{} restore", case.id),
            );
            assert_eq!(
                open.frames.bodies(BUTTON_ACTION_COMMAND),
                vec![
                    case.requested_body.to_vec(),
                    [case.side, case.button_id, case.reconstructed_action].to_vec(),
                ],
                "{code}/{}: write then restore carries both literal bodies",
                case.id
            );
            let _ = open.service.close_session();
        }
    }
}

/// The mixed reconstruction presents only its enabled gestures; the hidden
/// ones are absent from the catalog and refused before any frame, while an
/// enabled gesture stays writable and preserves the other rows.
#[test]
fn a3931_a3935_mixed_reconstruction_hides_only_disabled_gestures() {
    let mixed = mixed_body();
    let hidden: BTreeSet<&str> = GESTURES
        .iter()
        .zip([1, 0, 1, 0, 1, 0])
        .filter(|(_, enabled)| *enabled == 0)
        .map(|(case, _)| case.id)
        .collect();
    assert_eq!(
        hidden,
        BTreeSet::from(["leftLongPress", "rightLongPress", "rightSinglePress"])
    );
    for code in MODEL_CODES {
        let open = open_scripted(code, ScriptedDevice::new(code, [mixed.clone()]));
        let ready = &open.ready;
        let snapshot = snapshot_of(ready);
        let reference_ids = legacy_demo_ids(code);
        let mut expected_absent = BTreeSet::from(["serialNumber".to_owned()]);
        expected_absent.extend(hidden.iter().map(|id| (*id).to_owned()));
        let variant = SnapshotVariant::new(
            code,
            "mixed-enabled-left-double-right-double-left-single-v1",
            expected_absent.iter().cloned(),
        );
        let actual_ids: BTreeSet<String> = snapshot
            .catalog
            .iter()
            .map(|entry| entry.setting_id.0.to_string())
            .collect();
        assert_catalog_absence(&variant, &reference_ids, &actual_ids);

        for case in GESTURES {
            if hidden.contains(case.id) {
                assert!(
                    catalog_entry(snapshot, case.id).is_none(),
                    "{code}/{}: a disabled flagged gesture is absent from the mixed catalog",
                    case.id
                );
            } else {
                assert_eq!(
                    gesture_selected(snapshot, case.id).as_deref(),
                    Some(case.initial_value),
                    "{code}/{}: an enabled gesture is published with its value",
                    case.id
                );
                assert_options_are_the_family_table(snapshot, case.id);
            }
        }
        let before = open.frames.count();
        for id in &hidden {
            assert_eq!(
                write_setting(&open.service, ready, id, &string_json("PlayPause")),
                ModularWriteResult::Rejected {
                    reason: ModularRejection::UnsupportedSetting,
                },
                "{code}/{id}: the hidden gesture cannot be written through the catalog"
            );
        }
        assert_eq!(
            open.frames.count(),
            before,
            "{code}: hidden writes send no frame"
        );
        assert!(
            catalog_entry(snapshot, "resetButtonsToDefault").is_some(),
            "{code}: reset stays available beside the mixed gestures"
        );
        let _ = open.service.close_session();

        // Each enabled gesture in the mixed state writes only its own entry and
        // leaves the neighbouring enabled rows and the hidden rows as they were.
        for target in GESTURES
            .iter()
            .copied()
            .filter(|case| !hidden.contains(case.id))
        {
            let applied = body_with_action(&mixed, target, target.requested_action);
            let device = ScriptedDevice::new(code, [mixed.clone(), mixed.clone(), applied])
                .acknowledge(BUTTON_ACTION_COMMAND);
            let open = open_scripted(code, device);
            let ready = open.ready.clone();
            let written = expect_applied(
                write_setting(
                    &open.service,
                    &ready,
                    target.id,
                    &string_json(target.requested_value),
                ),
                &format!("{code}/mixed write {}", target.id),
            );
            assert_eq!(
                gesture_selected(&written, target.id).as_deref(),
                Some(target.requested_value)
            );
            for other in GESTURES.into_iter().filter(|case| case.id != target.id) {
                if hidden.contains(other.id) {
                    assert!(catalog_entry(&written, other.id).is_none());
                } else {
                    assert_eq!(
                        gesture_selected(&written, other.id).as_deref(),
                        Some(other.initial_value),
                        "{code}/{}: the neighbouring enabled gesture is preserved",
                        other.id
                    );
                }
            }
            assert_eq!(
                open.frames.bodies(BUTTON_ACTION_COMMAND),
                vec![target.requested_body.to_vec()]
            );
            assert!(open.frames.with_command(BUTTON_ENABLED_COMMAND).is_empty());
            assert_neighbours_are_unchanged(snapshot, &written, &format!("{code}/mixed"));
            let _ = open.service.close_session();
        }
    }
}

/// When the displayed confirmed snapshot admits a gesture but the fresh pre-read
/// reports that gesture disabled, the write uses the legacy two-frame sequence:
/// `04 81` action then `04 83` enabled. The read-back confirms both.
#[test]
fn a3931_a3935_fresh_disabled_gesture_is_confirmed_by_action_then_enabled_frames() {
    let initial = enabled_body();
    for code in MODEL_CODES {
        for case in GESTURES {
            let disabled_target = body_with_gesture_byte(&initial, case.enabled_offset, 0);
            let applied = body_with_action(&initial, case, case.requested_action);
            let device = ScriptedDevice::new(code, [initial.clone(), disabled_target, applied])
                .acknowledge(BUTTON_ACTION_COMMAND)
                .acknowledge(BUTTON_ENABLED_COMMAND);
            let open = open_scripted(code, device);
            let ready = open.ready.clone();
            let written = expect_applied(
                write_setting(
                    &open.service,
                    &ready,
                    case.id,
                    &string_json(case.requested_value),
                ),
                &format!("{code}/{} two-frame enable", case.id),
            );
            assert_eq!(
                gesture_selected(&written, case.id).as_deref(),
                Some(case.requested_value),
                "{code}/{}: the read-back confirms the enabled selection",
                case.id
            );
            assert_eq!(
                open.frames.with_command(BUTTON_ACTION_COMMAND),
                vec![outbound_frame(BUTTON_ACTION_COMMAND, &case.requested_body)],
                "{code}/{}: first frame is the literal 04 81 body",
                case.id
            );
            assert_eq!(
                open.frames.with_command(BUTTON_ENABLED_COMMAND),
                vec![outbound_frame(
                    BUTTON_ENABLED_COMMAND,
                    &[case.side, case.button_id, 1]
                )],
                "{code}/{}: second frame enables exactly this button",
                case.id
            );
            for other in GESTURES {
                if other.id == case.id {
                    continue;
                }
                assert_eq!(
                    gesture_selected(&written, other.id).as_deref(),
                    Some(other.initial_value),
                    "{code}/{}: the neighbouring gesture {} is preserved",
                    case.id,
                    other.id
                );
            }
            let _ = open.service.close_session();
        }
    }
}

/// Losing the second (`04 83`) confirmation is never reported as full success;
/// the action frame was sent once, the enabled frame once, and the neighbouring
/// gesture rows stay intact.
#[test]
fn a3931_a3935_lost_second_confirmation_never_reports_success_or_touches_neighbours() {
    let initial = enabled_body();
    for code in MODEL_CODES {
        for case in [GESTURES[0], GESTURES[5]] {
            let disabled_target = body_with_gesture_byte(&initial, case.enabled_offset, 0);
            let action_only = body_with_action(&disabled_target, case, case.requested_action);
            let device = ScriptedDevice::new(code, [initial.clone(), disabled_target, action_only])
                .acknowledge(BUTTON_ACTION_COMMAND);
            let open = open_scripted(code, device);
            let ready = open.ready.clone();
            let result = write_setting(
                &open.service,
                &ready,
                case.id,
                &string_json(case.requested_value),
            );
            assert_eq!(
                result,
                ModularWriteResult::Failed {
                    failure: ModularCommandFailure::Unconfirmed,
                },
                "{code}/{}: the action applied without the enabled flag is not a success",
                case.id
            );
            assert_eq!(
                open.frames.with_command(BUTTON_ACTION_COMMAND).len(),
                1,
                "{code}/{}: the action frame is sent once",
                case.id
            );
            assert_eq!(
                open.frames.bodies(BUTTON_ENABLED_COMMAND),
                vec![vec![case.side, case.button_id, 1]],
                "{code}/{}: the enabled frame is sent once",
                case.id
            );
            let published = wait_for(&open.service, |view| {
                view.revision > ready.revision
                    && matches!(view.connection, ModularConnection::Ready { .. })
            });
            let after = snapshot_of(&published);
            assert!(
                catalog_entry(after, case.id).is_none(),
                "{code}/{}: the read-back still reports the button disabled, so its row is hidden",
                case.id
            );
            for other in GESTURES {
                if other.id == case.id {
                    continue;
                }
                assert_eq!(
                    gesture_selected(after, other.id).as_deref(),
                    Some(other.initial_value),
                    "{code}/{}: the neighbour {} keeps its value",
                    case.id,
                    other.id
                );
            }
            assert_neighbours_are_unchanged(
                snapshot_of(&ready),
                after,
                &format!("{code}/{} lost second confirmation", case.id),
            );
            let _ = open.service.close_session();
        }
    }
}

/// Losing the first (`04 81`) acknowledgement stops the sequence before the
/// `04 83` frame and never reports success.
#[test]
fn a3931_a3935_lost_first_ack_stops_before_the_enabled_frame() {
    let initial = enabled_body();
    for code in MODEL_CODES {
        let case = GESTURES[1];
        let disabled_target = body_with_gesture_byte(&initial, case.enabled_offset, 0);
        let device = ScriptedDevice::new(
            code,
            [initial.clone(), disabled_target.clone(), disabled_target],
        )
        .acknowledge(BUTTON_ENABLED_COMMAND);
        let open = open_scripted(code, device);
        let ready = open.ready.clone();
        assert_eq!(
            write_setting(
                &open.service,
                &ready,
                case.id,
                &string_json(case.requested_value),
            ),
            ModularWriteResult::Failed {
                failure: ModularCommandFailure::Unconfirmed,
            },
            "{code}: an unconfirmed action frame is not a success"
        );
        assert_eq!(
            open.frames.bodies(BUTTON_ACTION_COMMAND),
            vec![case.requested_body.to_vec()],
            "{code}: the action frame was attempted once"
        );
        assert!(
            open.frames.with_command(BUTTON_ENABLED_COMMAND).is_empty(),
            "{code}: no enabled frame follows a lost action acknowledgement"
        );
        let published = wait_for(&open.service, |view| {
            view.revision > ready.revision
                && matches!(view.connection, ModularConnection::Ready { .. })
        });
        let after = snapshot_of(&published);
        assert!(catalog_entry(after, case.id).is_none());
        for other in GESTURES {
            if other.id == case.id {
                continue;
            }
            assert_eq!(
                gesture_selected(after, other.id).as_deref(),
                Some(other.initial_value),
                "{code}/{}: neighbour preserved after a lost action ACK",
                other.id
            );
        }
        let _ = open.service.close_session();
    }
}

/// Both frames acknowledged is still not enough when the fresh read-back shows
/// only the action or only the enabled flag.
#[test]
fn a3931_a3935_read_back_without_action_and_enabled_flag_is_unconfirmed() {
    let initial = enabled_body();
    for code in MODEL_CODES {
        for case in [GESTURES[0], GESTURES[4]] {
            let disabled_target = body_with_gesture_byte(&initial, case.enabled_offset, 0);
            let action_only = body_with_action(&disabled_target, case, case.requested_action);
            let flag_only = body_with_gesture_byte(&disabled_target, case.enabled_offset, 1);
            for (read_back, label) in [(action_only, "action only"), (flag_only, "flag only")] {
                let device = ScriptedDevice::new(
                    code,
                    [initial.clone(), disabled_target.clone(), read_back],
                )
                .acknowledge(BUTTON_ACTION_COMMAND)
                .acknowledge(BUTTON_ENABLED_COMMAND);
                let open = open_scripted(code, device);
                let ready = open.ready.clone();
                assert_eq!(
                    write_setting(
                        &open.service,
                        &ready,
                        case.id,
                        &string_json(case.requested_value),
                    ),
                    ModularWriteResult::Failed {
                        failure: ModularCommandFailure::Unconfirmed,
                    },
                    "{code}/{}: {label} is not both confirmations",
                    case.id
                );
                assert_eq!(
                    open.frames.bodies(BUTTON_ACTION_COMMAND),
                    vec![case.requested_body.to_vec()]
                );
                assert_eq!(
                    open.frames.bodies(BUTTON_ENABLED_COMMAND),
                    vec![vec![case.side, case.button_id, 1]]
                );
                let published = wait_for(&open.service, |view| {
                    view.revision > ready.revision
                        && matches!(view.connection, ModularConnection::Ready { .. })
                });
                let after = snapshot_of(&published);
                for other in GESTURES {
                    if other.id == case.id {
                        continue;
                    }
                    assert_eq!(
                        gesture_selected(after, other.id).as_deref(),
                        Some(other.initial_value),
                        "{code}/{} {label}: neighbour {} is untouched",
                        case.id,
                        other.id
                    );
                }
                let _ = open.service.close_session();
            }
        }
    }
}

/// A damaged enabled flag refuses before a frame (in the displayed snapshot and
/// in the fresh pre-read); an unknown read-back action is a typed mismatch and
/// an unknown action in the displayed state is shown as unset, not as an
/// invented action.
#[test]
fn a3931_a3935_unknown_action_and_damaged_block_never_claim_success() {
    let initial = enabled_body();
    for code in MODEL_CODES {
        // 1. The displayed snapshot itself carries an unrecognized enabled byte:
        // the whole twelve-byte block is unavailable and every gesture is hidden.
        let damaged = body_with_gesture_byte(&initial, GESTURES[0].enabled_offset, 2);
        let open = open_scripted(code, ScriptedDevice::new(code, [damaged.clone()]));
        let ready = open.ready.clone();
        let snapshot = snapshot_of(&ready);
        for case in GESTURES {
            assert!(
                catalog_entry(snapshot, case.id).is_none(),
                "{code}/{}: a damaged block hides the gesture",
                case.id
            );
        }
        for id in ["ambientSoundMode", "autoPowerOff", "touchTone"] {
            assert!(catalog_entry(snapshot, id).is_some(), "{code}: {id} stays");
        }
        let before = open.frames.count();
        for case in GESTURES {
            assert_eq!(
                write_setting(
                    &open.service,
                    &ready,
                    case.id,
                    &string_json(case.requested_value),
                ),
                ModularWriteResult::Rejected {
                    reason: ModularRejection::UnsupportedSetting,
                }
            );
        }
        assert_eq!(
            open.frames.count(),
            before,
            "{code}: no frame for a damaged block"
        );
        let _ = open.service.close_session();

        // 2. The displayed snapshot is admitted but the fresh pre-read block is
        // damaged: typed refusal with zero action/enabled frames.
        let device = ScriptedDevice::new(code, [initial.clone(), damaged.clone()]);
        let open = open_scripted(code, device);
        let ready = open.ready.clone();
        let case = GESTURES[2];
        let result = write_setting(
            &open.service,
            &ready,
            case.id,
            &string_json(case.requested_value),
        );
        assert_eq!(
            result,
            ModularWriteResult::Failed {
                failure: ModularCommandFailure::Rejected {
                    reason: ModularRejection::UnavailableSetting,
                },
            },
            "{code}: a damaged fresh pre-read refuses the write"
        );
        assert!(
            open.frames.with_command(BUTTON_ACTION_COMMAND).is_empty()
                && open.frames.with_command(BUTTON_ENABLED_COMMAND).is_empty(),
            "{code}: the fresh pre-read refusal sends no button frame"
        );
        let _ = open.service.close_session();

        // 3. An unknown action in the displayed state is shown as an unset
        // optional select (legacy NotDisablable shape) and a fresh write can
        // replace it with a confirmed known action.
        let unknown_initial = body_with_action(&initial, GESTURES[0], 0x2F);
        let unknown_applied = body_with_action(&initial, GESTURES[0], GESTURES[0].requested_action);
        let device = ScriptedDevice::new(
            code,
            [unknown_initial.clone(), unknown_initial, unknown_applied],
        )
        .acknowledge(BUTTON_ACTION_COMMAND);
        let open = open_scripted(code, device);
        let ready = open.ready.clone();
        assert_eq!(
            gesture_selected(snapshot_of(&ready), GESTURES[0].id),
            None,
            "{code}: an unknown action has no selected option"
        );
        assert_options_are_the_family_table(snapshot_of(&ready), GESTURES[0].id);
        let written = expect_applied(
            write_setting(
                &open.service,
                &ready,
                GESTURES[0].id,
                &string_json(GESTURES[0].requested_value),
            ),
            &format!("{code}/unknown action rewritten"),
        );
        assert_eq!(
            gesture_selected(&written, GESTURES[0].id).as_deref(),
            Some(GESTURES[0].requested_value)
        );
        assert_eq!(
            open.frames.bodies(BUTTON_ACTION_COMMAND),
            vec![GESTURES[0].requested_body.to_vec()]
        );
        let _ = open.service.close_session();

        // 4. A read-back whose changed half is an unknown action (0xF) is a
        // typed mismatch, even though the other half could hold anything.
        let unknown_read_back = body_with_action(
            &initial,
            GESTURES[0],
            GESTURES[0].requested_action & 0xF0 | 0x0F,
        );
        let device =
            ScriptedDevice::new(code, [initial.clone(), initial.clone(), unknown_read_back])
                .acknowledge(BUTTON_ACTION_COMMAND);
        let open = open_scripted(code, device);
        let ready = open.ready.clone();
        assert_eq!(
            write_setting(
                &open.service,
                &ready,
                GESTURES[0].id,
                &string_json(GESTURES[0].requested_value),
            ),
            ModularWriteResult::Failed {
                failure: ModularCommandFailure::Unconfirmed,
            },
            "{code}: an unknown action in the written half never confirms"
        );
        assert_eq!(
            open.frames.bodies(BUTTON_ACTION_COMMAND),
            vec![GESTURES[0].requested_body.to_vec()]
        );
        let published = wait_for(&open.service, |view| {
            view.revision > ready.revision
                && matches!(view.connection, ModularConnection::Ready { .. })
        });
        let after = snapshot_of(&published);
        assert_eq!(
            gesture_selected(after, GESTURES[0].id),
            None,
            "{code}: the fresh snapshot reports the unknown action as unset"
        );
        for other in GESTURES {
            if other == GESTURES[0] {
                continue;
            }
            assert_eq!(
                gesture_selected(after, other.id).as_deref(),
                Some(other.initial_value),
                "{code}/{}: the other gestures survive the damaged read-back",
                other.id
            );
        }
        assert_neighbours_are_unchanged(
            snapshot_of(&ready),
            after,
            &format!("{code}/unknown read-back"),
        );
        let _ = open.service.close_session();
    }
}

/// A TWS change between the displayed snapshot and the fresh pre-read selects
/// the fresh half for the write and confirms only that half by the fresh
/// snapshot. The requested id appearing only in the other half is a mismatch,
/// never a false success.
#[test]
fn a3931_a3935_tws_change_uses_the_fresh_half_and_rejects_the_stale_half() {
    let connected = enabled_body();
    let case = GESTURES[0]; // leftDoublePress, packed: connected 0x21 -> disconnected halves.
    let disconnected_initial = {
        let mut body = connected.clone();
        body[TWS_CONNECTED_OFFSET] = 0;
        body
    };
    // Pre-read TWS is disconnected: write PlayPause (6) into the high half while
    // keeping the low half 1 -> 0x61.
    let disconnected_applied = body_with_action(&disconnected_initial, case, 0x61);
    assert_eq!(case.reconstructed_action, 0x21);
    for code in MODEL_CODES {
        // Positive: the fresh snapshot selects the write-time (disconnected)
        // half and shows the requested value in that half.
        let device = ScriptedDevice::new(
            code,
            [
                connected.clone(),
                disconnected_initial.clone(),
                disconnected_applied.clone(),
            ],
        )
        .acknowledge(BUTTON_ACTION_COMMAND);
        let open = open_scripted(code, device);
        let ready = open.ready.clone();
        assert_eq!(
            gesture_selected(snapshot_of(&ready), case.id).as_deref(),
            Some(case.initial_value)
        );
        let written = expect_applied(
            write_setting(
                &open.service,
                &ready,
                case.id,
                &string_json(case.requested_value),
            ),
            &format!("{code}/tws change"),
        );
        assert_eq!(
            gesture_selected(&written, case.id).as_deref(),
            Some(case.requested_value),
            "{code}: the fresh disconnected snapshot reads the changed high half"
        );
        assert_eq!(
            open.frames.bodies(BUTTON_ACTION_COMMAND),
            vec![vec![0, 0, 0x61]],
            "{code}: the disconnected write keeps the low half (1) and writes PlayPause high"
        );
        assert_eq!(
            info_value(&written, "twsStatus").as_deref(),
            Some("Disconnected")
        );
        // The other packed gestures now display their disconnected (high) halves.
        assert_eq!(
            gesture_selected(&written, "leftLongPress").as_deref(),
            Some("NextSong")
        );
        assert_eq!(
            gesture_selected(&written, "rightDoublePress").as_deref(),
            Some("AmbientSoundMode")
        );
        assert_eq!(
            gesture_selected(&written, "rightLongPress").as_deref(),
            Some("VoiceAssistant")
        );
        assert_eq!(
            gesture_selected(&written, "leftSinglePress").as_deref(),
            Some("VoiceAssistant")
        );
        assert_eq!(
            gesture_selected(&written, "rightSinglePress").as_deref(),
            Some("PreviousSong")
        );
        assert_neighbours_are_unchanged(
            snapshot_of(&ready),
            &written,
            &format!("{code}/tws change"),
        );
        let _ = open.service.close_session();

        // Negative: the read-back carries the requested id only in the other
        // (stale connected) half; the write-time high half stays old -> mismatch.
        let mut wrong_half_read_back = body_with_action(&disconnected_initial, case, 0x16);
        // A pre-read may still be queued for publication when the command returns.
        // Mark only the read-back, independently of the gesture being checked.
        assert_ne!(disconnected_initial[LEFT_BATTERY_OFFSET], 4);
        wrong_half_read_back[LEFT_BATTERY_OFFSET] = 4; // 4 of 5 levels = 80%.
        assert_eq!(wrong_half_read_back[case.action_offset], 0x16);
        let device = ScriptedDevice::new(
            code,
            [
                connected.clone(),
                disconnected_initial.clone(),
                wrong_half_read_back,
            ],
        )
        .acknowledge(BUTTON_ACTION_COMMAND);
        let open = open_scripted(code, device);
        let ready = open.ready.clone();
        assert_eq!(
            write_setting(
                &open.service,
                &ready,
                case.id,
                &string_json(case.requested_value),
            ),
            ModularWriteResult::Failed {
                failure: ModularCommandFailure::Unconfirmed,
            },
            "{code}: the requested id in the wrong half is not a confirmation"
        );
        assert_eq!(
            open.frames.bodies(BUTTON_ACTION_COMMAND),
            vec![vec![0, 0, 0x61]]
        );
        let published = wait_for(&open.service, |view| {
            view.revision > ready.revision
                && matches!(
                    &view.connection,
                    ModularConnection::Ready { snapshot } if snapshot.battery.left == Some(80)
                )
        });
        let after = snapshot_of(&published);
        assert_eq!(
            gesture_selected(after, case.id).as_deref(),
            Some("VolumeDown"),
            "{code}: the fresh snapshot shows the old disconnected high half (1), not PlayPause"
        );
        assert_eq!(
            gesture_selected(after, "leftLongPress").as_deref(),
            Some("NextSong")
        );
        assert_eq!(
            gesture_selected(after, "rightDoublePress").as_deref(),
            Some("AmbientSoundMode")
        );
        assert_eq!(
            gesture_selected(after, "rightLongPress").as_deref(),
            Some("VoiceAssistant")
        );
        assert_eq!(
            gesture_selected(after, "leftSinglePress").as_deref(),
            Some("VoiceAssistant")
        );
        assert_eq!(
            gesture_selected(after, "rightSinglePress").as_deref(),
            Some("PreviousSong")
        );
        assert_neighbours_are_unchanged(
            snapshot_of(&ready),
            after,
            &format!("{code}/tws stale half"),
        );
        let _ = open.service.close_session();
    }
}

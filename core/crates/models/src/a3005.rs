//! Soundcore Q11i (A3005) driver layout.
//!
//! The captured state body is 55 bytes. The legacy parser reads a 48-byte
//! prefix: the single battery, the firmware, the synthetic serial, the ten-band
//! equalizer, six unknown bytes, the dual-connections enabled flag, four unknown
//! bytes and the auto power off value. The remaining seven bytes come from the
//! same capture and are preserved but not interpreted; the legacy driver ignores
//! them as well.
//!
//! The model has no sound modes. Its writes are the DRC equalizer, the
//! dual-connections flag and the auto power off value in half-hour steps.

use std::{fmt, ops::Range};

use crate::{
    AutoPowerOff, BatteryLevels, DeviceState, EqualizerSetting, FirmwareVersion, ModelDriver,
    ModelError, RedactedSerial, battery_percent,
};

/// Body length of the captured Q11i state.
pub const STATE_LENGTH: usize = 55;
/// Prefix consumed by the legacy state parser.
pub const PARSED_LENGTH: usize = 48;
const BATTERY_SCALE: u8 = 10;
const BATTERY_OFFSET: u8 = 1;
const FIRMWARE: Range<usize> = 2..7;
const SERIAL: Range<usize> = 7..23;

/// Body offsets of the preset id in the captured layout.
pub const A3005_EQUALIZER_PRESET: Range<usize> = 23..25;
/// Body offsets of the ten band gains in the captured layout.
pub const A3005_EQUALIZER_BANDS: Range<usize> = 25..35;
/// Body offset of the dual-connections enabled flag.
pub const A3005_DUAL_CONNECTIONS: usize = 41;
/// Body offsets of the auto power off enabled flag and duration index.
pub const A3005_AUTO_POWER_OFF: Range<usize> = 46..48;
/// Number of equalizer bands carried by the model's curve.
pub const EQUALIZER_BAND_COUNT: usize = crate::EQUALIZER_BANDS;

/// Header bytes of one peer record: its length byte, the connection flag and
/// the six address bytes. The device appends a zero-padded name whose length is
/// the length byte minus this header.
const PEER_RECORD_HEADER: usize = 8;

/// One page of the dual-connections peer list.
///
/// The legacy container is the common `DualConnectionsDevicePacket` body: the
/// total page count, the one-based page index and then the peer records. The
/// parser keeps each record's address inside this value so the reassembled list
/// can address the peer with the `0B 83` forget command; the published entries
/// and the `Debug` form expose only the connection states, the address leaves
/// the crate only as the opaque [`PeerCommandBody`] behind the internal
/// `peer-frame-internals` feature, and the name is dropped while parsing.
#[derive(Clone, PartialEq, Eq)]
pub struct DualConnectionsPage {
    total: u8,
    index: u8,
    peers: Vec<PeerRecord>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct PeerRecord {
    connected: bool,
    address: [u8; 6],
}

/// The opaque body of one outbound per-peer command.
///
/// The value carries the six address bytes the `0B 83` frame needs, but the
/// default API exposes no bytes: `Debug` prints no field and no accessor
/// available in a default build returns or formats an address. The raw bytes
/// are reachable only through the internal, doc-hidden `into_frame_body` hook
/// compiled with the `peer-frame-internals` feature. That feature is off by
/// default; it is internal to `openscl4-session`, which enables it to build the
/// `0B 83` frame, so a consumer that leaves the default features alone cannot
/// obtain the address.
#[cfg_attr(
    not(feature = "peer-frame-internals"),
    doc = r#"
A default build compiles no method that converts the body to raw bytes, so this
does not compile:

```compile_fail
use openscl4_models::{DualConnectionsPage, DualConnectionsPeers};

let peers = DualConnectionsPeers::from_pages(Vec::<DualConnectionsPage>::new());
let _body: [u8; 6] = peers
    .peer_command_body(0)
    .expect("missing peer")
    .into_frame_body();
```
"#
)]
#[derive(Clone, Copy)]
pub struct PeerCommandBody {
    // Read only by the internal `into_frame_body` hook, which a default build
    // does not compile.
    #[cfg_attr(not(feature = "peer-frame-internals"), allow(dead_code))]
    body: [u8; 6],
}

impl fmt::Debug for PeerCommandBody {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("<redacted-peer-command-body>")
    }
}

impl PeerCommandBody {
    /// The six raw bytes of the `0B 83` frame body.
    ///
    /// This is an internal integration hook between `openscl4-models` and the
    /// session, not part of the default published API: it is compiled only with
    /// the `peer-frame-internals` feature, hidden from the generated
    /// documentation because it returns the peer address, and the session is
    /// the only crate that enables the feature. The session calls it only when
    /// it prepares the outbound frame; no other accessor returns the address
    /// and nothing formats it.
    #[cfg(feature = "peer-frame-internals")]
    #[doc(hidden)]
    pub const fn into_frame_body(self) -> [u8; 6] {
        self.body
    }
}

/// One entry of the published dual-connections peer list.
///
/// The entry carries only the connection state; its position in the list is the
/// opaque identifier used by a per-peer command. No accessor returns an address
/// or a name.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DualConnectionsPeer {
    /// Whether the device reports this peer as connected.
    pub connected: bool,
}

impl DualConnectionsPage {
    /// Number of pages the device splits its peer list into.
    pub const fn total(&self) -> u8 {
        self.total
    }

    /// Position of this page, starting at one.
    pub const fn index(&self) -> u8 {
        self.index
    }

    /// The page's peers in device order, without their identifiers.
    pub fn peers(&self) -> Vec<DualConnectionsPeer> {
        self.peers
            .iter()
            .map(|peer| DualConnectionsPeer {
                connected: peer.connected,
            })
            .collect()
    }

    /// Number of peers on this page.
    pub fn len(&self) -> usize {
        self.peers.len()
    }

    /// Whether the page carries no peer records.
    pub fn is_empty(&self) -> bool {
        self.peers.is_empty()
    }
}

impl fmt::Debug for DualConnectionsPage {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("DualConnectionsPage")
            .field("total", &self.total)
            .field("index", &self.index)
            .field("peers", &self.peers())
            .finish()
    }
}

/// The reassembled peer list of one confirmed multipoint session.
///
/// Pages are concatenated in device order. Each peer's address stays inside
/// this value so the `0B 83` forget command can address it, and the value
/// returns it only as the opaque [`PeerCommandBody`]. The published entries keep
/// only the connection state and no accessor available in a default build
/// returns or formats an address. The bytes leave the crate only through the
/// internal, doc-hidden `PeerCommandBody::into_frame_body` hook, compiled only
/// with the `peer-frame-internals` feature that `openscl4-session` enables; a
/// default build of this crate cannot return an address.
#[derive(Clone, PartialEq, Eq)]
pub struct DualConnectionsPeers {
    peers: Vec<PeerRecord>,
}

impl DualConnectionsPeers {
    /// Concatenates complete pages in the order the device placed them.
    pub fn from_pages(pages: Vec<DualConnectionsPage>) -> Self {
        Self {
            peers: pages.into_iter().flat_map(|page| page.peers).collect(),
        }
    }

    /// The peers in device order, without their identifiers.
    pub fn peers(&self) -> Vec<DualConnectionsPeer> {
        self.peers
            .iter()
            .map(|peer| DualConnectionsPeer {
                connected: peer.connected,
            })
            .collect()
    }

    /// Number of remembered peers.
    pub fn len(&self) -> usize {
        self.peers.len()
    }

    /// Whether the device remembered no peer.
    pub fn is_empty(&self) -> bool {
        self.peers.is_empty()
    }

    /// The opaque body of the `0B 83` forget frame for the peer at `slot`.
    ///
    /// The returned value carries the address but exposes no bytes. The session
    /// prepares the command frame from it with the internal, doc-hidden
    /// `PeerCommandBody::into_frame_body` hook, which is compiled only with the
    /// `peer-frame-internals` feature that `openscl4-session` enables; no public
    /// accessor outside that hook returns or formats the address.
    pub fn peer_command_body(&self, slot: usize) -> Result<PeerCommandBody, ModelError> {
        self.peers
            .get(slot)
            .map(|peer| PeerCommandBody { body: peer.address })
            .ok_or(ModelError::InvalidDualConnectionsPeer)
    }

    /// The same list without the peer at `slot`.
    ///
    /// The remaining peers keep their order and identifiers, so a fresh list
    /// read can be compared with this value to confirm a forget action without
    /// publishing any address.
    pub fn without(&self, slot: usize) -> Option<Self> {
        if slot >= self.peers.len() {
            return None;
        }
        let mut peers = self.peers.clone();
        peers.remove(slot);
        Some(Self { peers })
    }
}

impl fmt::Debug for DualConnectionsPeers {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("DualConnectionsPeers")
            .field("peers", &self.peers())
            .finish()
    }
}

/// Decodes one `0B 01` peer-list page in the legacy container layout.
///
/// The layout is the common `DualConnectionsDevicePacket` body: the total page
/// count, the current page index starting at 1, and zero or more records. A
/// final record whose length byte claims more name bytes than remain is clamped
/// the same way as the legacy parser, which accepts the short padding real
/// devices send. Any other deviation is rejected rather than reported as a
/// confirmed list.
pub fn decode_dual_connections_page(body: &[u8]) -> Result<DualConnectionsPage, ModelError> {
    let (total, index, rest) = match body {
        [total, index, rest @ ..] => (*total, *index, rest),
        _ => return Err(ModelError::InvalidDualConnectionsPage),
    };
    if total == 0 || index == 0 || index > total {
        return Err(ModelError::InvalidDualConnectionsPage);
    }
    let mut records = rest;
    let mut peers = Vec::new();
    while !records.is_empty() {
        if records.len() < PEER_RECORD_HEADER {
            return Err(ModelError::InvalidDualConnectionsPage);
        }
        let length = usize::from(records[0]);
        if length < PEER_RECORD_HEADER {
            return Err(ModelError::InvalidDualConnectionsPage);
        }
        let connected = match records[1] {
            0 => false,
            1 => true,
            _ => return Err(ModelError::InvalidDualConnectionsPage),
        };
        let address = records[2..PEER_RECORD_HEADER]
            .try_into()
            .map_err(|_| ModelError::InvalidDualConnectionsPage)?;
        let declared_name = length - PEER_RECORD_HEADER;
        let name_length = declared_name.min(records.len() - PEER_RECORD_HEADER);
        records = &records[PEER_RECORD_HEADER + name_length..];
        peers.push(PeerRecord { connected, address });
    }
    Ok(DualConnectionsPage {
        total,
        index,
        peers,
    })
}

/// Reads the model-specific serial from the measured state layout.
pub fn state_serial(body: &[u8]) -> Result<RedactedSerial<'_>, ModelError> {
    if body.len() < PARSED_LENGTH {
        return Err(ModelError::IncompleteState);
    }
    RedactedSerial::parse(&body[SERIAL])
}

/// Whether the body has the full captured layout a write may be admitted from.
pub fn has_confirmed_layout(body: &[u8]) -> bool {
    body.len() == STATE_LENGTH
}

pub fn decode_state(model: ModelDriver, body: &[u8]) -> Result<DeviceState, ModelError> {
    if body.len() < PARSED_LENGTH {
        return Err(ModelError::IncompleteState);
    }
    if !state_serial(body)?.identifies(model) {
        return Err(ModelError::UnknownModel);
    }
    Ok(DeviceState {
        model,
        battery: BatteryLevels {
            device: battery_percent(body[0], BATTERY_SCALE, BATTERY_OFFSET)?,
            left: None,
            right: None,
            case: None,
        },
        sound_mode: None,
        sound_mode_controls: None,
        equalizer: equalizer_setting(body),
        gaming_mode: None,
        auto_power_off: auto_power_off(body),
        wearing_detection: None,
        dual_connections: recognized_flag(body[A3005_DUAL_CONNECTIONS]),
        firmware_device: FirmwareVersion::parse(&body[FIRMWARE])?,
        firmware_left: None,
        firmware_right: None,
    })
}

/// Reads a ten-band curve. A band block that starts with the absent marker
/// reports no curve.
fn equalizer_setting(body: &[u8]) -> Option<EqualizerSetting> {
    let preset_id: [u8; 2] = body.get(A3005_EQUALIZER_PRESET)?.try_into().ok()?;
    let bands: [u8; EQUALIZER_BAND_COUNT] = body.get(A3005_EQUALIZER_BANDS)?.try_into().ok()?;
    if bands[0] == u8::MAX {
        return None;
    }
    Some(EqualizerSetting {
        preset_id: u16::from_le_bytes(preset_id),
        volume_adjustments: bands.map(EqualizerSetting::band_gain),
    })
}

/// Reads auto power off only with a recognized flag and duration index. An
/// unparsed field is not reported as a confirmed value, matching the A3028
/// family decoder.
fn auto_power_off(body: &[u8]) -> Option<AutoPowerOff> {
    let enabled = recognized_flag(body[A3005_AUTO_POWER_OFF.start])?;
    let duration = body[A3005_AUTO_POWER_OFF.start + 1];
    if duration >= crate::AUTO_POWER_OFF_DURATION_COUNT {
        return None;
    }
    Some(AutoPowerOff { enabled, duration })
}

/// The legacy `take_bool` accepts only `1` as enabled. The decoder reports
/// anything else as unrecognized instead of a confirmed disabled value.
fn recognized_flag(byte: u8) -> Option<bool> {
    match byte {
        0 => Some(false),
        1 => Some(true),
        _ => None,
    }
}

//! Opt-in diagnostics for Soundcore sessions.

#![forbid(unsafe_code)]

mod archive;
mod session;

pub use archive::{ExportError, FRAMES_ENTRY, MANIFEST_ENTRY, README_ENTRY, export_zip, readme};
pub use session::{
    BATTERY_CHARGING_COMMAND, BATTERY_LEVEL_COMMAND, DiagnosticSession, MANIFEST_SCHEMA, PROBES,
    Probe, ProbeId, ProbeResult, ProbeStatus, probe,
};

use std::{collections::VecDeque, num::NonZeroUsize, time::Duration};

use bytes::Bytes;
use openscl4_models::{
    IDENTITY_COMMAND, ModelDriver, SOUND_MODE_COMMAND, STATE_COMMAND, SoundModeWrite, registry,
};
use openscl4_protocol::{
    ChecksumKind, DecodeError, Direction, Frame, HEADER_LEN, encode_frame_with,
};

/// What was available to retain from a captured frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CaptureOutcome {
    /// The frame has a reviewed layout and its identifiers have been cleared.
    Sanitized,
    /// The framing is valid but the payload layout has not been verified.
    MetadataOnly,
    /// Framing could not be completed.
    Incomplete,
    /// The decoder rejected the frame.
    Rejected(DecodeError),
}

/// A frame the decoder could not produce.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UndecodedFrame {
    /// The available bytes ended before a complete frame.
    Incomplete,
    /// Framing validation failed.
    Rejected(DecodeError),
}

/// Diagnostic fields that can be retained even when the payload is unavailable.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CaptureMetadata {
    /// Time relative to session start.
    pub elapsed: Duration,
    /// Direction at the transport.
    pub direction: Direction,
    /// Number of bytes observed on the wire.
    pub length: usize,
    /// Command from a successfully decoded frame.
    pub command: Option<[u8; 2]>,
    /// Result of capture processing.
    pub outcome: CaptureOutcome,
}

/// An exportable diagnostic record with an optional sanitized frame.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CaptureRecord {
    /// Safe details of the frame and its processing.
    pub metadata: CaptureMetadata,
    frame: Option<Bytes>,
}

impl CaptureRecord {
    /// Returns the sanitized wire bytes in the captured connection's framing.
    pub fn frame_bytes(&self) -> Option<&[u8]> {
        self.frame.as_deref()
    }
}

/// An opt-in buffer of sanitized frames and diagnostic metadata.
#[derive(Debug)]
pub struct WireTap {
    enabled: bool,
    capacity: NonZeroUsize,
    records: VecDeque<CaptureRecord>,
}

impl WireTap {
    /// Creates a disabled buffer with a maximum number of retained records.
    pub fn new(capacity: NonZeroUsize) -> Self {
        Self {
            enabled: false,
            capacity,
            records: VecDeque::new(),
        }
    }

    /// Controls capture. Previously sanitized records remain available for export.
    pub fn set_enabled(&mut self, enabled: bool) {
        self.enabled = enabled;
    }

    /// Records a decoded frame. State payloads require a confirmed model.
    ///
    /// `framing` is the framing the frame was decoded with; a retained frame is
    /// serialized with it so the published bytes keep the connection's
    /// representation and its declared length.
    pub fn record_frame(
        &mut self,
        elapsed: Duration,
        confirmed_model: Option<ModelDriver>,
        framing: ChecksumKind,
        frame: &Frame,
    ) {
        if !self.enabled {
            return;
        }
        let sanitized = sanitized_frame(confirmed_model, framing, frame);
        let outcome = if sanitized.is_some() {
            CaptureOutcome::Sanitized
        } else {
            CaptureOutcome::MetadataOnly
        };
        self.push(CaptureRecord {
            metadata: CaptureMetadata {
                elapsed,
                direction: frame.direction,
                length: HEADER_LEN + frame.body.len() + framing.checksum_len(),
                command: Some(frame.command),
                outcome,
            },
            frame: sanitized,
        });
    }

    /// Records safe metadata for an incomplete or rejected frame.
    pub fn record_undecoded(
        &mut self,
        elapsed: Duration,
        direction: Direction,
        length: usize,
        frame: UndecodedFrame,
    ) {
        if !self.enabled {
            return;
        }
        let outcome = match frame {
            UndecodedFrame::Incomplete => CaptureOutcome::Incomplete,
            UndecodedFrame::Rejected(error) => CaptureOutcome::Rejected(error),
        };
        self.push(CaptureRecord {
            metadata: CaptureMetadata {
                elapsed,
                direction,
                length,
                command: None,
                outcome,
            },
            frame: None,
        });
    }

    /// Iterates over retained records in capture order.
    pub fn records(&self) -> impl ExactSizeIterator<Item = &CaptureRecord> {
        self.records.iter()
    }

    fn push(&mut self, record: CaptureRecord) {
        if self.records.len() == self.capacity.get() {
            self.records.pop_front();
        }
        self.records.push_back(record);
    }
}

fn sanitized_frame(
    model: Option<ModelDriver>,
    framing: ChecksumKind,
    frame: &Frame,
) -> Option<Bytes> {
    let body = &frame.body;
    let masks: Vec<(usize, usize)> = match (frame.direction, frame.command) {
        (Direction::Inbound, STATE_COMMAND) => state_identifiers(model?, body)?,
        (Direction::Inbound, IDENTITY_COMMAND)
            if ModelDriver::identify(body)
                .is_ok_and(|identified| model.is_none_or(|confirmed| confirmed == identified)) =>
        {
            vec![(
                registry::IDENTITY_SERIAL.start,
                registry::IDENTITY_SERIAL.end,
            )]
        }
        (Direction::Outbound, [0x0b, 0x81..=0x83]) if body.len() == 6 => vec![(0, 6)],
        // A peer-list page carries a Bluetooth address and a name per record.
        // The page layout is derived from the legacy reader rather than measured
        // on a public device, so the export keeps only its metadata.
        (Direction::Inbound, [0x0b, 0x01]) => return None,
        // The reviewed battery-level and battery-charging reports are one, two
        // or four level bytes and one or two charging flags; no identifier can
        // fit those measured widths. Any other body stays unreviewed.
        (Direction::Inbound, BATTERY_LEVEL_COMMAND) if matches!(body.len(), 1 | 2 | 4) => {
            Vec::new()
        }
        (Direction::Inbound, BATTERY_CHARGING_COMMAND) if matches!(body.len(), 1 | 2) => Vec::new(),
        (
            Direction::Outbound,
            STATE_COMMAND
            | IDENTITY_COMMAND
            | BATTERY_LEVEL_COMMAND
            | BATTERY_CHARGING_COMMAND
            | [0x0b, 0x01],
        ) if body.is_empty() => Vec::new(),
        (Direction::Inbound, SOUND_MODE_COMMAND) if body.is_empty() => Vec::new(),
        (Direction::Outbound, SOUND_MODE_COMMAND)
            if model == Some(ModelDriver::A3954) && SoundModeWrite::decode(body).is_ok() =>
        {
            Vec::new()
        }
        _ => return None,
    };
    let mut sanitized = body.to_vec();
    for (start, end) in masks {
        sanitized[start..end].fill(0);
    }
    encode_frame_with(framing, frame.direction, frame.command, &sanitized).ok()
}

fn state_identifiers(model: ModelDriver, body: &[u8]) -> Option<Vec<(usize, usize)>> {
    // Use only the reviewed measured state layouts cited in core/data/README.md.
    // The reviewed export layout is the exact confirmed layout, unlike the
    // wider discovery bounds of `registry::identify_state` (for example A3949
    // from 88 bytes and A3062 through the shared A3035 serial from 95 bytes).
    // `decode_confirmed_state` checks that exact layout, the serial and the
    // complete decoder, while the reviewed list below keeps the 15 models
    // without an export layout metadata-only. The serial ranges come from the
    // model layout; only the extra identifier ranges of D1301 and A3954 stay
    // explicit in diagnostics.
    let serial = registry::state_serial_range(model).map(|range| (range.start, range.end));
    let fields: Vec<(usize, usize)> = match model {
        ModelDriver::A3004
        | ModelDriver::A3005
        | ModelDriver::A3027
        | ModelDriver::A3030
        | ModelDriver::A3033
        | ModelDriver::A3062
        | ModelDriver::A3116
        | ModelDriver::A3330
        | ModelDriver::A3388
        | ModelDriver::A3876
        | ModelDriver::D1101
        | ModelDriver::A3944
        | ModelDriver::A3945
        | ModelDriver::A3947
        | ModelDriver::A3948
        | ModelDriver::A3949
        | ModelDriver::A3953
        | ModelDriver::A3955
        | ModelDriver::A3957
        | ModelDriver::A3959
        | ModelDriver::D1202
        | ModelDriver::D1202C => vec![serial?],
        // The A3031 state carries no identifier; its serial is in the separate
        // `01 05` identity response.
        ModelDriver::A3031 => Vec::new(),
        ModelDriver::D1301 => {
            // The six unidentified bytes that follow the serial have the width
            // of a Bluetooth address, the legacy parser ignores them and the
            // published fixtures zero them, so the export redacts them as well.
            vec![serial?, (30, 36)]
        }
        // The A3954 state also carries a six-byte case serial after the device
        // serial.
        ModelDriver::A3954 => vec![serial?, (38, 44)],
        _ => return None,
    };
    model.decode_confirmed_state(body)?;
    Some(fields)
}

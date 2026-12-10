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
    IDENTITY_COMMAND, ModelDriver, SOUND_MODE_COMMAND, STATE_COMMAND, SoundModeWrite,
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
    let masks: &[(usize, usize)] = match (frame.direction, frame.command) {
        (Direction::Inbound, STATE_COMMAND) => state_identifiers(model?, body)?,
        (Direction::Inbound, IDENTITY_COMMAND)
            if ModelDriver::identify(body)
                .is_ok_and(|identified| model.is_none_or(|confirmed| confirmed == identified)) =>
        {
            &[(10, 26)]
        }
        (Direction::Outbound, [0x0b, 0x81..=0x83]) if body.len() == 6 => &[(0, 6)],
        // A peer-list page carries a Bluetooth address and a name per record.
        // The page layout is derived from the legacy reader rather than measured
        // on a public device, so the export keeps only its metadata.
        (Direction::Inbound, [0x0b, 0x01]) => return None,
        // The reviewed battery-level and battery-charging reports are one, two
        // or four level bytes and one or two charging flags; no identifier can
        // fit those measured widths. Any other body stays unreviewed.
        (Direction::Inbound, BATTERY_LEVEL_COMMAND) if matches!(body.len(), 1 | 2 | 4) => &[],
        (Direction::Inbound, BATTERY_CHARGING_COMMAND) if matches!(body.len(), 1 | 2) => &[],
        (
            Direction::Outbound,
            STATE_COMMAND
            | IDENTITY_COMMAND
            | BATTERY_LEVEL_COMMAND
            | BATTERY_CHARGING_COMMAND
            | [0x0b, 0x01],
        ) if body.is_empty() => &[],
        (Direction::Inbound, SOUND_MODE_COMMAND) if body.is_empty() => &[],
        (Direction::Outbound, SOUND_MODE_COMMAND)
            if model == Some(ModelDriver::A3954) && SoundModeWrite::decode(body).is_ok() =>
        {
            &[]
        }
        _ => return None,
    };
    let mut sanitized = body.to_vec();
    for &(start, end) in masks {
        sanitized[start..end].fill(0);
    }
    encode_frame_with(framing, frame.direction, frame.command, &sanitized).ok()
}

fn state_identifiers(model: ModelDriver, body: &[u8]) -> Option<&'static [(usize, usize)]> {
    // Use only the measured state layouts cited in core/data/README.md.
    // The dual-state layouts carry their serial at body offsets 16-31. A3944
    // keeps a 15-byte trailing block the legacy parser ignores, so only the
    // complete measured response is a confirmed layout; A3945 documents its full
    // body, and A3948 and A3959 document their full body including padding.
    const DUAL_STATE_SERIAL: (usize, usize) = (16, 32);
    const A3944_DOCUMENTED_LENGTH: usize = 88;
    const A3945_DOCUMENTED_LENGTH: usize = 72;
    const A3948_DOCUMENTED_LENGTH: usize = 88;
    const A3959_DOCUMENTED_LENGTH: usize = 91;
    let fields: &[(usize, usize)] = match model {
        // The captured Q20i state is 61 bytes; the legacy parser reads a
        // 39-byte prefix and the 16-byte serial sits at 7-22.
        ModelDriver::A3004 if body.len() == 61 => &[(7, 23)],
        // The captured Q11i state is 55 bytes; the legacy parser reads a
        // 48-byte prefix and the 16-byte serial sits at 7-22.
        ModelDriver::A3005 if body.len() == 55 => &[(7, 23)],
        // The derived Life 2 Neo state is 34 bytes; the 16-byte serial sits at
        // 17-32 after the battery, equalizer, firmware and before the
        // wearing-detection flag.
        ModelDriver::A3033 if body.len() == 34 => &[(17, 33)],
        // The synthetic A3027/A3030 states are 61 or 62 bytes; the 16-byte serial
        // sits at 44-59.
        ModelDriver::A3027 | ModelDriver::A3030 if matches!(body.len(), 61 | 62) => &[(44, 60)],
        // The A3031 state carries no identifier; its serial is in the separate
        // `01 05` identity response.
        ModelDriver::A3031 if body.len() == 44 => &[],
        ModelDriver::A3062 if body.len() == 95 => &[(7, 23)],
        // The measured A3116 layout: a 36-byte body with the serial at 10–26.
        ModelDriver::A3116 if body.len() == 36 => &[(10, 26)],
        // The paired layouts carry their serial at body offsets 14-29.
        ModelDriver::A3330 if body.len() == 70 => &[(14, 30)],
        ModelDriver::A3388 if body.len() == 66 => &[(14, 30)],
        ModelDriver::A3876 if body.len() == 94 => &[(14, 30)],
        ModelDriver::D1101 if body.len() == 69 => &[(14, 30)],
        ModelDriver::D1301 if body.len() == 150 => {
            // The serial is at body offsets 14-29. The six unidentified bytes
            // that follow have the width of a Bluetooth address, the legacy
            // parser ignores them and the published fixtures zero them, so the
            // export redacts them as well.
            &[(14, 36)]
        }
        ModelDriver::A3944 if body.len() == A3944_DOCUMENTED_LENGTH => &[DUAL_STATE_SERIAL],
        ModelDriver::A3945 if body.len() == A3945_DOCUMENTED_LENGTH => &[DUAL_STATE_SERIAL],
        ModelDriver::A3948 if body.len() == A3948_DOCUMENTED_LENGTH => &[DUAL_STATE_SERIAL],
        ModelDriver::A3947 if body.len() == 159 => &[(16, 32)],
        ModelDriver::A3949 if body.len() == 88 => &[(16, 32)],
        // The Liberty decoders accept one measured body length each and reject
        // a serial from another model, so the trailing decode below makes these
        // masks match decode_confirmed_state exactly.
        ModelDriver::A3953 if body.len() == 158 => &[(16, 32)],
        ModelDriver::A3957 if body.len() == 154 => &[(16, 32)],
        ModelDriver::A3954 if body.len() == 165 && a3954_serial_is_recognized(&body[16..32]) => {
            &[(16, 32), (38, 44)]
        }
        ModelDriver::A3959 if body.len() == A3959_DOCUMENTED_LENGTH => &[DUAL_STATE_SERIAL],
        ModelDriver::A3955 if body.len() == 155 => &[(16, 32)],
        // Both public codes share one measured 152-byte layout; the mask is
        // selected by the confirmed model, not by the body.
        ModelDriver::D1202 | ModelDriver::D1202C if body.len() == 152 => &[(16, 32)],
        _ => return None,
    };
    // The decoder admits only states whose serial names this model, so an
    // A3944-sized body with another model's serial stays metadata-only.
    model.decode_state(body).ok()?;
    Some(fields)
}

fn a3954_serial_is_recognized(serial: &[u8]) -> bool {
    // The published capture uses ASCII zeroes in place of the device serial.
    serial == [b'0'; 16]
        || ((serial.starts_with(b"3954") || serial.starts_with(b"A3954"))
            && serial.iter().all(u8::is_ascii_alphanumeric))
}

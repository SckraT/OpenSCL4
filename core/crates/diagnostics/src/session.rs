//! Read-only diagnostic probes and their session report.
//!
//! A diagnostic run never writes to the device: the catalog below holds the
//! three reviewed read-only requests (`01 01`, `01 03`, `01 04`) and nothing
//! else. The session executes them one by one through the ordinary command
//! queue, so a run is bound to the connection generation it was admitted on.
//!
//! Identifiers are removed before a value can reach the report: a state reply
//! is masked with the same reviewed byte layout the capture uses, a battery or
//! charging reply is kept only in its reviewed short layout, and an answer in
//! any other shape is reported as [`ProbeStatus::Unexpected`] without its
//! bytes. The only free-form text a manifest carries is the optional user
//! note ([`DiagnosticSession::set_note`]): the app never derives it from the
//! device and never adds it to the prefilled issue URL, so a manifest carries
//! the public model code, the typed probe results, the redaction flags and that
//! note.

use std::time::Duration;

use bytes::Bytes;
use openscl4_models::{ModelDriver, STATE_COMMAND};
use openscl4_protocol::{ChecksumKind, DecodeError, Direction, Frame};
use serde::Serialize;

use crate::{CaptureRecord, sanitized_frame};

/// The measured `01 03` battery-level report.
pub const BATTERY_LEVEL_COMMAND: [u8; 2] = [0x01, 0x03];
/// The measured `01 04` battery-charging report.
pub const BATTERY_CHARGING_COMMAND: [u8; 2] = [0x01, 0x04];

/// The schema version of the exported diagnostic manifest.
///
/// Version 2 is the report manifest: it carries the public model code, the
/// optional user note, the typed probe results, the frame count and the
/// redaction flags. Version 1 was the capture-only manifest (`schema_version`
/// and `record_count`) and is not written anymore.
pub const MANIFEST_SCHEMA: u32 = 2;

/// The identity of one read-only diagnostic probe.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum ProbeId {
    /// The full device state (`01 01`).
    State,
    /// The battery level (`01 03`).
    Battery,
    /// The battery-charging flag (`01 04`).
    Charging,
}

impl ProbeId {
    /// The wire command this probe sends. It is always a read-only command.
    pub const fn command(self) -> [u8; 2] {
        match self {
            Self::State => STATE_COMMAND,
            Self::Battery => BATTERY_LEVEL_COMMAND,
            Self::Charging => BATTERY_CHARGING_COMMAND,
        }
    }

    /// The stable lower-case name used by the manifest and the issue URL.
    pub const fn name(self) -> &'static str {
        match self {
            Self::State => "state",
            Self::Battery => "battery",
            Self::Charging => "charging",
        }
    }
}

/// One entry of the fixed diagnostic catalog.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Probe {
    /// Which probe this is.
    pub id: ProbeId,
    /// The read-only command it sends.
    pub command: [u8; 2],
    /// Whether the command is read-only. Every catalog entry is.
    pub read_only: bool,
    /// How long the session waits for the reply.
    pub timeout: Duration,
}

/// The complete probe catalog. Write commands are intentionally absent.
pub const PROBES: [Probe; 3] = [
    Probe {
        id: ProbeId::State,
        command: STATE_COMMAND,
        read_only: true,
        timeout: Duration::from_secs(4),
    },
    Probe {
        id: ProbeId::Battery,
        command: BATTERY_LEVEL_COMMAND,
        read_only: true,
        timeout: Duration::from_secs(3),
    },
    Probe {
        id: ProbeId::Charging,
        command: BATTERY_CHARGING_COMMAND,
        read_only: true,
        timeout: Duration::from_secs(3),
    },
];

/// Returns the catalog entry of one probe.
pub fn probe(id: ProbeId) -> Probe {
    match id {
        ProbeId::State => PROBES[0],
        ProbeId::Battery => PROBES[1],
        ProbeId::Charging => PROBES[2],
    }
}

/// The outcome of one read-only probe.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum ProbeStatus {
    /// A complete reply with a reviewed non-empty layout.
    Ok,
    /// No reply arrived inside the probe's timeout.
    Timeout,
    /// The device acknowledged the request with an empty reply.
    Empty,
    /// A reply or framing error that is not a checksum failure.
    Unexpected,
    /// The reply frame failed its checksum.
    ChecksumError,
}

impl ProbeStatus {
    /// The stable lower-case name used by the manifest and the issue URL.
    pub const fn name(self) -> &'static str {
        match self {
            Self::Ok => "ok",
            Self::Timeout => "timeout",
            Self::Empty => "empty",
            Self::Unexpected => "unexpected",
            Self::ChecksumError => "checksum error",
        }
    }
}

/// One typed probe result, already safe to publish.
///
/// A result is built only through [`ProbeResult::from_reply`],
/// [`ProbeResult::timeout`] or [`ProbeResult::rejected`]; a state reply is
/// masked there, before any caller can see or export it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProbeResult {
    id: ProbeId,
    status: ProbeStatus,
    elapsed_ms: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    response_hex: Option<String>,
}

impl ProbeResult {
    /// Classifies a reply body and publishes only its reviewed, sanitized layout.
    ///
    /// `body` is the payload of the inbound frame carrying the probe's command.
    /// A state reply is masked with the confirmed model's reviewed layout; a
    /// battery or charging reply is kept only in its documented short layout.
    /// Any other shape is [`ProbeStatus::Unexpected`] and its bytes are dropped.
    pub fn from_reply(
        id: ProbeId,
        model: ModelDriver,
        framing: ChecksumKind,
        body: &[u8],
        elapsed: Duration,
    ) -> Self {
        let elapsed_ms = elapsed_millis(elapsed);
        if body.is_empty() {
            return Self {
                id,
                status: ProbeStatus::Empty,
                elapsed_ms,
                response_hex: None,
            };
        }
        let frame = Frame {
            direction: Direction::Inbound,
            command: id.command(),
            body: Bytes::copy_from_slice(body),
        };
        match sanitized_frame(Some(model), framing, &frame) {
            Some(bytes) => Self {
                id,
                status: ProbeStatus::Ok,
                elapsed_ms,
                response_hex: Some(hex(&bytes)),
            },
            // The reply does not match a reviewed layout for this probe, so it
            // is not safe to publish.
            None => Self {
                id,
                status: ProbeStatus::Unexpected,
                elapsed_ms,
                response_hex: None,
            },
        }
    }

    /// A probe whose reply never arrived.
    pub fn timeout(id: ProbeId, elapsed: Duration) -> Self {
        Self {
            id,
            status: ProbeStatus::Timeout,
            elapsed_ms: elapsed_millis(elapsed),
            response_hex: None,
        }
    }

    /// A probe whose reply could not be framed.
    ///
    /// Only a checksum failure becomes [`ProbeStatus::ChecksumError`]; another
    /// framing error is [`ProbeStatus::Unexpected`].
    pub fn rejected(id: ProbeId, error: DecodeError, elapsed: Duration) -> Self {
        let status = match error {
            DecodeError::ChecksumMismatch => ProbeStatus::ChecksumError,
            DecodeError::InvalidPrefix | DecodeError::InvalidLength(_) => ProbeStatus::Unexpected,
        };
        Self {
            id,
            status,
            elapsed_ms: elapsed_millis(elapsed),
            response_hex: None,
        }
    }

    /// Which probe produced this result.
    pub const fn id(&self) -> ProbeId {
        self.id
    }

    /// The typed outcome.
    pub const fn status(&self) -> ProbeStatus {
        self.status
    }

    /// How long the probe waited for its reply.
    pub const fn elapsed_ms(&self) -> u64 {
        self.elapsed_ms
    }

    /// The sanitized reply frame in the space-separated hex form, when the
    /// reply has a reviewed layout.
    pub fn response_hex(&self) -> Option<&str> {
        self.response_hex.as_deref()
    }

    /// Whether this result confirms the connection is readable.
    pub const fn is_ok(&self) -> bool {
        matches!(self.status, ProbeStatus::Ok)
    }
}

/// One completed local diagnostic run: the typed probe results and the
/// sanitized frames captured from the same connection.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DiagnosticSession {
    model: Option<ModelDriver>,
    note: String,
    probes: Vec<ProbeResult>,
    frames: Vec<CaptureRecord>,
}

impl DiagnosticSession {
    /// A report for a connection whose public model code is confirmed.
    pub fn new(model: ModelDriver) -> Self {
        Self {
            model: Some(model),
            note: String::new(),
            probes: Vec::new(),
            frames: Vec::new(),
        }
    }

    /// A report for a capture whose model code is unknown.
    pub fn without_model() -> Self {
        Self {
            model: None,
            note: String::new(),
            probes: Vec::new(),
            frames: Vec::new(),
        }
    }

    /// The optional free-form note the user entered on the diagnostics page.
    ///
    /// It is empty until the page supplies one; the app never fills it from the
    /// device.
    pub fn note(&self) -> &str {
        &self.note
    }

    /// Sets the optional free-form note shown in the review step of #320.
    ///
    /// The note is user text, stored verbatim in the local manifest and escaped
    /// as JSON there. It is not derived from the device, is not redacted, and
    /// never enters the prefilled issue URL; the page tells the user not to
    /// include a serial number, address or personal data. An empty value means
    /// "no note".
    pub fn set_note(&mut self, note: impl Into<String>) {
        self.note = note.into();
    }

    /// Returns this report with the optional free-form note set.
    ///
    /// This is the owning form of [`Self::set_note`] for a report a caller has
    /// just produced, such as the value returned by
    /// `SessionHandle::run_diagnostics_in_generation`.
    #[must_use]
    pub fn with_note(mut self, note: impl Into<String>) -> Self {
        self.set_note(note);
        self
    }

    /// Replaces the captured frames with the sanitized records of the session.
    pub fn set_frames(&mut self, frames: impl IntoIterator<Item = CaptureRecord>) {
        self.frames = frames.into_iter().collect();
    }

    /// Records one probe result and returns the stored copy.
    ///
    /// The result was sanitized when it was built, so the manifest only ever
    /// carries the same bytes this method stores.
    pub fn record_probe(&mut self, result: ProbeResult) -> ProbeResult {
        self.probes.push(result.clone());
        result
    }

    /// The recorded probe results in execution order.
    pub fn probes(&self) -> &[ProbeResult] {
        &self.probes
    }

    /// The confirmed public model code, when it is known.
    pub fn model(&self) -> Option<ModelDriver> {
        self.model
    }

    /// The sanitized capture the report exports.
    pub fn frames(&self) -> &[CaptureRecord] {
        &self.frames
    }

    /// The number of captured frames the report exports.
    pub fn frame_count(&self) -> usize {
        self.frames.len()
    }

    /// The local diagnostic manifest as JSON.
    ///
    /// It carries the schema version, the public model code, the optional user
    /// note, the typed probe results, the frame count and the applied redaction
    /// flags. It contains no serial number or Bluetooth address; the only free
    /// text is the note the user supplied for this report, which is not derived
    /// from the device.
    pub fn manifest_json(&self) -> Result<String, serde_json::Error> {
        #[derive(Serialize)]
        #[serde(rename_all = "camelCase")]
        struct Manifest<'a> {
            schema: u32,
            model: Option<&'a str>,
            note: &'a str,
            probes: &'a [ProbeResult],
            probe_count: usize,
            frame_count: usize,
            redaction: RedactionFlags,
        }

        #[derive(Serialize)]
        #[serde(rename_all = "camelCase")]
        struct RedactionFlags {
            serials: bool,
            addresses: bool,
            unreviewed_responses: bool,
        }

        serde_json::to_string_pretty(&Manifest {
            schema: MANIFEST_SCHEMA,
            model: self.model.map(ModelDriver::code),
            note: &self.note,
            probes: &self.probes,
            probe_count: self.probes.len(),
            frame_count: self.frames.len(),
            redaction: RedactionFlags {
                serials: true,
                addresses: true,
                unreviewed_responses: true,
            },
        })
    }

    /// The prefilled issue URL for this report.
    ///
    /// It is built from the public model code and the typed probe statuses
    /// only; no serial number, address, reply byte or user text — including the
    /// optional note — is included. Nothing is sent or opened by this function:
    /// the caller opens the URL only after an explicit user action.
    pub fn issue_url(&self) -> String {
        let model = self.model.map_or("unknown", ModelDriver::code);
        let title = format!("[device-diagnostics] {model}: probe capture");
        let mut body = format!("Device: {model}\n\nProbe results:\n");
        for result in &self.probes {
            body.push_str(&format!(
                "- {}: {} ({} ms)\n",
                result.id.name(),
                result.status.name(),
                result.elapsed_ms
            ));
        }
        body.push_str("\nThe diagnostics ZIP is attached by hand; the app does not upload it.");
        format!(
            "https://github.com/SckraT/OpenSCL4/issues/new?title={}&body={}",
            percent_encode(&title),
            percent_encode(&body)
        )
    }
}

fn elapsed_millis(elapsed: Duration) -> u64 {
    u64::try_from(elapsed.as_millis()).unwrap_or(u64::MAX)
}

/// The space-separated uppercase hex form the manifest publishes.
fn hex(bytes: &[u8]) -> String {
    use std::fmt::Write;
    let mut out = String::with_capacity(bytes.len() * 3);
    for byte in bytes {
        write!(&mut out, "{byte:02X} ").expect("writing to a String cannot fail");
    }
    out.pop();
    out
}

fn percent_encode(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for byte in text.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(byte as char);
            }
            b' ' => out.push_str("%20"),
            b'\n' => out.push_str("%0A"),
            other => out.push_str(&format!("%{other:02X}")),
        }
    }
    out
}

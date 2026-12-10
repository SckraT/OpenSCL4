use std::{
    io::{self, Write},
    path::Path,
};

use openscl4_protocol::{DecodeError, Direction};
use serde::Serialize;
use tempfile::NamedTempFile;
use thiserror::Error;
use zip::{CompressionMethod, ZipWriter, result::ZipError, write::SimpleFileOptions};

use crate::{CaptureOutcome, CaptureRecord, DiagnosticSession};

/// The artifact entries of one diagnostic archive.
pub const MANIFEST_ENTRY: &str = "manifest.json";
/// The sanitized captured frames, one JSON record per line.
pub const FRAMES_ENTRY: &str = "frames.jsonl";
/// The note that explains what the archive contains and what is redacted.
pub const README_ENTRY: &str = "README.txt";

/// A local diagnostic archive could not be written.
#[derive(Debug, Error)]
pub enum ExportError {
    /// Creating, syncing or replacing the file failed.
    #[error("diagnostic archive I/O failed")]
    Io(#[from] io::Error),
    /// The ZIP entries could not be written or finalized.
    #[error("could not write diagnostic ZIP")]
    Zip(#[from] ZipError),
    /// A diagnostic entry could not be serialized.
    #[error("could not serialize diagnostic metadata")]
    Json(#[from] serde_json::Error),
}

impl DiagnosticSession {
    /// Builds the diagnostic ZIP in memory.
    ///
    /// `manifest.json` carries the report metadata, `frames.jsonl` the
    /// sanitized capture records and `README.txt` explains the contents. The
    /// manifest includes the optional user note when the page set one. The
    /// function performs no I/O, so a caller can run it inside
    /// `spawn_blocking` and write the returned bytes where the user chose.
    pub fn export_zip(&self) -> Result<Vec<u8>, ExportError> {
        let mut cursor = io::Cursor::new(Vec::new());
        {
            let mut archive = ZipWriter::new(&mut cursor);
            let options =
                SimpleFileOptions::default().compression_method(CompressionMethod::Stored);

            archive.start_file(MANIFEST_ENTRY, options)?;
            archive.write_all(self.manifest_json()?.as_bytes())?;

            archive.start_file(FRAMES_ENTRY, options)?;
            for record in self.frames() {
                serde_json::to_writer(&mut archive, &ArchiveRecord::from(record))?;
                archive.write_all(b"\n")?;
            }

            archive.start_file(README_ENTRY, options)?;
            archive.write_all(readme().as_bytes())?;
            archive.finish()?;
        }
        Ok(cursor.into_inner())
    }
}

/// Writes a local ZIP of one diagnostic report.
///
/// An existing archive is replaced only after the complete ZIP has been built
/// and synced, so a failed export never truncates the destination. This
/// function blocks on filesystem I/O; run it outside the transport loop, for
/// example through [`crate::DiagnosticSession::export_zip`] and
/// `spawn_blocking`. The archive stays on the machine: nothing here uploads or
/// sends it.
pub fn export_zip(destination: &Path, session: &DiagnosticSession) -> Result<(), ExportError> {
    let parent = destination
        .parent()
        .filter(|path| !path.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let bytes = session.export_zip()?;
    let mut temporary = NamedTempFile::new_in(parent)?;
    temporary.write_all(&bytes)?;
    temporary.as_file().sync_all()?;
    temporary
        .persist(destination)
        .map_err(|error| error.error)?;
    Ok(())
}

/// Explains the archive contents and the redaction contract.
pub fn readme() -> String {
    [
        "OpenSCL4 device diagnostics",
        "",
        "This archive was written locally by OpenSCL4. The app never uploads it and",
        "never attaches it to an issue by itself; attaching it is a deliberate user",
        "action.",
        "",
        "Contents:",
        "- manifest.json: schema version, public model code, the optional note the",
        "  user typed, typed probe results, frame count and the redaction flags",
        "  that were applied;",
        "- frames.jsonl: the captured exchange; only frames with a reviewed layout",
        "  keep their bytes, every other record is metadata only;",
        "- README.txt: this file.",
        "",
        "Redaction: device and case serial numbers are masked before the manifest or",
        "the frames are written, Bluetooth addresses are removed, and a probe reply",
        "whose layout has not been reviewed is recorded without its bytes. The",
        "optional note is the user's own text and is kept verbatim: do not type a",
        "serial number, Bluetooth address or personal data into it. Review the",
        "archive before sharing it publicly, and attach it to the issue by hand.",
    ]
    .join("\n")
}

#[derive(Serialize)]
struct ArchiveRecord {
    elapsed_millis: u128,
    direction: &'static str,
    length: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    command: Option<[u8; 2]>,
    #[serde(flatten)]
    outcome: ArchiveOutcome,
    #[serde(skip_serializing_if = "Option::is_none")]
    frame_hex: Option<String>,
}

impl From<&CaptureRecord> for ArchiveRecord {
    fn from(record: &CaptureRecord) -> Self {
        let metadata = record.metadata;
        Self {
            elapsed_millis: metadata.elapsed.as_millis(),
            direction: match metadata.direction {
                Direction::Inbound => "inbound",
                Direction::Outbound => "outbound",
            },
            length: metadata.length,
            command: metadata.command,
            outcome: match metadata.outcome {
                CaptureOutcome::Sanitized => ArchiveOutcome::Sanitized,
                CaptureOutcome::MetadataOnly => ArchiveOutcome::MetadataOnly,
                CaptureOutcome::Incomplete => ArchiveOutcome::Incomplete,
                CaptureOutcome::Rejected(error) => ArchiveOutcome::Rejected {
                    error: match error {
                        DecodeError::InvalidPrefix => "invalid_prefix",
                        DecodeError::InvalidLength(_) => "invalid_length",
                        DecodeError::ChecksumMismatch => "checksum_mismatch",
                    },
                },
            },
            frame_hex: record.frame_bytes().map(hex::encode),
        }
    }
}

#[derive(Serialize)]
#[serde(tag = "outcome", rename_all = "snake_case")]
enum ArchiveOutcome {
    Sanitized,
    MetadataOnly,
    Incomplete,
    Rejected { error: &'static str },
}

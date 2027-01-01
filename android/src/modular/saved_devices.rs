//! UniFFI bridge over the shared saved-device catalog.
//!
//! Android resolves the active database before constructing the catalog. Direct
//! path-based reads never create or migrate a database; the first `add` or
//! `initialize` migrates an older database.
//! Errors carry no address, serialized record or raw message, so Kotlin may
//! map and log them.
//!
//! Calls are synchronous on the Kotlin side; Kotlin dispatches them to an I/O
//! thread. The object keeps one lazily created Tokio runtime for the store's
//! blocking database operations, like the modular session service.

#![forbid(unsafe_code)]

use std::{
    path::PathBuf,
    sync::{Arc, Mutex, MutexGuard, PoisonError},
};

use openscl4_lib::storage::{SavedDevicesError, SavedDevicesStore};
use tokio::runtime::Runtime;

use crate::serializable;

/// Typed failure of one saved-device catalog operation.
///
/// The variants carry no device identifier, address or raw message.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error, uniffi::Error)]
pub enum ModularSavedDevicesError {
    /// No saved record exists for the requested address.
    #[error("saved device not found")]
    NotFound,
    /// The record passed to an update names a different address than the target it would change.
    #[error("saved device target does not match the record address")]
    TargetMismatch,
    /// The existing database does not have the schema version this build expects and was left unmodified.
    #[error("saved device database schema is not the current version")]
    UnmigratedSchema,
    /// The database file does not exist, so initialization has nothing to migrate.
    #[error("saved device database does not exist")]
    MissingDatabase,
    /// The database could not be read or written.
    #[error("saved device storage failed")]
    Storage,
    /// The blocking database operation did not complete.
    #[error("saved device storage task failed")]
    TaskFailed,
    /// The database runtime could not be started.
    #[error("saved device runtime unavailable")]
    RuntimeUnavailable,
}

impl From<SavedDevicesError> for ModularSavedDevicesError {
    fn from(error: SavedDevicesError) -> Self {
        match error {
            SavedDevicesError::NotFound => Self::NotFound,
            SavedDevicesError::TargetMismatch => Self::TargetMismatch,
            SavedDevicesError::UnmigratedSchema => Self::UnmigratedSchema,
            SavedDevicesError::MissingDatabase => Self::MissingDatabase,
            SavedDevicesError::Storage(_) => Self::Storage,
            SavedDevicesError::TaskFailed => Self::TaskFailed,
        }
    }
}

/// Shared saved-device catalog over the legacy SQLite database.
#[derive(uniffi::Object)]
pub struct ModularSavedDevices {
    store: SavedDevicesStore,
    runtime: Mutex<Option<Arc<Runtime>>>,
}

#[uniffi::export]
impl ModularSavedDevices {
    /// Selects the SQLite database that keeps the saved devices.
    ///
    /// The database is not opened, created or migrated until an operation needs it.
    #[uniffi::constructor]
    pub fn new(path: String) -> Arc<Self> {
        Arc::new(Self {
            store: SavedDevicesStore::new(PathBuf::from(path)),
            runtime: Mutex::new(None),
        })
    }

    /// Returns every readable saved record in the legacy storage order.
    ///
    /// A missing database reads as an empty list without creating the file; an
    /// existing database without the current schema is `UnmigratedSchema` and
    /// is left untouched.
    pub fn list(&self) -> Result<Vec<serializable::PairedDevice>, ModularSavedDevicesError> {
        let runtime = self.runtime()?;
        let devices = runtime.block_on(self.store.list())?;
        Ok(devices
            .into_iter()
            .map(serializable::PairedDevice)
            .collect())
    }

    /// Returns the saved record of an address, or `None` when the database or record is missing.
    ///
    /// A missing database is not created; an existing database without the current schema is
    /// `UnmigratedSchema` and is left untouched.
    pub fn get(
        &self,
        mac_address: serializable::MacAddr6,
    ) -> Result<Option<serializable::PairedDevice>, ModularSavedDevicesError> {
        let runtime = self.runtime()?;
        let device = runtime.block_on(self.store.get(mac_address.0))?;
        Ok(device.map(serializable::PairedDevice))
    }

    /// Saves a record, replacing an existing record of the same address as the legacy pair does.
    ///
    /// A missing database and its directory are created and migrated here, on the first write.
    pub fn add(
        &self,
        paired_device: serializable::PairedDevice,
    ) -> Result<(), ModularSavedDevicesError> {
        let runtime = self.runtime()?;
        runtime.block_on(self.store.add(paired_device.0))?;
        Ok(())
    }

    /// Changes the model and demonstration flag of the record at `target`.
    ///
    /// The record must name the same address and must already exist.
    pub fn update(
        &self,
        target: serializable::MacAddr6,
        paired_device: serializable::PairedDevice,
    ) -> Result<(), ModularSavedDevicesError> {
        let runtime = self.runtime()?;
        runtime.block_on(self.store.update(target.0, paired_device.0))?;
        Ok(())
    }

    /// Removes the saved record of an address.
    ///
    /// Only the `paired_device` row is removed: profiles and quick presets are keyed by model and stay.
    pub fn remove(
        &self,
        mac_address: serializable::MacAddr6,
    ) -> Result<(), ModularSavedDevicesError> {
        let runtime = self.runtime()?;
        runtime.block_on(self.store.remove(mac_address.0))?;
        Ok(())
    }

    /// Migrates an existing database to the current schema without creating a missing one or a record.
    ///
    /// A missing database returns `MissingDatabase` and creates nothing, including its directory.
    pub fn initialize(&self) -> Result<(), ModularSavedDevicesError> {
        let runtime = self.runtime()?;
        runtime.block_on(self.store.initialize())?;
        Ok(())
    }
}

impl ModularSavedDevices {
    fn runtime(&self) -> Result<Arc<Runtime>, ModularSavedDevicesError> {
        let mut guard = lock(&self.runtime);
        if let Some(runtime) = guard.as_ref() {
            return Ok(Arc::clone(runtime));
        }
        let runtime = Arc::new(
            tokio::runtime::Builder::new_multi_thread()
                .worker_threads(2)
                .enable_all()
                .thread_name("openscl4-saved-devices")
                .build()
                .map_err(|_| ModularSavedDevicesError::RuntimeUnavailable)?,
        );
        *guard = Some(Arc::clone(&runtime));
        Ok(runtime)
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The one active SQLite path; a migrated file also supplies the legacy profile import.
#[derive(uniffi::Record)]
pub struct AndroidDatabaseLocation {
    pub path: String,
    pub legacy_profiles: bool,
}

#[derive(Debug, thiserror::Error, uniffi::Error)]
pub enum AndroidDatabaseMigrationError {
    #[error("multiple saved-device databases require a choice")]
    Ambiguous,
    #[error("invalid saved-device database")]
    InvalidDatabase,
    #[error("saved-device database I/O failed")]
    Io,
}

impl From<openscl4_lib::storage::AndroidDatabaseError> for AndroidDatabaseMigrationError {
    fn from(error: openscl4_lib::storage::AndroidDatabaseError) -> Self {
        use openscl4_lib::storage::AndroidDatabaseError;
        match error {
            AndroidDatabaseError::Ambiguous => Self::Ambiguous,
            AndroidDatabaseError::InvalidDatabase | AndroidDatabaseError::Sqlite(_) => {
                Self::InvalidDatabase
            }
            AndroidDatabaseError::Io(_) => Self::Io,
        }
    }
}

impl TryFrom<openscl4_lib::storage::AndroidDatabaseSelection> for AndroidDatabaseLocation {
    type Error = AndroidDatabaseMigrationError;

    fn try_from(
        selected: openscl4_lib::storage::AndroidDatabaseSelection,
    ) -> Result<Self, Self::Error> {
        Ok(Self {
            path: selected
                .path
                .into_os_string()
                .into_string()
                .map_err(|_| AndroidDatabaseMigrationError::Io)?,
            legacy_profiles: selected.legacy_profiles,
        })
    }
}

/// The validated candidate as shown in the recovery dialog, with an opaque stale-choice check.
#[derive(uniffi::Record)]
pub struct AndroidDatabaseRecoveryCandidate {
    pub legacy_filename: bool,
    pub name: String,
    pub devices: u64,
    pub profiles: u64,
    pub presets: u64,
    pub fingerprint: u64,
}

#[uniffi::export]
pub fn list_android_database_candidates(
    data_dir: String,
) -> Result<Vec<AndroidDatabaseRecoveryCandidate>, AndroidDatabaseMigrationError> {
    Ok(
        openscl4_lib::storage::android_database_candidates(std::path::Path::new(&data_dir))?
            .into_iter()
            .map(|candidate| AndroidDatabaseRecoveryCandidate {
                legacy_filename: candidate.has_legacy_filename(),
                name: candidate.name,
                devices: candidate.devices,
                profiles: candidate.profiles,
                presets: candidate.presets,
                fingerprint: candidate.fingerprint,
            })
            .collect(),
    )
}

#[uniffi::export]
pub fn recover_android_database(
    data_dir: String,
    choice: AndroidDatabaseRecoveryCandidate,
) -> Result<AndroidDatabaseLocation, AndroidDatabaseMigrationError> {
    let choice = openscl4_lib::storage::AndroidDatabaseCandidate {
        name: choice.name,
        devices: choice.devices,
        profiles: choice.profiles,
        presets: choice.presets,
        fingerprint: choice.fingerprint,
    };
    openscl4_lib::storage::recover_android_database(std::path::Path::new(&data_dir), &choice)?
        .try_into()
}

/// Runs before the catalog or profile import opens SQLite, off the UI thread.
#[uniffi::export]
pub fn resolve_android_database(
    data_dir: String,
) -> Result<AndroidDatabaseLocation, AndroidDatabaseMigrationError> {
    openscl4_lib::storage::select_android_database(std::path::Path::new(&data_dir))?.try_into()
}

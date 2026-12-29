//! Saved equalizer profiles of the connected model.
//!
//! The profiles are client-side data, not device settings: the local database
//! keeps one named visible curve per model. Applying a saved profile and adding
//! the current curve are device writes or local saves respectively; the catalog
//! treats them as one `customEqualizerProfile` setting, like the former driver
//! registration did.
//!
//! The storage key is the model the session confirmed, mapped to the legacy
//! [`DeviceModel`] the database uses. The saved record is only the selection:
//! a device whose discovered service UUID confirms another public code of the
//! same family reads and writes the profiles of the confirmed code.

use std::path::{Path, PathBuf};

use openscq30_lib::{
    DeviceModel,
    storage::{Error as StorageError, OpenSCQ30Database},
};

/// Why the saved equalizer profiles could not be read or written.
///
/// The variants stay typed so the CLI can report a profile-storage failure
/// separately from a device refusal or an unconfirmed write.
#[derive(Debug, thiserror::Error)]
pub enum ProfileStorageError {
    /// The local database could not be opened.
    #[error("failed to open the local database: {0}")]
    Open(String),
    /// A stored row could not be decoded.
    #[error("failed to read the saved equalizer profiles: {0}")]
    Read(StorageError),
    /// One profile could not be saved.
    #[error("failed to save the equalizer profile: {0}")]
    Save(StorageError),
    /// One profile could not be deleted.
    #[error("failed to delete the equalizer profile: {0}")]
    Delete(StorageError),
    /// An import document could not be stored.
    #[error("failed to import the equalizer profiles: {0}")]
    Import(StorageError),
}

/// The saved equalizer profiles of one model.
pub struct LocalProfiles {
    database: OpenSCQ30Database,
    model: DeviceModel,
}

impl LocalProfiles {
    /// Opens the local profile storage at the shared CLI database path.
    pub async fn open(model: DeviceModel) -> Result<Self, ProfileStorageError> {
        let path =
            crate::database_path().map_err(|error| ProfileStorageError::Open(error.to_string()))?;
        Self::open_at(model, &path).await
    }

    /// Opens the local profile storage of one model at an explicit database path.
    pub async fn open_at(model: DeviceModel, path: &Path) -> Result<Self, ProfileStorageError> {
        let database = OpenSCQ30Database::new_file(PathBuf::from(path))
            .await
            .map_err(|error| ProfileStorageError::Open(error.to_string()))?;
        Ok(Self { database, model })
    }

    /// Returns every saved profile of the model, in storage order.
    ///
    /// An unreadable stored row is a typed error, never an empty list: the
    /// caller decides whether the command can run without the profiles.
    pub async fn load(&self) -> Result<Vec<(String, Vec<i16>)>, ProfileStorageError> {
        self.database
            .fetch_all_equalizer_profiles(self.model)
            .await
            .map_err(ProfileStorageError::Read)
    }

    /// Saves one profile, replacing a profile of the same name.
    pub async fn upsert(&self, name: String, values: Vec<i16>) -> Result<(), ProfileStorageError> {
        self.database
            .upsert_equalizer_profile(self.model, name, values)
            .await
            .map_err(ProfileStorageError::Save)
    }

    /// Deletes one profile by name.
    pub async fn delete(&self, name: String) -> Result<(), ProfileStorageError> {
        self.database
            .delete_equalizer_profile(self.model, name)
            .await
            .map_err(ProfileStorageError::Delete)
    }

    /// Saves every validated profile of an import document.
    pub async fn bulk_upsert(
        &self,
        profiles: Vec<(String, Vec<i16>)>,
    ) -> Result<(), ProfileStorageError> {
        self.database
            .upsert_equalizer_profiles(self.model, profiles)
            .await
            .map_err(ProfileStorageError::Import)
    }
}

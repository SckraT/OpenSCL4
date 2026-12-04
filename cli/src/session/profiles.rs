//! Saved equalizer profiles of the selected model.
//!
//! The profiles are client-side data, not device settings: the local database
//! keeps one named visible curve per model. Applying a saved profile and adding
//! the current curve are device writes or local saves respectively; the catalog
//! treats them as one `customEqualizerProfile` setting, like the former driver
//! registration did.

use anyhow::anyhow;
use openscq30_lib::{DeviceModel, storage::OpenSCQ30Database};

/// The saved equalizer profiles of one model.
pub struct LocalProfiles {
    database: OpenSCQ30Database,
    model: DeviceModel,
}

impl LocalProfiles {
    /// Opens the local profile storage at the shared CLI database path.
    pub async fn open(model: DeviceModel) -> anyhow::Result<Self> {
        let database = OpenSCQ30Database::new_file(crate::database_path()?)
            .await
            .map_err(|error| anyhow!("failed to open the local database: {error}"))?;
        Ok(Self { database, model })
    }

    /// Returns every saved profile of the model, in storage order.
    pub async fn load(&self) -> anyhow::Result<Vec<(String, Vec<i16>)>> {
        self.database
            .fetch_all_equalizer_profiles(self.model)
            .await
            .map_err(|error| anyhow!("failed to read the saved equalizer profiles: {error}"))
    }

    /// Saves one profile, replacing a profile of the same name.
    pub async fn upsert(&self, name: String, values: Vec<i16>) -> anyhow::Result<()> {
        self.database
            .upsert_equalizer_profile(self.model, name, values)
            .await
            .map_err(|error| anyhow!("failed to save the equalizer profile: {error}"))
    }

    /// Deletes one profile by name.
    pub async fn delete(&self, name: String) -> anyhow::Result<()> {
        self.database
            .delete_equalizer_profile(self.model, name)
            .await
            .map_err(|error| anyhow!("failed to delete the equalizer profile: {error}"))
    }

    /// Saves every validated profile of an import document.
    pub async fn bulk_upsert(&self, profiles: Vec<(String, Vec<i16>)>) -> anyhow::Result<()> {
        self.database
            .upsert_equalizer_profiles(self.model, profiles)
            .await
            .map_err(|error| anyhow!("failed to import the equalizer profiles: {error}"))
    }
}

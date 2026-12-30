//! Saving, selecting and opening a device through the modular session.
//!
//! The connection, state read and every confirmed write run through
//! [`openscl4_session::SessionHandle`], the same session the scenario uses. The
//! legacy sqlite database keeps only the choice of a saved device: its model
//! and whether it is a demonstration device. Nothing on the session path reads
//! settings through the former protocol layer.

pub mod execute;
pub mod profiles;

use std::str::FromStr;

use macaddr::MacAddr6;
use openscl4_session::{
    ConnectionState, DeviceState, ModelDriver, SessionError, SessionHandle, SessionRunner,
    UnidentifiedReason, UnidentifiedState, registry,
};
use openscl4_transport::{ConnectTarget, RedactedMac, TransportError};
use openscq30_lib::{DeviceModel, storage::SavedDevicesStore};

use crate::virtual_device;

pub use profiles::LocalProfiles;

/// One saved device selected by its address.
#[derive(Clone, Copy)]
pub struct SavedDevice {
    mac: MacAddr6,
    model: DeviceModel,
    is_demo: bool,
}

impl SavedDevice {
    pub const fn new(mac: MacAddr6, model: DeviceModel, is_demo: bool) -> Self {
        Self {
            mac,
            model,
            is_demo,
        }
    }

    /// The public model code, which is the only device identifier a report
    /// shows.
    pub fn model_code(&self) -> &'static str {
        self.model.into()
    }

    /// Maps the saved model to a modular driver.
    ///
    /// A model with no modular driver cannot be opened through the session, so
    /// it is a typed selection error rather than a silent fallback to the
    /// former protocol layer.
    pub fn driver(&self) -> Result<ModelDriver, SessionOpenError> {
        let code: &'static str = self.model.into();
        let code = code
            .strip_prefix("Soundcore")
            .ok_or(SessionOpenError::UnsupportedModel)?;
        registry::by_code(code).ok_or(SessionOpenError::UnsupportedModel)
    }

    fn target(self, driver: ModelDriver) -> ConnectTarget {
        ConnectTarget {
            mac: RedactedMac::from_octets(self.mac.into_array()),
            service: registry::service_id(driver),
        }
    }

    /// The session target of a physical link.
    ///
    /// Only the RFCOMM service UUID discovered on the connected device may set
    /// the model hint. The saved record's code stays a selection: the D1202
    /// family reports one serial for both public codes and must stay read-only
    /// when discovery finds no distinguishing UUID, even when the record names
    /// one of them.
    pub fn physical_target(self, discovered_service: Option<[u8; 16]>) -> ConnectTarget {
        ConnectTarget {
            mac: RedactedMac::from_octets(self.mac.into_array()),
            service: discovered_service,
        }
    }
}

impl std::fmt::Debug for SavedDevice {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // The address stays out of logs and error chains.
        f.debug_struct("SavedDevice")
            .field("model", &self.model_code())
            .field("is_demo", &self.is_demo)
            .finish_non_exhaustive()
    }
}

/// Why a saved device could not be opened.
#[derive(Debug)]
pub enum SessionOpenError {
    /// The saved model has no driver in the modular core.
    UnsupportedModel,
    /// The model is only served by the demonstration transport on another host.
    // The variant is only constructed off Windows and Linux.
    #[allow(dead_code)]
    PlatformUnsupported,
    /// The session could not identify or validate the device state.
    ReadOnly(UnidentifiedStateError),
    /// Opening the link or synchronizing it failed.
    Session(SessionError),
    /// A Bluetooth link could not be opened.
    Transport(TransportError),
}

impl std::fmt::Display for SessionOpenError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::UnsupportedModel => f.write_str("the saved model has no modular device driver"),
            Self::PlatformUnsupported => {
                f.write_str("the selected device is not available on this platform")
            }
            Self::ReadOnly(error) => error.fmt(f),
            Self::Session(error) => error.fmt(f),
            Self::Transport(error) => error.fmt(f),
        }
    }
}

impl std::error::Error for SessionOpenError {}

impl From<SessionError> for SessionOpenError {
    fn from(error: SessionError) -> Self {
        Self::Session(error)
    }
}

impl From<TransportError> for SessionOpenError {
    fn from(error: TransportError) -> Self {
        Self::Transport(error)
    }
}

/// The safe cause of a read-only connection.
#[derive(Clone, Copy, Debug)]
pub struct UnidentifiedStateError(pub UnidentifiedState);

impl std::fmt::Display for UnidentifiedStateError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let reason = match self.0.reason {
            UnidentifiedReason::UnknownIdentity => "unknown identity",
            UnidentifiedReason::AmbiguousModel => "ambiguous model",
            UnidentifiedReason::IncompatibleState => "incompatible state",
        };
        match self.0.model {
            Some(model) => write!(
                f,
                "device is read-only: {} reports an unrecognized state ({reason})",
                model.code()
            ),
            None => write!(
                f,
                "device is read-only: its identity is not recognized ({reason})"
            ),
        }
    }
}

impl std::error::Error for UnidentifiedStateError {}

/// Finds one saved device by its address.
///
/// An existing older database is migrated before the lookup; a missing database is not created
/// and reads as no saved device. The error names no address: the caller selected it.
pub async fn saved_device(store: &SavedDevicesStore, mac: MacAddr6) -> anyhow::Result<SavedDevice> {
    crate::prepare_saved_devices(store).await?;
    let saved = store.get(mac).await?;
    let saved = saved.ok_or_else(|| anyhow::anyhow!("the selected device is not saved"))?;
    Ok(SavedDevice::new(
        saved.mac_address,
        saved.model,
        saved.is_demo,
    ))
}

/// Opens a session for a saved device.
pub async fn start(device: SavedDevice) -> Result<SessionHandle, SessionOpenError> {
    let driver = device.driver()?;
    if device.is_demo {
        Ok(virtual_device::start(driver, device.target(driver)))
    } else {
        start_bluetooth(device).await
    }
}

#[cfg(windows)]
async fn start_bluetooth(device: SavedDevice) -> Result<SessionHandle, SessionOpenError> {
    use openscl4_transport_windows::{WindowsRfcommTransport, connected_target_by_address};

    let discovered = connected_target_by_address(device.physical_target(None).mac).await?;
    // The UUID of the RFCOMM profile actually found selects the public code;
    // the saved model code never overrides the discovered metadata.
    let target = device.physical_target(discovered.service);
    Ok(SessionRunner::start(WindowsRfcommTransport, target))
}

#[cfg(target_os = "linux")]
async fn start_bluetooth(device: SavedDevice) -> Result<SessionHandle, SessionOpenError> {
    use openscl4_transport_bluez::BluezRfcommTransport;

    let (provider, target) =
        BluezRfcommTransport::for_connected_address(device.physical_target(None).mac).await?;
    Ok(SessionRunner::start(provider, target))
}

#[cfg(not(any(windows, target_os = "linux")))]
async fn start_bluetooth(_device: SavedDevice) -> Result<SessionHandle, SessionOpenError> {
    Err(SessionOpenError::PlatformUnsupported)
}

/// Waits for the first confirmed state of an opened session.
///
/// A device the session cannot identify stays read-only and is reported with a
/// typed error; it is never presented as a confirmed snapshot.
pub async fn confirmed_state(handle: &SessionHandle) -> Result<DeviceState, SessionOpenError> {
    let view = handle.confirmed_view().await?;
    match view.connection {
        ConnectionState::Ready(state) => Ok(state),
        ConnectionState::Unidentified(state) => {
            Err(SessionOpenError::ReadOnly(UnidentifiedStateError(state)))
        }
        _ => Err(SessionOpenError::Session(SessionError::Closed)),
    }
}

/// Maps a confirmed modular model to the legacy storage model.
///
/// The saved record is only the selection. A device whose discovered service
/// UUID confirms another public code of the same family (for example D1202C
/// over a saved D1202) must read and write the profiles of the confirmed code,
/// exactly as the former client keyed them by the device it actually opened.
pub fn storage_model(model: ModelDriver) -> Result<DeviceModel, SessionOpenError> {
    let code = format!("Soundcore{}", model.code());
    DeviceModel::from_str(&code).map_err(|_| SessionOpenError::UnsupportedModel)
}

/// Opens the saved equalizer profiles of the confirmed modular model.
pub async fn local_profiles(model: ModelDriver) -> anyhow::Result<LocalProfiles> {
    let model = storage_model(model)?;
    LocalProfiles::open(model).await.map_err(Into::into)
}

#[cfg(test)]
mod tests {
    use macaddr::MacAddr6;
    use openscl4_models::{D1202_SERVICE_ID, D1202C_SERVICE_ID};
    use openscq30_lib::storage::{PairedDevice, SavedDevicesStore};

    use super::*;

    #[test]
    fn every_public_driver_selects_its_own_stored_profile_model() {
        let models = openscq30_lib::available_models();
        assert_eq!(40, models.len());
        for expected in models {
            let code = openscq30_lib::model_code(expected);
            let driver = registry::by_code(code).expect("a public model has a driver");
            assert_eq!(
                storage_model(driver).expect("stored model"),
                expected,
                "{code}"
            );
            assert_eq!(
                openscq30_lib::storage::stored_model_code(expected.as_ref()),
                code
            );
        }
    }

    fn record(mac: [u8; 6], model: DeviceModel, is_demo: bool) -> PairedDevice {
        PairedDevice {
            mac_address: MacAddr6::from(mac),
            model,
            is_demo,
        }
    }

    #[tokio::test]
    async fn a_removed_record_never_selects_another_saved_device() {
        let directory = tempfile::tempdir().expect("temporary directory");
        let path = directory.path().join("database.sqlite");
        let store = SavedDevicesStore::new(&path);
        store
            .add(record(
                [2, 0, 0, 0, 0, 2],
                DeviceModel::SoundcoreA3953,
                true,
            ))
            .await
            .expect("save the neighbor");

        let error = saved_device(&store, MacAddr6::from([2, 0, 0, 0, 0, 1]))
            .await
            .expect_err("a removed target must not select the neighbor");
        assert!(error.to_string().contains("not saved"), "{error}");
        assert_eq!(store.list().await.expect("list the records").len(), 1);
    }

    #[tokio::test]
    async fn a_replaced_record_selects_the_changed_model() {
        let directory = tempfile::tempdir().expect("temporary directory");
        let path = directory.path().join("database.sqlite");
        let store = SavedDevicesStore::new(&path);
        let mac = [2, 0, 0, 0, 0, 1];
        store
            .add(record(mac, DeviceModel::SoundcoreA3954, true))
            .await
            .expect("save the first model");
        let saved = saved_device(&store, MacAddr6::from(mac))
            .await
            .expect("select the saved record");
        assert_eq!(
            saved.driver().expect("a supported driver"),
            ModelDriver::A3954
        );

        store
            .add(record(mac, DeviceModel::SoundcoreA3953, true))
            .await
            .expect("replace the model of the same address");
        let saved = saved_device(&store, MacAddr6::from(mac))
            .await
            .expect("select the replaced record");
        assert_eq!(saved.model_code(), "SoundcoreA3953");
        assert_eq!(
            saved.driver().expect("a supported driver"),
            ModelDriver::A3953
        );
    }

    #[tokio::test]
    async fn a_missing_database_is_not_created_by_the_lookup() {
        let directory = tempfile::tempdir().expect("temporary directory");
        let path = directory.path().join("nested").join("database.sqlite");
        let store = SavedDevicesStore::new(&path);

        let error = saved_device(&store, MacAddr6::from([2, 0, 0, 0, 0, 1]))
            .await
            .expect_err("a missing database has no saved device");
        assert!(error.to_string().contains("not saved"), "{error}");
        assert!(!path.exists(), "the lookup must not create the database");
        assert!(
            !path.parent().expect("database parent").exists(),
            "the lookup must not create the database directory"
        );
    }

    fn saved(model: DeviceModel) -> SavedDevice {
        SavedDevice::new(MacAddr6::new(0, 0, 0, 0, 0, 1), model, false)
    }

    #[test]
    fn a_discovered_d1202c_uuid_selects_the_family_code_over_the_saved_record() {
        // The record names the P31i but discovery found the R60i NC profile:
        // the session must be told the code the profile actually names.
        let target = saved(DeviceModel::SoundcoreD1202).physical_target(Some(D1202C_SERVICE_ID));
        assert_eq!(target.service, Some(D1202C_SERVICE_ID));
        assert_eq!(
            target.service.as_ref().and_then(registry::identify_service),
            Some(ModelDriver::D1202C)
        );
        assert_ne!(
            target.service.as_ref().and_then(registry::identify_service),
            registry::identify_service(&D1202_SERVICE_ID)
        );
    }

    #[test]
    fn a_family_record_without_discovered_metadata_stays_ambiguous() {
        let target = saved(DeviceModel::SoundcoreD1202).physical_target(None);
        assert_eq!(target.service, None);
        // Without a distinguishing UUID the session cannot select a public code
        // and keeps the D1202 family read-only.
        assert_eq!(
            target.service.as_ref().and_then(registry::identify_service),
            None
        );
    }

    #[tokio::test]
    async fn profiles_are_keyed_by_the_confirmed_model_not_the_saved_record() {
        use openscl4_transport_mock::VirtualD1202C;

        let directory = tempfile::tempdir().expect("temporary directory");
        let path = directory.path().join("profiles.sqlite");

        // The saved record names the P31i and its storage key already holds a
        // profile from an earlier session.
        let record = LocalProfiles::open_at(DeviceModel::SoundcoreD1202, &path)
            .await
            .expect("record profile storage");
        record
            .upsert("Record".to_owned(), vec![1; 8])
            .await
            .expect("saved profile");

        // Discovery found the R60i NC service UUID, so the session confirms
        // D1202C even though the record says D1202.
        let handle = SessionRunner::start(
            VirtualD1202C,
            ConnectTarget {
                mac: RedactedMac::from_octets([0, 0, 0, 0, 0, 1]),
                service: Some(D1202C_SERVICE_ID),
            },
        );
        let view = handle.confirmed_view().await.expect("confirmed state");
        handle.close().await.expect("close the session");
        let ConnectionState::Ready(state) = view.connection else {
            panic!("expected a confirmed D1202C state");
        };
        assert_eq!(state.model, ModelDriver::D1202C);

        // The confirmed model, not the saved record, selects the profile key.
        let confirmed_model = storage_model(state.model).expect("storage model");
        assert_eq!(confirmed_model, DeviceModel::SoundcoreD1202C);
        let confirmed = LocalProfiles::open_at(confirmed_model, &path)
            .await
            .expect("confirmed profile storage");
        assert!(
            confirmed.load().await.expect("profiles").is_empty(),
            "the D1202 profile must not be visible under the confirmed D1202C key"
        );
        confirmed
            .upsert("Confirmed".to_owned(), vec![2; 8])
            .await
            .expect("save under the confirmed key");
        assert_eq!(
            confirmed.load().await.expect("profiles"),
            vec![("Confirmed".to_owned(), vec![2; 8])]
        );

        // The saved record's key is untouched, and deleting through the
        // confirmed handle cannot reach it.
        assert_eq!(
            record.load().await.expect("profiles"),
            vec![("Record".to_owned(), vec![1; 8])]
        );
        confirmed
            .delete("Confirmed".to_owned())
            .await
            .expect("delete under the confirmed key");
        assert_eq!(record.load().await.expect("profiles").len(), 1);
    }

    #[test]
    fn the_saved_record_alone_does_not_select_a_family_code() {
        let record_only = saved(DeviceModel::SoundcoreD1202);
        assert_eq!(
            registry::identify_service(&D1202_SERVICE_ID),
            Some(ModelDriver::D1202)
        );
        // The record's own service id is never handed to the session as a hint:
        // the physical target starts from discovery.
        assert_ne!(
            record_only.physical_target(None).service,
            Some(D1202_SERVICE_ID)
        );
    }
}

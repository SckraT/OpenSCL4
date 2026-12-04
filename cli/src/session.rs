//! Saving, selecting and opening a device through the modular session.
//!
//! The connection, state read and every confirmed write run through
//! [`openscl4_session::SessionHandle`], the same session the pilot uses. The
//! legacy sqlite database keeps only the choice of a saved device: its model
//! and whether it is a demonstration device. Nothing on the session path reads
//! settings through the former protocol layer.

pub mod catalog;
pub mod execute;

use macaddr::MacAddr6;
use openscl4_session::{
    ConnectionState, DeviceState, ModelDriver, SessionError, SessionHandle, SessionRunner,
    UnidentifiedReason, UnidentifiedState, registry,
};
use openscl4_transport::{ConnectTarget, RedactedMac, TransportError};
use openscq30_lib::{DeviceModel, OpenSCQ30Session, storage::PairedDevice};

use crate::virtual_device;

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
pub async fn saved_device(
    session: &OpenSCQ30Session,
    mac: MacAddr6,
) -> anyhow::Result<SavedDevice> {
    let saved = session
        .paired_devices()
        .await?
        .into_iter()
        .find(|device: &PairedDevice| device.mac_address == mac);
    // The error names no address: the caller selected it.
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
    let target = device.target(driver);
    if device.is_demo {
        Ok(virtual_device::start(driver, target))
    } else {
        start_bluetooth(target).await
    }
}

#[cfg(windows)]
async fn start_bluetooth(target: ConnectTarget) -> Result<SessionHandle, SessionOpenError> {
    use openscl4_transport_windows::WindowsRfcommTransport;

    Ok(SessionRunner::start(WindowsRfcommTransport, target))
}

#[cfg(target_os = "linux")]
async fn start_bluetooth(target: ConnectTarget) -> Result<SessionHandle, SessionOpenError> {
    use openscl4_transport_bluez::BluezRfcommTransport;

    let (provider, target) = BluezRfcommTransport::for_connected_address(target.mac).await?;
    Ok(SessionRunner::start(provider, target))
}

#[cfg(not(any(windows, target_os = "linux")))]
async fn start_bluetooth(_target: ConnectTarget) -> Result<SessionHandle, SessionOpenError> {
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

//! Platform discovery sources for the modular catalog.
//!
//! `openscq30_lib::discovery` applies the shared model and RFCOMM service rules; this module only lists what the
//! platform reports: Windows through WinRT and Linux through BlueZ on the system bus. Both map platform failures
//! to the typed [`DiscoveryError`] without exposing addresses, names or platform messages. The platform calls
//! need a real Bluetooth adapter; the unit tests below cover the pure mappings and parsing rules separately.

use std::{future::Future, pin::Pin, sync::Arc};

use openscq30_lib::{DiscoveredDevice, DiscoveryError, DiscoverySource};

/// The platform's discovery source for the running OS.
pub(super) fn platform_source() -> Arc<dyn DiscoverySource> {
    #[cfg(windows)]
    {
        Arc::new(WindowsDiscoverySource)
    }
    #[cfg(target_os = "linux")]
    {
        Arc::new(BluezDiscoverySource)
    }
    #[cfg(not(any(windows, target_os = "linux")))]
    {
        Arc::new(UnavailableDiscoverySource)
    }
}

/// Parses the service UUID strings a platform reports into the shared UUID type.
///
/// The element type is inferred from [`DiscoveredDevice::new`], because this crate has no direct `uuid`
/// dependency of its own.
#[allow(dead_code)]
fn parse_service_uuids<T: std::str::FromStr>(texts: impl IntoIterator<Item = String>) -> Vec<T> {
    texts
        .into_iter()
        .filter_map(|text| text.parse().ok())
        .collect()
}

/// Formats the 128-bit RFCOMM service id WinRT reports in the canonical UUID text form.
#[allow(dead_code)]
fn format_uuid(value: u128) -> String {
    let bytes = value.to_be_bytes();
    format!(
        "{:02x}{:02x}{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}{:02x}{:02x}{:02x}{:02x}",
        bytes[0],
        bytes[1],
        bytes[2],
        bytes[3],
        bytes[4],
        bytes[5],
        bytes[6],
        bytes[7],
        bytes[8],
        bytes[9],
        bytes[10],
        bytes[11],
        bytes[12],
        bytes[13],
        bytes[14],
        bytes[15],
    )
}

/// Parses the colon-separated address BlueZ reports into the six bytes the transport uses.
#[allow(dead_code)]
fn parse_mac(text: &str) -> Option<[u8; 6]> {
    let mut octets = [0_u8; 6];
    let mut parts = text.split(':');
    for octet in &mut octets {
        *octet = u8::from_str_radix(parts.next()?, 16).ok()?;
    }
    if parts.next().is_some() {
        return None;
    }
    Some(octets)
}

/// One adapter as BlueZ's object manager reports it.
#[allow(dead_code)]
#[derive(Debug, Clone, PartialEq, Eq)]
struct BluezAdapter {
    powered: bool,
}

/// One device as BlueZ's object manager reports it.
#[allow(dead_code)]
#[derive(Debug, Clone, PartialEq, Eq)]
struct BluezDevice {
    address: String,
    name: Option<String>,
    alias: Option<String>,
    connected: bool,
    uuids: Vec<String>,
}

/// The properties of the BlueZ object tree the shared discovery contract needs.
#[allow(dead_code)]
#[derive(Debug, Clone, PartialEq, Eq, Default)]
struct BluezSnapshot {
    adapters: Vec<BluezAdapter>,
    devices: Vec<BluezDevice>,
}

/// Turns the BlueZ object tree into discovered devices, refusing when no adapter is powered.
#[allow(dead_code)]
fn bluez_discovered(snapshot: BluezSnapshot) -> Result<Vec<DiscoveredDevice>, DiscoveryError> {
    if !snapshot.adapters.iter().any(|adapter| adapter.powered) {
        return Err(DiscoveryError::BluetoothDisabled);
    }
    let mut discovered = Vec::new();
    for device in snapshot
        .devices
        .into_iter()
        .filter(|device| device.connected)
    {
        let Some(octets) = parse_mac(&device.address) else {
            continue;
        };
        let name = device
            .name
            .filter(|name| !name.is_empty())
            .or(device.alias)
            .unwrap_or_default();
        let services = parse_service_uuids(device.uuids);
        discovered.push(DiscoveredDevice::new(
            openscq30_lib::RedactedMac::from_octets(octets),
            name,
            services,
        ));
    }
    Ok(discovered)
}

/// Maps a BlueZ or D-Bus error name to the typed discovery refusal.
#[allow(dead_code)]
fn classify_bluez_error_name(name: &str) -> DiscoveryError {
    match name {
        "org.freedesktop.DBus.Error.AccessDenied"
        | "org.freedesktop.DBus.Error.AuthFailed"
        | "org.freedesktop.DBus.Error.InteractiveAuthorizationRequired"
        | "org.bluez.Error.NotAuthorized" => DiscoveryError::PermissionDenied,
        "org.bluez.Error.NotReady" | "org.bluez.Error.Blocked" => DiscoveryError::BluetoothDisabled,
        _ => DiscoveryError::Unavailable,
    }
}

#[cfg(windows)]
struct WindowsDiscoverySource;

#[cfg(windows)]
impl DiscoverySource for WindowsDiscoverySource {
    #[allow(clippy::elidable_lifetime_names)]
    fn discover<'life0, 'async_trait>(
        &'life0 self,
    ) -> Pin<
        Box<
            dyn Future<Output = Result<Vec<DiscoveredDevice>, DiscoveryError>>
                + Send
                + 'async_trait,
        >,
    >
    where
        'life0: 'async_trait,
        Self: 'async_trait,
    {
        Box::pin(async move {
            match tokio::task::spawn_blocking(windows_discover).await {
                Ok(discovered) => discovered,
                Err(_) => Err(DiscoveryError::Unavailable),
            }
        })
    }
}

/// WinRT device objects are not `Send`, so enumeration runs on a blocking worker like the legacy backend.
#[cfg(windows)]
fn windows_discover() -> Result<Vec<DiscoveredDevice>, DiscoveryError> {
    use windows::Devices::{
        Bluetooth::{BluetoothConnectionStatus, BluetoothDevice},
        Enumeration::DeviceInformation,
    };
    use windows::core::HSTRING;

    let selector = BluetoothDevice::GetDeviceSelectorFromConnectionStatus(
        BluetoothConnectionStatus::Connected,
    )
    .map_err(windows_error)?;
    let filter = HSTRING::from(format!(
        "{selector} AND System.Devices.Aep.IsPresent:=System.StructuredQueryType.Boolean#True"
    ));
    let devices = DeviceInformation::FindAllAsyncAqsFilter(&filter)
        .map_err(windows_error)?
        .join()
        .map_err(windows_error)?;
    let mut discovered = Vec::new();
    for info in devices {
        let Ok(id) = info.Id() else {
            continue;
        };
        let device = BluetoothDevice::FromIdAsync(&id)
            .map_err(windows_error)?
            .join()
            .map_err(windows_error)?;
        let address = device.BluetoothAddress().map_err(windows_error)?;
        let name = device
            .Name()
            .map(|name| name.to_string_lossy())
            .unwrap_or_default();
        let services = parse_service_uuids(windows_service_ids(&device));
        discovered.push(DiscoveredDevice::new(
            openscq30_lib::RedactedMac::from_octets(windows_address_octets(address)),
            name,
            services,
        ));
    }
    Ok(discovered)
}

/// The RFCOMM service ids of one connected device; a per-device read failure leaves the name fallback.
#[cfg(windows)]
fn windows_service_ids(device: &windows::Devices::Bluetooth::BluetoothDevice) -> Vec<String> {
    let Ok(operation) = device.GetRfcommServicesAsync() else {
        return Vec::new();
    };
    let Ok(result) = operation.join() else {
        return Vec::new();
    };
    let Ok(services) = result.Services() else {
        return Vec::new();
    };
    let mut ids = Vec::new();
    for service in services {
        if let Ok(uuid) = service.ServiceId().and_then(|id| id.Uuid()) {
            ids.push(format_uuid(uuid.to_u128()));
        }
    }
    ids
}

/// Converts a WinRT error into the typed discovery refusal.
#[cfg(windows)]
fn windows_error(error: windows::core::Error) -> DiscoveryError {
    classify_windows_hresult(error.code().0 as u32)
}

/// The six address bytes of WinRT's numeric Bluetooth address, most significant byte first.
#[cfg(windows)]
fn windows_address_octets(value: u64) -> [u8; 6] {
    let bytes = value.to_be_bytes();
    [bytes[2], bytes[3], bytes[4], bytes[5], bytes[6], bytes[7]]
}

/// Maps a WinRT error code to the typed discovery refusal.
#[cfg(windows)]
fn classify_windows_hresult(code: u32) -> DiscoveryError {
    const E_ACCESSDENIED: u32 = 0x8007_0005;
    const ERROR_ACCESS_DISABLED_BY_POLICY: u32 = 0x8007_04EC;
    const ERROR_SERVICE_DISABLED: u32 = 0x8007_0422;
    const ERROR_SERVICE_DOES_NOT_EXIST: u32 = 0x8007_0424;
    const ERROR_SERVICE_NOT_ACTIVE: u32 = 0x8007_0426;
    match code {
        E_ACCESSDENIED | ERROR_ACCESS_DISABLED_BY_POLICY => DiscoveryError::PermissionDenied,
        ERROR_SERVICE_DISABLED | ERROR_SERVICE_DOES_NOT_EXIST | ERROR_SERVICE_NOT_ACTIVE => {
            DiscoveryError::BluetoothDisabled
        }
        _ => DiscoveryError::Unavailable,
    }
}

#[cfg(target_os = "linux")]
struct BluezDiscoverySource;

#[cfg(target_os = "linux")]
impl DiscoverySource for BluezDiscoverySource {
    #[allow(clippy::elidable_lifetime_names)]
    fn discover<'life0, 'async_trait>(
        &'life0 self,
    ) -> Pin<
        Box<
            dyn Future<Output = Result<Vec<DiscoveredDevice>, DiscoveryError>>
                + Send
                + 'async_trait,
        >,
    >
    where
        'life0: 'async_trait,
        Self: 'async_trait,
    {
        Box::pin(async move { bluez_discover().await })
    }
}

#[cfg(target_os = "linux")]
type ManagedObjects = std::collections::HashMap<
    zbus::zvariant::OwnedObjectPath,
    std::collections::HashMap<
        String,
        std::collections::HashMap<String, zbus::zvariant::OwnedValue>,
    >,
>;

#[cfg(target_os = "linux")]
async fn bluez_discover() -> Result<Vec<DiscoveredDevice>, DiscoveryError> {
    let connection = zbus::Connection::system()
        .await
        .map_err(|error| classify_zbus_error(&error))?;
    let proxy = zbus::Proxy::new(
        &connection,
        "org.bluez",
        "/",
        "org.freedesktop.DBus.ObjectManager",
    )
    .await
    .map_err(|error| classify_zbus_error(&error))?;
    let objects: ManagedObjects = proxy
        .call("GetManagedObjects", &())
        .await
        .map_err(|error| classify_zbus_error(&error))?;
    bluez_discovered(snapshot_from_managed_objects(&objects))
}

#[cfg(target_os = "linux")]
fn classify_zbus_error(error: &zbus::Error) -> DiscoveryError {
    match error {
        zbus::Error::MethodError(name, _, _) => classify_bluez_error_name(&name.to_string()),
        _ => DiscoveryError::Unavailable,
    }
}

#[cfg(target_os = "linux")]
fn snapshot_from_managed_objects(objects: &ManagedObjects) -> BluezSnapshot {
    let mut snapshot = BluezSnapshot::default();
    for interfaces in objects.values() {
        if let Some(adapter) = interfaces.get("org.bluez.Adapter1") {
            snapshot.adapters.push(BluezAdapter {
                powered: bool_property(adapter, "Powered").unwrap_or(false),
            });
        }
        if let Some(device) = interfaces.get("org.bluez.Device1") {
            let Some(address) = string_property(device, "Address") else {
                continue;
            };
            snapshot.devices.push(BluezDevice {
                address,
                name: string_property(device, "Name"),
                alias: string_property(device, "Alias"),
                connected: bool_property(device, "Connected").unwrap_or(false),
                uuids: string_list_property(device, "UUIDs"),
            });
        }
    }
    snapshot
}

#[cfg(target_os = "linux")]
fn bool_property(
    properties: &std::collections::HashMap<String, zbus::zvariant::OwnedValue>,
    key: &str,
) -> Option<bool> {
    properties
        .get(key)
        .and_then(|value| bool::try_from(value).ok())
}

#[cfg(target_os = "linux")]
fn string_property(
    properties: &std::collections::HashMap<String, zbus::zvariant::OwnedValue>,
    key: &str,
) -> Option<String> {
    let value = properties.get(key)?;
    <&str>::try_from(value).ok().map(str::to_owned)
}

#[cfg(target_os = "linux")]
fn string_list_property(
    properties: &std::collections::HashMap<String, zbus::zvariant::OwnedValue>,
    key: &str,
) -> Vec<String> {
    properties
        .get(key)
        .and_then(|value| value.try_clone().ok())
        .and_then(|value| Vec::<String>::try_from(value).ok())
        .unwrap_or_default()
}

#[cfg(not(any(windows, target_os = "linux")))]
struct UnavailableDiscoverySource;

#[cfg(not(any(windows, target_os = "linux")))]
impl DiscoverySource for UnavailableDiscoverySource {
    #[allow(clippy::elidable_lifetime_names)]
    fn discover<'life0, 'async_trait>(
        &'life0 self,
    ) -> Pin<
        Box<
            dyn Future<Output = Result<Vec<DiscoveredDevice>, DiscoveryError>>
                + Send
                + 'async_trait,
        >,
    >
    where
        'life0: 'async_trait,
        Self: 'async_trait,
    {
        Box::pin(async { Err(DiscoveryError::Unavailable) })
    }
}

#[cfg(test)]
mod tests {
    use openscq30_lib::SERIAL_PORT_UUID;

    use super::*;

    fn device(
        address: &str,
        name: Option<&str>,
        alias: Option<&str>,
        connected: bool,
    ) -> BluezDevice {
        BluezDevice {
            address: address.to_owned(),
            name: name.map(str::to_owned),
            alias: alias.map(str::to_owned),
            connected,
            uuids: vec![format_uuid(SERIAL_PORT_UUID.as_u128())],
        }
    }

    #[test]
    fn bluez_without_a_powered_adapter_is_reported_as_bluetooth_off() {
        let snapshot = BluezSnapshot {
            adapters: vec![BluezAdapter { powered: false }],
            devices: vec![device(
                "02:00:00:00:00:01",
                Some("Space One Pro"),
                None,
                true,
            )],
        };
        assert_eq!(
            Err(DiscoveryError::BluetoothDisabled),
            bluez_discovered(snapshot)
        );
        assert_eq!(
            Err(DiscoveryError::BluetoothDisabled),
            bluez_discovered(BluezSnapshot::default())
        );
    }

    #[test]
    fn bluez_connected_devices_carry_their_address_name_and_services() {
        let snapshot = BluezSnapshot {
            adapters: vec![
                BluezAdapter { powered: false },
                BluezAdapter { powered: true },
            ],
            devices: vec![
                device("02:00:00:00:00:01", Some("Space One Pro"), None, true),
                device("02:00:00:00:00:02", Some(""), Some("Alias"), true),
                device("02:00:00:00:00:03", Some("Not connected"), None, false),
                device("not-an-address", Some("Broken"), None, true),
            ],
        };
        let discovered = bluez_discovered(snapshot).expect("a powered adapter discovers");
        assert_eq!(2, discovered.len());
        assert_eq!([2, 0, 0, 0, 0, 1], discovered[0].address().octets());
        assert_eq!("Space One Pro", discovered[0].name());
        assert_eq!(vec![SERIAL_PORT_UUID], discovered[0].services().to_vec());
        assert_eq!([2, 0, 0, 0, 0, 2], discovered[1].address().octets());
        assert_eq!("Alias", discovered[1].name());
    }

    #[test]
    fn bluez_error_names_map_to_the_typed_discovery_refusals() {
        for name in [
            "org.freedesktop.DBus.Error.AccessDenied",
            "org.freedesktop.DBus.Error.AuthFailed",
            "org.freedesktop.DBus.Error.InteractiveAuthorizationRequired",
            "org.bluez.Error.NotAuthorized",
        ] {
            assert_eq!(
                DiscoveryError::PermissionDenied,
                classify_bluez_error_name(name),
                "{name}"
            );
        }
        for name in [
            "org.freedesktop.DBus.Error.ServiceUnknown",
            "org.bluez.Error.NotAvailable",
        ] {
            assert_eq!(
                DiscoveryError::Unavailable,
                classify_bluez_error_name(name),
                "{name}"
            );
        }
    }

    #[test]
    fn mac_parser_accepts_exactly_six_hex_octets() {
        assert_eq!(
            Some([2, 17, 34, 51, 68, 85]),
            parse_mac("02:11:22:33:44:55")
        );
        assert_eq!(None, parse_mac("02:11:22:33:44"));
        assert_eq!(None, parse_mac("02:11:22:33:44:55:66"));
        assert_eq!(None, parse_mac("02:11:22:33:44:zz"));
    }

    #[cfg(windows)]
    #[test]
    fn windows_error_codes_map_to_permission_and_bluetooth_off() {
        assert_eq!(
            DiscoveryError::PermissionDenied,
            classify_windows_hresult(0x8007_0005)
        );
        assert_eq!(
            DiscoveryError::PermissionDenied,
            classify_windows_hresult(0x8007_04EC)
        );
        assert_eq!(
            DiscoveryError::BluetoothDisabled,
            classify_windows_hresult(0x8007_0422)
        );
        assert_eq!(
            DiscoveryError::Unavailable,
            classify_windows_hresult(0x8000_4005)
        );
    }

    #[cfg(windows)]
    #[test]
    fn windows_address_octets_match_the_legacy_byte_order() {
        assert_eq!(
            [0x02, 0x11, 0x22, 0x33, 0x44, 0x55],
            windows_address_octets(0x0211_2233_4455)
        );
    }

    #[test]
    fn formatted_service_ids_parse_back_into_the_shared_type() {
        let services = parse_service_uuids([format_uuid(SERIAL_PORT_UUID.as_u128())]);
        let discovered = DiscoveredDevice::new(
            openscq30_lib::RedactedMac::from_octets([0; 6]),
            "probe",
            services,
        );
        assert_eq!(vec![SERIAL_PORT_UUID], discovered.services().to_vec());
        assert_eq!(
            "00001101-0000-1000-8000-00805f9b34fb",
            format_uuid(SERIAL_PORT_UUID.as_u128())
        );
    }
}

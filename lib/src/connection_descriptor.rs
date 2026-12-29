use macaddr::MacAddr6;
use serde::{Deserialize, Serialize};

/// The display name and address of a Bluetooth or demonstration device.
#[derive(PartialEq, Eq, Debug, Clone, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConnectionDescriptor {
    pub name: String,
    #[serde(with = "crate::serialization::mac_addr")]
    pub mac_address: MacAddr6,
}

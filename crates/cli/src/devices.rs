//! List devices visible to the local usbmuxd daemon.

use idevice::usbmuxd::{Connection, UsbmuxdAddr};

pub const UNREACHABLE: &str =
    "usbmuxd is not reachable. Check the cable and that the iPhone trusts this computer.";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ListedDevice {
    pub udid: String,
    pub connection: &'static str,
    pub device_id: u32,
}

#[derive(Debug)]
pub struct DeviceError {
    pub message: &'static str,
    pub detail: String,
}

impl std::fmt::Display for DeviceError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.message)
    }
}

impl std::error::Error for DeviceError {}

pub async fn list() -> Result<Vec<ListedDevice>, DeviceError> {
    let addr = UsbmuxdAddr::from_env_var().map_err(|err| unreachable_error(err))?;
    let mut connection = addr
        .connect(0)
        .await
        .map_err(|err| unreachable_error(err))?;
    let devices = connection
        .get_devices()
        .await
        .map_err(|err| unreachable_error(err))?;

    Ok(devices
        .into_iter()
        .map(|device| ListedDevice {
            udid: device.udid,
            connection: connection_name(&device.connection_type),
            device_id: device.device_id,
        })
        .collect())
}

fn connection_name(connection: &Connection) -> &'static str {
    match connection {
        Connection::Usb => "USB",
        Connection::Network(_) => "network",
        Connection::Unknown(_) => "unknown",
    }
}

fn unreachable_error(err: impl std::fmt::Debug) -> DeviceError {
    DeviceError {
        message: UNREACHABLE,
        detail: format!("{err:?}"),
    }
}

#[cfg(test)]
mod tests {
    use std::net::IpAddr;

    use super::*;

    #[test]
    fn connection_names_match_the_two_reported_types() {
        assert_eq!(connection_name(&Connection::Usb), "USB");
        assert_eq!(
            connection_name(&Connection::Network(IpAddr::from([127, 0, 0, 1]))),
            "network"
        );
    }
}

//! List devices visible to the local usbmuxd daemon.

use anyhow::{bail, Result};
use idevice::provider::UsbmuxdProvider;
use idevice::usbmuxd::{Connection, UsbmuxdAddr, UsbmuxdDevice};

pub const UNREACHABLE: &str =
    "usbmuxd is not reachable. Check the cable and that the iPhone trusts this computer.";
pub const NO_USB: &str = "no USB device connected; connect exactly one iPhone or iPad over USB";
pub const MANY_USB: &str =
    "multiple USB devices connected; disconnect extras so exactly one remains";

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

/// Print the same `devices` lines the CLI has always logged.
pub async fn report() -> Result<()> {
    match list().await {
        Ok(devices) if devices.is_empty() => {
            log::info!("no devices connected");
            Ok(())
        }
        Ok(devices) => {
            for device in devices {
                log::info!(
                    "udid {} connection {} usbmuxd {}",
                    device.udid,
                    device.connection,
                    device.device_id
                );
            }
            Ok(())
        }
        Err(err) => {
            log::error!("{}", err.message);
            log::debug!("usbmuxd: {}", err.detail);
            bail!("{}", err.message);
        }
    }
}

pub async fn list() -> Result<Vec<ListedDevice>, DeviceError> {
    let devices = list_raw().await?;
    Ok(devices
        .into_iter()
        .map(|device| ListedDevice {
            udid: device.udid,
            connection: connection_name(&device.connection_type),
            device_id: device.device_id,
        })
        .collect())
}

/// Exactly one USB-connected device → `UsbmuxdProvider`. Network-only devices do not count.
///
/// Used at install time (after signing). Network-only links do not satisfy `install`.
pub async fn exactly_one_usb_provider(
    label: impl Into<String>,
) -> Result<UsbmuxdProvider, DeviceError> {
    let addr = UsbmuxdAddr::from_env_var().map_err(|err| unreachable_error(err))?;
    let devices = list_raw().await?;
    let usb: Vec<UsbmuxdDevice> = devices
        .into_iter()
        .filter(|device| matches!(device.connection_type, Connection::Usb))
        .collect();
    match usb.as_slice() {
        [] => Err(DeviceError {
            message: NO_USB,
            detail: "usb_count=0".to_string(),
        }),
        [device] => {
            log::info!(
                "USB device udid {} usbmuxd {}",
                device.udid,
                device.device_id
            );
            Ok(device.to_provider(addr, label))
        }
        many => Err(DeviceError {
            message: MANY_USB,
            detail: format!(
                "usb_count={} udids={}",
                many.len(),
                many.iter()
                    .map(|device| device.udid.as_str())
                    .collect::<Vec<_>>()
                    .join(",")
            ),
        }),
    }
}

async fn list_raw() -> Result<Vec<UsbmuxdDevice>, DeviceError> {
    let addr = UsbmuxdAddr::from_env_var().map_err(|err| unreachable_error(err))?;
    let mut connection = addr
        .connect(0)
        .await
        .map_err(|err| unreachable_error(err))?;
    connection
        .get_devices()
        .await
        .map_err(|err| unreachable_error(err))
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

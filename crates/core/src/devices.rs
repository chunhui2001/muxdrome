//! List devices visible to the local usbmuxd daemon.

use anyhow::{bail, Result};
use idevice::provider::UsbmuxdProvider;
use idevice::usbmuxd::{Connection, UsbmuxdAddr, UsbmuxdDevice};
use isideload::util::device::IdeviceInfo;
use unicode_width::UnicodeWidthStr;

pub const UNREACHABLE: &str =
    "usbmuxd is not reachable. Check the cable and that the iPhone trusts this computer.";
pub const NO_USB: &str = "no USB device connected; connect exactly one iPhone or iPad over USB";
pub const MANY_USB: &str =
    "multiple USB devices connected; disconnect extras so exactly one remains";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ListedDevice {
    pub kind_icon: &'static str,
    pub name: String,
    pub model: String,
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

/// Print connected devices as an ANSI table (type icon, name, model, UDID, connection, usbmuxd id).
pub async fn report() -> Result<()> {
    match list().await {
        Ok(devices) if devices.is_empty() => {
            log::info!("no devices connected");
            Ok(())
        }
        Ok(devices) => {
            let rows: Vec<Vec<String>> = devices
                .iter()
                .map(|device| {
                    vec![
                        device.kind_icon.to_string(),
                        device.name.clone(),
                        device.model.clone(),
                        device.udid.clone(),
                        device.connection.to_string(),
                        device.device_id.to_string(),
                    ]
                })
                .collect();
            let table = render_devices_table(&rows);
            log::info!("{} connected device(s):\n{table}", devices.len());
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
    let addr = UsbmuxdAddr::from_env_var().map_err(unreachable_error)?;
    let devices = list_raw().await?;
    let mut listed = Vec::with_capacity(devices.len());
    for device in devices {
        let info = device_lockdown_info(&device, addr.clone()).await;
        listed.push(ListedDevice {
            kind_icon: kind_icon(&info.device_class, &info.product_type),
            name: info.name,
            model: info.model,
            udid: device.udid,
            connection: connection_name(&device.connection_type),
            device_id: device.device_id,
        });
    }
    Ok(listed)
}

/// Exactly one USB-connected device → `UsbmuxdProvider`. Network-only devices do not count.
///
/// Used at install time (after signing). Network-only links do not satisfy `install`.
pub async fn exactly_one_usb_provider(
    label: impl Into<String>,
) -> Result<UsbmuxdProvider, DeviceError> {
    let addr = UsbmuxdAddr::from_env_var().map_err(unreachable_error)?;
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
    let addr = UsbmuxdAddr::from_env_var().map_err(unreachable_error)?;
    let mut connection = addr
        .connect(0)
        .await
        .map_err(unreachable_error)?;
    connection
        .get_devices()
        .await
        .map_err(unreachable_error)
}

struct LockdownListing {
    name: String,
    model: String,
    device_class: String,
    product_type: String,
}

/// DeviceName / class / model need a trusted lockdown session. Listing itself still works without it.
async fn device_lockdown_info(device: &UsbmuxdDevice, addr: UsbmuxdAddr) -> LockdownListing {
    let provider = device.to_provider(addr, "muxdrome");
    match IdeviceInfo::from_device(&provider).await {
        Ok(info) => {
            let model = info.model_label();
            LockdownListing {
                name: nonempty_or_dash(info.name),
                model: nonempty_or_dash(model),
                device_class: info.device_class,
                product_type: info.product_type,
            }
        }
        Err(err) => {
            log::debug!("device lockdown {}: {err}", device.udid);
            LockdownListing {
                name: "-".to_string(),
                model: "-".to_string(),
                device_class: String::new(),
                product_type: String::new(),
            }
        }
    }
}

fn nonempty_or_dash(value: String) -> String {
    if value.is_empty() {
        "-".to_string()
    } else {
        value
    }
}

/// Compact type marker: phone / iPad / watch. Unknown devices stay as "-".
fn kind_icon(device_class: &str, product_type: &str) -> &'static str {
    let class = device_class.to_ascii_lowercase();
    let product = product_type.to_ascii_lowercase();
    if class.contains("ipad") || product.starts_with("ipad") {
        "iPad"
    } else if class.contains("watch") || product.starts_with("watch") {
        "⌚"
    } else if class.contains("iphone") || product.starts_with("iphone") || class.contains("ipod") {
        "📱"
    } else {
        "-"
    }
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

const DEVICES_HEADERS: [&str; 6] = ["type", "name", "model", "udid", "connection", "usbmuxd"];

/// Multi-column ANSI box table, same box-drawing style as `certs`.
fn render_devices_table(rows: &[Vec<String>]) -> String {
    const RESET: &str = "\x1b[0m";
    const BOLD: &str = "\x1b[1m";
    const DIM: &str = "\x1b[2m";
    const CYAN: &str = "\x1b[36m";

    let cols = DEVICES_HEADERS.len();
    let mut widths = vec![0usize; cols];
    for (i, header) in DEVICES_HEADERS.iter().enumerate() {
        widths[i] = display_width(header);
    }
    for row in rows {
        for (i, cell) in row.iter().enumerate().take(cols) {
            widths[i] = widths[i].max(display_width(cell));
        }
    }

    let rule = |left: &str, mid: &str, right: &str| -> String {
        let mut line = String::from(left);
        for (i, width) in widths.iter().enumerate() {
            if i > 0 {
                line.push_str(mid);
            }
            line.push('─');
            line.push_str(&"─".repeat(*width));
            line.push('─');
        }
        line.push_str(right);
        line
    };

    let mut out = String::new();
    out.push_str(DIM);
    out.push_str(&rule("┌", "┬", "┐"));
    out.push_str(RESET);
    out.push('\n');

    out.push_str(DIM);
    out.push('│');
    out.push_str(RESET);
    for (i, header) in DEVICES_HEADERS.iter().enumerate() {
        out.push(' ');
        out.push_str(BOLD);
        out.push_str(CYAN);
        out.push_str(&pad_cell(header, widths[i]));
        out.push_str(RESET);
        out.push(' ');
        out.push_str(DIM);
        out.push('│');
        out.push_str(RESET);
    }
    out.push('\n');

    out.push_str(DIM);
    out.push_str(&rule("├", "┼", "┤"));
    out.push_str(RESET);
    out.push('\n');

    for row in rows {
        out.push_str(DIM);
        out.push('│');
        out.push_str(RESET);
        for (i, cell) in row.iter().enumerate().take(cols) {
            out.push(' ');
            out.push_str(&pad_cell(cell, widths[i]));
            out.push(' ');
            out.push_str(DIM);
            out.push('│');
            out.push_str(RESET);
        }
        out.push('\n');
    }

    out.push_str(DIM);
    out.push_str(&rule("└", "┴", "┘"));
    out.push_str(RESET);
    out
}

fn pad_cell(text: &str, width: usize) -> String {
    let pad = width.saturating_sub(display_width(text));
    format!("{text}{}", " ".repeat(pad))
}

fn display_width(text: &str) -> usize {
    UnicodeWidthStr::width(text)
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

    #[test]
    fn kind_icons_cover_phone_ipad_and_watch() {
        assert_eq!(kind_icon("iPhone", "iPhone18,2"), "📱");
        assert_eq!(kind_icon("iPad", "iPad15,7"), "iPad");
        assert_eq!(kind_icon("Watch", "Watch7,1"), "⌚");
        assert_eq!(kind_icon("", ""), "-");
    }

    #[test]
    fn devices_table_has_headers_and_name() {
        let rows = [vec![
            "📱".into(),
            "小徐🌺姐姐".into(),
            "iPhone 17 Pro Max".into(),
            "00008150-000969E03C47401C".into(),
            "network".into(),
            "10".into(),
        ]];
        let table = render_devices_table(&rows);
        assert!(table.contains("type"), "{table}");
        assert!(table.contains("name"), "{table}");
        assert!(table.contains("model"), "{table}");
        assert!(table.contains("udid"), "{table}");
        assert!(table.contains("connection"), "{table}");
        assert!(table.contains("usbmuxd"), "{table}");
        assert!(table.contains("📱"), "{table}");
        assert!(table.contains("小徐🌺姐姐"), "{table}");
        assert!(table.contains("iPhone 17 Pro Max"), "{table}");
        assert!(table.contains("00008150-000969E03C47401C"), "{table}");
        assert!(table.contains("network"), "{table}");
        assert!(table.contains('┌'), "{table}");
    }

    #[test]
    fn devices_table_pads_cjk_name_to_header_rule() {
        let rows = [vec![
            "📱".into(),
            "小徐🌺姐姐".into(),
            "iPhone 17 Pro Max".into(),
            "00008150-000969E03C47401C".into(),
            "USB".into(),
            "1".into(),
        ]];
        let table = render_devices_table(&rows);
        let lines: Vec<&str> = table.lines().collect();
        let top = strip_ansi(lines[0]);
        let header = strip_ansi(lines[1]);
        let data = strip_ansi(lines[3]);
        assert_eq!(
            display_width(&top),
            display_width(&header),
            "{top}\n{header}"
        );
        assert_eq!(
            display_width(&header),
            display_width(&data),
            "{header}\n{data}"
        );
    }

    fn strip_ansi(text: &str) -> String {
        let mut out = String::new();
        let mut chars = text.chars().peekable();
        while let Some(ch) = chars.next() {
            if ch == '\u{1b}' {
                while chars.next().is_some_and(|c| c != 'm') {}
                continue;
            }
            out.push(ch);
        }
        out
    }
}

//! List devices visible to the local usbmuxd daemon.

use std::future::Future;
use std::time::Duration;

use anyhow::{anyhow, bail, Result};
use idevice::provider::UsbmuxdProvider;
use idevice::usbmuxd::{Connection, UsbmuxdAddr, UsbmuxdDevice};
use isideload::util::device::IdeviceInfo;
use unicode_width::UnicodeWidthStr;

pub const UNREACHABLE: &str =
    "usbmuxd is not reachable. Check the cable and that the iPhone trusts this computer.";
pub const NO_DEVICE: &str = "no install target; connect an iPhone or iPad over USB, \
or turn on Wi-Fi sync for a device already paired with this Mac so it shows in muxdrome devices";
pub const MANY_USB: &str =
    "multiple USB devices connected; disconnect extras so exactly one remains, or pass --udid to choose one";
pub const MANY_NETWORK: &str = "no USB device and multiple network devices visible; \
pass --udid to choose one, or connect the target over USB";
pub const INVALID_UDID: &str =
    "--udid is not a valid device UDID; use the value from muxdrome devices";

/// Upper bound for the first lockdown round-trip to a network device. A
/// device that dropped off Wi-Fi can stay listed by usbmuxd for a while.
pub const NETWORK_RESPONSE_TIMEOUT: Duration = Duration::from_secs(20);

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
    pub message: String,
    pub detail: String,
}

impl std::fmt::Display for DeviceError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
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

/// One usbmuxd row used by install target selection. Built from the live list
/// or from unit-test fixtures.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeviceLink {
    pub udid: String,
    pub usb: bool,
    pub network: bool,
}

/// Reject obviously illegal `--udid` values before talking to usbmuxd or Apple.
pub fn validate_udid(raw: &str) -> Result<String> {
    let udid = raw.trim();
    if udid.is_empty() {
        bail!("--udid is empty; pass the UDID shown by muxdrome devices");
    }
    if udid.chars().any(char::is_whitespace) {
        bail!("--udid must not contain spaces");
    }
    if is_legacy_udid(udid) || is_modern_udid(udid) {
        return Ok(udid.to_string());
    }
    bail!("{INVALID_UDID}: {udid}");
}

pub fn missing_udid_message(udid: &str) -> String {
    format!("device {udid} was not found; run muxdrome devices and check the UDID")
}

pub fn network_timeout_message(udid: &str) -> String {
    format!(
        "device {udid} did not respond over Wi-Fi; unlock it, keep it on the same network \
with Wi-Fi sync on, or connect it over USB"
    )
}

/// Install target selection rule (USB first, then network):
///
/// - With `requested`: that UDID's USB link if present, else its network link.
///   Other USB / network devices may stay connected.
/// - Without `requested`: exactly one USB device wins (network extras ignored,
///   Phase 1 behaviour). With no USB device, exactly one network device is used.
///   Zero targets → [`NO_DEVICE`]; ambiguous → [`MANY_USB`] / [`MANY_NETWORK`].
pub fn select_install_target(
    links: &[DeviceLink],
    requested: Option<&str>,
) -> Result<usize, DeviceError> {
    match requested {
        None => select_single_target(links),
        Some(udid) => select_requested(links, udid),
    }
}

fn select_single_target(links: &[DeviceLink]) -> Result<usize, DeviceError> {
    let usb = indices_where(links, |link| link.usb);
    match usb.as_slice() {
        [index] => return Ok(*index),
        [] => {}
        many => return Err(skip_error(MANY_USB, ambiguous_detail("usb", links, many))),
    }
    let network = distinct_udids(links, indices_where(links, |link| link.network));
    match network.as_slice() {
        [] => Err(skip_error(NO_DEVICE, "usb_count=0 network_count=0")),
        [index] => Ok(*index),
        many => Err(skip_error(
            MANY_NETWORK,
            ambiguous_detail("network", links, many),
        )),
    }
}

fn select_requested(links: &[DeviceLink], requested: &str) -> Result<usize, DeviceError> {
    let matches = indices_where(links, |link| link.udid.eq_ignore_ascii_case(requested));
    if let Some(index) = matches.iter().copied().find(|index| links[*index].usb) {
        return Ok(index);
    }
    if let Some(index) = matches.iter().copied().find(|index| links[*index].network) {
        return Ok(index);
    }
    Err(skip_error(
        missing_udid_message(requested),
        format!("udid={requested} visible=0"),
    ))
}

fn indices_where(links: &[DeviceLink], keep: impl Fn(&DeviceLink) -> bool) -> Vec<usize> {
    links
        .iter()
        .enumerate()
        .filter(|(_, link)| keep(link))
        .map(|(index, _)| index)
        .collect()
}

/// usbmuxd may list the same UDID more than once over network; keep the first row.
fn distinct_udids(links: &[DeviceLink], indices: Vec<usize>) -> Vec<usize> {
    let mut out: Vec<usize> = Vec::with_capacity(indices.len());
    for index in indices {
        if !out
            .iter()
            .any(|seen| links[*seen].udid.eq_ignore_ascii_case(&links[index].udid))
        {
            out.push(index);
        }
    }
    out
}

fn ambiguous_detail(kind: &str, links: &[DeviceLink], indices: &[usize]) -> String {
    format!(
        "{kind}_count={} udids={}",
        indices.len(),
        indices
            .iter()
            .map(|index| links[*index].udid.as_str())
            .collect::<Vec<_>>()
            .join(",")
    )
}

fn is_legacy_udid(udid: &str) -> bool {
    udid.len() == 40 && udid.chars().all(|ch| ch.is_ascii_hexdigit())
}

fn is_modern_udid(udid: &str) -> bool {
    let bytes = udid.as_bytes();
    udid.len() == 25
        && bytes[8] == b'-'
        && udid[..8].chars().all(|ch| ch.is_ascii_hexdigit())
        && udid[9..].chars().all(|ch| ch.is_ascii_hexdigit())
}

fn skip_error(message: impl Into<String>, detail: impl Into<String>) -> DeviceError {
    DeviceError {
        message: message.into(),
        detail: detail.into(),
    }
}

/// Selected install / refresh target: a usbmuxd provider plus how it is linked.
pub struct InstallTarget {
    pub provider: UsbmuxdProvider,
    pub udid: String,
    pub connection: &'static str,
}

impl InstallTarget {
    pub fn is_network(&self) -> bool {
        self.connection == "network"
    }

    /// Run the first device round-trip. Network links get
    /// [`NETWORK_RESPONSE_TIMEOUT`] so a device that left Wi-Fi does not hang.
    pub async fn first_contact<T>(&self, fut: impl Future<Output = T>) -> Result<T> {
        if !self.is_network() {
            return Ok(fut.await);
        }
        tokio::time::timeout(NETWORK_RESPONSE_TIMEOUT, fut)
            .await
            .map_err(|_| {
                let message = network_timeout_message(&self.udid);
                log::error!("{message}");
                log::debug!(
                    "network device {} timed out after {:?}",
                    self.udid,
                    NETWORK_RESPONSE_TIMEOUT
                );
                anyhow!(message)
            })
    }
}

/// Provider for install / refresh, chosen by [`select_install_target`].
pub async fn install_target(
    label: impl Into<String>,
    udid: Option<&str>,
) -> Result<InstallTarget, DeviceError> {
    let addr = UsbmuxdAddr::from_env_var().map_err(unreachable_error)?;
    let devices = list_raw().await?;
    let links: Vec<DeviceLink> = devices.iter().map(device_link).collect();
    let index = select_install_target(&links, udid)?;
    let device = &devices[index];
    let connection = connection_name(&device.connection_type);
    log::info!(
        "{connection} device udid {} usbmuxd {}",
        device.udid,
        device.device_id
    );
    Ok(InstallTarget {
        provider: device.to_provider(addr, label),
        udid: device.udid.clone(),
        connection,
    })
}

fn device_link(device: &UsbmuxdDevice) -> DeviceLink {
    DeviceLink {
        udid: device.udid.clone(),
        usb: matches!(device.connection_type, Connection::Usb),
        network: matches!(device.connection_type, Connection::Network(_)),
    }
}

async fn list_raw() -> Result<Vec<UsbmuxdDevice>, DeviceError> {
    let addr = UsbmuxdAddr::from_env_var().map_err(unreachable_error)?;
    let mut connection = addr.connect(0).await.map_err(unreachable_error)?;
    connection.get_devices().await.map_err(unreachable_error)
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
        message: UNREACHABLE.to_string(),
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

    fn link(udid: &str, usb: bool, network: bool) -> DeviceLink {
        DeviceLink {
            udid: udid.to_string(),
            usb,
            network,
        }
    }

    #[test]
    fn udid_accepts_legacy_and_modern_forms() {
        assert_eq!(
            validate_udid(" 00008120-00066CE114380032 ").unwrap(),
            "00008120-00066CE114380032"
        );
        assert_eq!(
            validate_udid("aabbccddeeff00112233445566778899aabbccdd").unwrap(),
            "aabbccddeeff00112233445566778899aabbccdd"
        );
        assert!(validate_udid("").is_err());
        assert!(validate_udid("   ").is_err());
        assert!(validate_udid("not-a-device").is_err());
        assert!(validate_udid("00008120 00066CE114380032").is_err());
        let err = validate_udid("not-a-device").unwrap_err().to_string();
        assert!(err.contains("--udid"), "{err}");
    }

    #[test]
    fn no_udid_prefers_exactly_one_usb() {
        let one = [link("USB-A", true, false), link("NET-B", false, true)];
        assert_eq!(select_install_target(&one, None).unwrap(), 0);

        let two = [link("USB-A", true, false), link("USB-C", true, false)];
        let err = select_install_target(&two, None).unwrap_err();
        assert_eq!(err.message, MANY_USB);
        assert!(err.message.contains("--udid"), "{}", err.message);
    }

    #[test]
    fn no_udid_falls_back_to_single_network_device() {
        let net = [link("NET-B", false, true)];
        assert_eq!(select_install_target(&net, None).unwrap(), 0);

        let same_twice = [link("NET-B", false, true), link("net-b", false, true)];
        assert_eq!(select_install_target(&same_twice, None).unwrap(), 0);

        let two = [link("NET-B", false, true), link("NET-C", false, true)];
        let err = select_install_target(&two, None).unwrap_err();
        assert_eq!(err.message, MANY_NETWORK);
        assert!(err.message.contains("--udid"), "{}", err.message);
    }

    #[test]
    fn no_targets_is_not_reported_as_no_usb() {
        let err = select_install_target(&[], None).unwrap_err();
        assert_eq!(err.message, NO_DEVICE);
        assert!(!err.message.contains("no USB"), "{}", err.message);
        assert!(err.message.contains("Wi-Fi"), "{}", err.message);
    }

    #[test]
    fn requested_udid_picks_that_usb_among_others() {
        let links = [
            link("00008120-00066CE114380032", true, false),
            link("00008150-000969E03C47401C", true, false),
            link("00008120-00066CE114380032", false, true),
        ];
        assert_eq!(
            select_install_target(&links, Some("00008150-000969e03c47401c")).unwrap(),
            1
        );
        assert_eq!(
            select_install_target(&links, Some("00008120-00066CE114380032")).unwrap(),
            0
        );
    }

    #[test]
    fn requested_network_udid_is_installable() {
        let links = [
            link("00008150-000969E03C47401C", true, false),
            link("00008120-00066CE114380032", false, true),
        ];
        assert_eq!(
            select_install_target(&links, Some("00008120-00066CE114380032")).unwrap(),
            1
        );
    }

    #[test]
    fn requested_missing_udid_points_at_devices() {
        let links = [link("00008120-00066CE114380032", true, false)];
        let err = select_install_target(&links, Some("00008150-000969E03C47401C")).unwrap_err();
        assert!(err.message.contains("devices"), "{}", err.message);
        assert!(
            err.message.contains("00008150-000969E03C47401C"),
            "{}",
            err.message
        );
    }

    #[test]
    fn network_timeout_message_points_at_wifi_or_usb() {
        let message = network_timeout_message("00008120-00066CE114380032");
        assert!(message.contains("Wi-Fi"), "{message}");
        assert!(message.contains("USB"), "{message}");
    }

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

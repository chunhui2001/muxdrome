use idevice::{IdeviceService, lockdown::LockdownClient, provider::IdeviceProvider};
use rootcause::prelude::*;

pub struct IdeviceInfo {
    pub name: String,
    pub udid: String,
    pub device_class: String,
    pub product_type: String,
    pub marketing_name: String,
}

impl IdeviceInfo {
    pub fn new(name: String, udid: String) -> Self {
        Self {
            name,
            udid,
            device_class: String::new(),
            product_type: String::new(),
            marketing_name: String::new(),
        }
    }

    pub async fn from_device(device: &impl IdeviceProvider) -> Result<Self, Report> {
        let mut lockdown = LockdownClient::connect(device)
            .await
            .context("Failed to connect to device lockdown")?;
        let pairing = device
            .get_pairing_file()
            .await
            .context("Failed to get device pairing file")?;
        lockdown
            .start_session(&pairing)
            .await
            .context("Failed to start lockdown session")?;
        let device_name = lockdown
            .get_value(Some("DeviceName"), None)
            .await
            .context("Failed to get device name")?
            .as_string()
            .ok_or_else(|| report!("Device name is not a string"))?
            .to_string();

        let device_udid = lockdown
            .get_value(Some("UniqueDeviceID"), None)
            .await
            .context("Failed to get device UDID")?
            .as_string()
            .ok_or_else(|| report!("Device UDID is not a string"))?
            .to_string();

        Ok(Self {
            name: device_name,
            udid: device_udid,
            device_class: lockdown_string(&mut lockdown, "DeviceClass").await,
            product_type: lockdown_string(&mut lockdown, "ProductType").await,
            marketing_name: lockdown_string(&mut lockdown, "MarketingName").await,
        })
    }

    /// Marketing name when lockdown reports it; otherwise the ProductType identifier.
    pub fn model_label(&self) -> String {
        if !self.marketing_name.is_empty() {
            self.marketing_name.clone()
        } else if !self.product_type.is_empty() {
            self.product_type.clone()
        } else {
            String::new()
        }
    }
}

async fn lockdown_string(lockdown: &mut LockdownClient, key: &str) -> String {
    match lockdown.get_value(Some(key), None).await {
        Ok(value) => value
            .as_string()
            .map(str::trim)
            .filter(|text| !text.is_empty())
            .unwrap_or("")
            .to_string(),
        Err(_) => String::new(),
    }
}

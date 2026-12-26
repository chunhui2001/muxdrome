use super::middleware::WasmProxyMiddleware;
use plist::Dictionary;
use plist_macro::plist_to_xml_string;
use plist_macro::pretty_print_dictionary;
#[cfg(not(feature = "wasm"))]
use reqwest::Certificate;
use reqwest::{
    ClientBuilder,
    header::{HeaderMap, HeaderValue},
};
use reqwest_middleware::ClientBuilder as MwClientBuilder;
use rootcause::prelude::*;
use tracing::debug;
use tracing::warn;

#[cfg(not(feature = "wasm"))]
use crate::sideload::cert_identity::APPLE_ROOT;
use crate::{
    SideloadError,
    anisette::{AnisetteClientInfo, sanitize_gsa_client_info},
    util::plist::PlistDataExtract,
};

const URL_BAG: &str = "https://gsa.apple.com/grandslam/GsService2/lookup";
const XCODE_VERSION_CURRENT: &str = "27.0 (27A5218g)";
const XCODE_VERSION_SIERRA: &str = "8.3.3 (8E3004b)";
const XCODE_VERSION_HIGH_SIERRA: &str = "9.4.1 (9F2000)";
const XCODE_VERSION_MOJAVE: &str = "10.3 (10G8)";
const XCODE_VERSION_CATALINA: &str = "11.7 (11E801a)";

/// Xcode version that matches the OS advertised in Anisette `client_info`.
fn xcode_version_for_client_info(client_info: &str) -> &'static str {
    match os_version_from_client_info(client_info) {
        Some(v) if v.starts_with("10.12") => XCODE_VERSION_SIERRA,
        Some(v) if v.starts_with("10.13") => XCODE_VERSION_HIGH_SIERRA,
        Some(v) if v.starts_with("10.14") => XCODE_VERSION_MOJAVE,
        Some(v) if v.starts_with("10.15") => XCODE_VERSION_CATALINA,
        _ => XCODE_VERSION_CURRENT,
    }
}

/// Parse `<Model> <OSName;version;build> <...>` and return the OS version.
fn os_version_from_client_info(client_info: &str) -> Option<&str> {
    for part in client_info.split('>') {
        let part = part.trim().trim_start_matches('<').trim();
        let mut segs = part.splitn(3, ';');
        let Some(name) = segs.next() else {
            continue;
        };
        let Some(ver) = segs.next() else {
            continue;
        };
        let name = name.trim();
        let ver = ver.trim();
        if ver.is_empty() || !ver.as_bytes().first().is_some_and(|b| b.is_ascii_digit()) {
            continue;
        }
        if !name.to_ascii_lowercase().contains("os") {
            continue;
        }
        return Some(ver);
    }
    None
}

pub struct GrandSlam {
    pub client: reqwest_middleware::ClientWithMiddleware,
    pub client_info: AnisetteClientInfo,
    url_bag: Dictionary,
}

impl GrandSlam {
    /// Create a new GrandSlam instance
    ///
    /// # Arguments
    /// - `client`: The reqwest client to use for requests
    pub async fn new(
        client_info: AnisetteClientInfo,
        debug: bool,
        proxy_url: Option<String>,
    ) -> Result<Self, Report> {
        let client =
            Self::build_reqwest_client(debug, proxy_url).context("Failed to build HTTP client")?;
        let base_headers = Self::base_headers(&client_info, false)?;
        let url_bag = Self::fetch_url_bag(&client, base_headers).await?;
        Ok(Self {
            client,
            client_info,
            url_bag,
        })
    }

    /// Fetch the URL bag from GrandSlam and cache it
    pub async fn fetch_url_bag(
        client: &reqwest_middleware::ClientWithMiddleware,
        base_headers: HeaderMap,
    ) -> Result<Dictionary, Report> {
        debug!("Fetching URL bag from GrandSlam");
        log_curl("GET", URL_BAG, &base_headers, None);
        let resp = client
            .get(URL_BAG)
            .headers(base_headers)
            .send()
            .await
            .context("Failed to fetch URL Bag")?
            .text()
            .await
            .context("Failed to read URL Bag response text")?;

        let dict: Dictionary =
            plist::from_bytes(resp.as_bytes()).context("Failed to parse URL Bag plist")?;
        let urls = dict
            .get("urls")
            .and_then(|v| v.as_dictionary())
            .cloned()
            .ok_or_else(|| report!("URL Bag plist missing 'urls' dictionary"))?;

        Ok(urls)
    }

    pub fn get_url(&self, key: &str) -> Result<String, Report> {
        let url = self
            .url_bag
            .get_string(key)
            .context("Unable to find key in URL bag")?;
        Ok(url)
    }

    pub fn get(&self, url: &str) -> Result<reqwest_middleware::RequestBuilder, Report> {
        let builder = self
            .client
            .get(url)
            .headers(Self::base_headers(&self.client_info, false)?);

        Ok(builder)
    }

    pub fn get_sms(&self, url: &str) -> Result<reqwest_middleware::RequestBuilder, Report> {
        let builder = self
            .client
            .get(url)
            .headers(Self::base_headers(&self.client_info, true)?);

        Ok(builder)
    }

    pub fn put_sms(&self, url: &str) -> Result<reqwest_middleware::RequestBuilder, Report> {
        let builder = self
            .client
            .put(url)
            .headers(Self::base_headers(&self.client_info, true)?);

        Ok(builder)
    }

    pub fn post(&self, url: &str) -> Result<reqwest_middleware::RequestBuilder, Report> {
        let builder = self
            .client
            .post(url)
            .headers(Self::base_headers(&self.client_info, false)?);

        Ok(builder)
    }

    pub fn post_sms(&self, url: &str) -> Result<reqwest_middleware::RequestBuilder, Report> {
        let builder = self
            .client
            .post(url)
            .headers(Self::base_headers(&self.client_info, true)?);

        Ok(builder)
    }

    pub fn patch(&self, url: &str) -> Result<reqwest_middleware::RequestBuilder, Report> {
        let builder = self
            .client
            .patch(url)
            .headers(Self::base_headers(&self.client_info, false)?);

        Ok(builder)
    }

    pub async fn plist_request(
        &self,
        url: &str,
        body: &Dictionary,
        additional_headers: Option<HeaderMap>,
        retry_limit: Option<u32>,
    ) -> Result<Dictionary, Report> {
        let body_xml = plist_to_xml_string(body);
        let mut curl_headers = Self::base_headers(&self.client_info, false)?;
        if let Some(extra) = &additional_headers {
            for (name, value) in extra.iter() {
                curl_headers.insert(name.clone(), value.clone());
            }
        }
        log_curl("POST", url, &curl_headers, Some(body_xml.as_str()));

        let result = self
            .post(url)?
            .headers(
                additional_headers
                    .clone()
                    .unwrap_or_else(reqwest::header::HeaderMap::new),
            )
            .body(body_xml)
            .send()
            .await
            .context("Failed to send grandslam request")?;

        if let Some(retries) = retry_limit
            && result.status() == reqwest::StatusCode::TOO_MANY_REQUESTS
        {
            if retries > 0 {
                warn!(
                    "Received 429 Too Many Requests, retrying request ({} retries left)",
                    retries
                );
                return Box::pin(self.plist_request(
                    url,
                    body,
                    additional_headers,
                    Some(retries - 1),
                ))
                .await;
            } else {
                bail!("Received 429 Too Many Requests, no retries left");
            }
        }

        let resp = result
            .error_for_status()
            .context("Received error response from grandslam")?
            .text()
            .await
            .context("Failed to read grandslam response as text")?;

        let dict: Dictionary = plist::from_bytes(resp.as_bytes())
            .context("Failed to parse grandslam response plist")
            .attach_with(|| resp.clone())?;

        let response_plist = dict
            .get("Response")
            .and_then(|v| v.as_dictionary())
            .cloned()
            .ok_or_else(|| {
                report!("grandslam response missing 'Response'")
                    .attach(pretty_print_dictionary(&dict))
            })?;

        Ok(response_plist)
    }

    fn base_headers(
        client_info: &AnisetteClientInfo,
        sms: bool,
    ) -> Result<reqwest::header::HeaderMap, Report> {
        let mut headers = reqwest::header::HeaderMap::new();
        if !sms {
            headers.insert("Content-Type", HeaderValue::from_static("text/x-xml-plist"));
            headers.insert("Accept", HeaderValue::from_static("text/x-xml-plist"));
        } else {
            headers.insert("Content-Type", HeaderValue::from_static("application/json"));
            headers.insert("Accept", HeaderValue::from_static("application/json"));
        }
        let client_info_header = sanitize_gsa_client_info(&client_info.client_info);
        headers.insert(
            "X-Mme-Client-Info",
            HeaderValue::from_str(&client_info_header)?,
        );
        headers.insert(
            "User-Agent",
            HeaderValue::from_str(&client_info.user_agent)?,
        );
        headers.insert(
            "X-Xcode-Version",
            HeaderValue::from_static(xcode_version_for_client_info(&client_info_header)),
        );
        headers.insert(
            "X-Apple-App-Info",
            HeaderValue::from_static("com.apple.gs.xcode.auth"),
        );
        headers.insert(
            reqwest::header::CONNECTION,
            HeaderValue::from_static("close"),
        );

        Ok(headers)
    }

    /// Build a reqwest client with the Apple root certificate
    ///
    /// # Arguments
    /// - `debug`: DANGER, If true, accept invalid certificates and enable verbose connection logging
    /// # Errors
    /// Returns an error if the reqwest client cannot be built
    pub fn build_reqwest_client(
        #[cfg(not(feature = "wasm"))] debug: bool,
        #[cfg(feature = "wasm")] _debug: bool,
        proxy_url: Option<String>,
    ) -> Result<reqwest_middleware::ClientWithMiddleware, Report> {
        #[cfg(not(feature = "wasm"))]
        let cert = Certificate::from_der(APPLE_ROOT)?;
        #[cfg(not(feature = "wasm"))]
        let client = ClientBuilder::new()
            .add_root_certificate(cert)
            .http1_title_case_headers()
            .danger_accept_invalid_certs(debug)
            .connection_verbose(debug)
            // .pool_max_idle_per_host(0)
            .build()?;
        #[cfg(feature = "wasm")]
        let client = ClientBuilder::new().build()?;

        let builder = MwClientBuilder::new(client);
        let builder = if let Some(proxy_url) = proxy_url {
            builder.with(WasmProxyMiddleware::new(proxy_url))
        } else {
            builder
        };
        Ok(builder.build())
    }
}

/// When `MUXDROME_CURL_LOG` or `ISIDELOAD_CURL_LOG` is set → `info`; else `debug`.
/// Request body is redacted unless `DEBUG_SENSITIVE` is set (may contain SRP / account material).
fn log_curl(method: &str, url: &str, headers: &HeaderMap, body: Option<&str>) {
    let curl = format_as_curl(method, url, headers, body);
    if std::env::var_os("MUXDROME_CURL_LOG").is_some()
        || std::env::var_os("ISIDELOAD_CURL_LOG").is_some()
    {
        log::info!("{curl}");
    } else {
        log::debug!("{curl}");
    }
}

fn debug_sensitive_enabled() -> bool {
    matches!(
        std::env::var("DEBUG_SENSITIVE").ok().as_deref(),
        Some("1" | "true" | "TRUE")
    )
}

fn is_sensitive_header(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    matches!(
        lower.as_str(),
        "authorization"
            | "cookie"
            | "set-cookie"
            | "x-apple-i-md"
            | "x-apple-i-md-m"
            | "x-apple-i-md-lu"
            | "x-apple-i-md-rinfo"
            | "x-mme-device-id"
    ) || lower.contains("token")
        || lower.contains("cookie")
        || lower.contains("auth")
        || lower.contains("secret")
        || lower.contains("password")
}

fn format_as_curl(method: &str, url: &str, headers: &HeaderMap, body: Option<&str>) -> String {
    format_as_curl_with_sensitive(method, url, headers, body, debug_sensitive_enabled())
}

fn format_as_curl_with_sensitive(
    method: &str,
    url: &str,
    headers: &HeaderMap,
    body: Option<&str>,
    include_sensitive: bool,
) -> String {
    let mut out = format!("curl -X {method} {}", shell_single_quote(url));
    for (name, value) in headers.iter() {
        let name_str = name.as_str();
        let display_value = if !include_sensitive && is_sensitive_header(name_str) {
            "<redacted>"
        } else {
            value.to_str().unwrap_or("<non-utf8>")
        };
        out.push_str(" \\\n  -H ");
        out.push_str(&shell_single_quote(&format!("{name_str}: {display_value}")));
    }
    if let Some(body) = body {
        out.push_str(" \\\n  --data-binary ");
        if include_sensitive {
            out.push_str(&shell_single_quote(body));
        } else {
            out.push_str(&shell_single_quote(
                "<redacted; set DEBUG_SENSITIVE=1 to include body>",
            ));
        }
    }
    out
}

fn shell_single_quote(value: &str) -> String {
    format!("'{}'", value.replace('\'', "'\\''"))
}

pub trait GrandSlamErrorChecker {
    fn check_grandslam_error(self) -> Result<Dictionary, Report<SideloadError>>;
}

impl GrandSlamErrorChecker for Dictionary {
    fn check_grandslam_error(self) -> Result<Self, Report<SideloadError>> {
        let result = match self.get("Status") {
            Some(plist::Value::Dictionary(d)) => d,
            _ => &self,
        };

        if result.get_signed_integer("ec").unwrap_or(0) != 0 {
            bail!(SideloadError::AuthWithMessage(
                result.get_signed_integer("ec").unwrap_or(-1),
                result.get_str("em").unwrap_or("Unknown error").to_string(),
            ))
        }

        Ok(self)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn curl_redacts_sensitive_headers_and_body_by_default() {
        let mut headers = HeaderMap::new();
        headers.insert("content-type", HeaderValue::from_static("text/x-xml-plist"));
        headers.insert("x-apple-i-md", HeaderValue::from_static("fake-md-material"));
        headers.insert(
            "x-apple-gs-token",
            HeaderValue::from_static("fake-gs-token"),
        );
        headers.insert("cookie", HeaderValue::from_static("fake-cookie-val"));

        let out = format_as_curl_with_sensitive(
            "POST",
            "https://gsa.apple.com/grandslam/GsService2",
            &headers,
            Some("<plist><dict><key>fake</key><string>secret-body</string></dict></plist>"),
            false,
        );

        assert!(out.contains("content-type: text/x-xml-plist"));
        assert!(out.contains("x-apple-i-md: <redacted>"));
        assert!(out.contains("x-apple-gs-token: <redacted>"));
        assert!(out.contains("cookie: <redacted>"));
        assert!(out.contains("<redacted; set DEBUG_SENSITIVE=1 to include body>"));
        assert!(!out.contains("fake-md-material"));
        assert!(!out.contains("fake-gs-token"));
        assert!(!out.contains("fake-cookie-val"));
        assert!(!out.contains("secret-body"));
    }

    #[test]
    fn curl_includes_sensitive_values_when_explicitly_enabled() {
        let mut headers = HeaderMap::new();
        headers.insert("x-apple-i-md", HeaderValue::from_static("fake-md-material"));

        let out = format_as_curl_with_sensitive(
            "POST",
            "https://gsa.apple.com/grandslam/GsService2",
            &headers,
            Some("<plist>fake-body</plist>"),
            true,
        );

        assert!(out.contains("x-apple-i-md: fake-md-material"));
        assert!(out.contains("<plist>fake-body</plist>"));
    }

    #[test]
    fn xcode_version_matches_sierra_client_info() {
        let sierra =
            "<MacBookPro13,3> <Mac OS X;10.12.6;16G29> <com.apple.AuthKit/1 (com.apple.akd/1.0)>";
        assert_eq!(os_version_from_client_info(sierra), Some("10.12.6"));
        assert_eq!(xcode_version_for_client_info(sierra), XCODE_VERSION_SIERRA);
        assert_ne!(xcode_version_for_client_info(sierra), XCODE_VERSION_CURRENT);
    }

    #[test]
    fn xcode_version_matches_macos_27_client_info() {
        let recent = "<Mac15,7> <macOS;27.0;25A353> <com.apple.AuthKit/1 (com.apple.akd/1.0)>";
        assert_eq!(os_version_from_client_info(recent), Some("27.0"));
        assert_eq!(xcode_version_for_client_info(recent), XCODE_VERSION_CURRENT);
        let sanitized = sanitize_gsa_client_info(recent);
        assert_eq!(
            sanitized,
            "<Mac15,7> <Mac OS X;27.0;25A353> <com.apple.AuthKit/1 (com.apple.akd/1.0)>"
        );
        assert_eq!(os_version_from_client_info(&sanitized), Some("27.0"));
        assert_eq!(
            xcode_version_for_client_info(&sanitized),
            XCODE_VERSION_CURRENT
        );
        assert_eq!(
            xcode_version_for_client_info(&sanitized),
            xcode_version_for_client_info(recent)
        );
    }

    #[test]
    fn gsa_headers_rewrite_macos_os_label() {
        let info = AnisetteClientInfo {
            client_info: "<Mac15,7> <macOS;27.0;25A353> <com.apple.AuthKit/1 (com.apple.akd/1.0)>"
                .into(),
            user_agent: "akd/1.0".into(),
        };
        let headers = GrandSlam::base_headers(&info, false).unwrap();
        let client = headers.get("X-Mme-Client-Info").unwrap().to_str().unwrap();
        assert!(client.contains("<Mac OS X;27.0;"), "{client}");
        assert!(!client.contains("<macOS;"), "{client}");
        assert_eq!(
            headers.get("X-Xcode-Version").unwrap().to_str().unwrap(),
            XCODE_VERSION_CURRENT
        );
    }
}

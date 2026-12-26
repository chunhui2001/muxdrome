//! Single keychain vault for muxdrome secrets.
//!
//! macOS prompts once per keychain *item*. Password, Anisette state, and the
//! development-cert private key used to be separate items, so `sign` could ask
//! for the login keychain password three times. They now live in one JSON blob
//! (`service=muxdrome`, account=`secrets`), with an in-process cache so later
//! reads in the same run do not touch the keychain again.
//!
//! Legacy per-key items are migrated into the vault on first read / warmup.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};

use anyhow::{Result as AnyResult, anyhow};
use isideload::util::storage::SideloadingStorage;
use keyring::Entry;
use rootcause::prelude::*;

/// Keychain service name shared by password, Anisette, and cert keys.
pub const KEYCHAIN_SERVICE: &str = "muxdrome";

/// Keychain account name for the consolidated JSON map.
const VAULT_ACCOUNT: &str = "secrets";

#[derive(Clone)]
pub struct VaultStorage {
    inner: Arc<VaultInner>,
}

struct VaultInner {
    service: String,
    /// `None` = not loaded from the keychain yet.
    cache: Mutex<Option<HashMap<String, String>>>,
}

impl VaultStorage {
    /// Process-wide vault for the muxdrome keychain service.
    pub fn muxdrome() -> Self {
        static SHARED: OnceLock<Arc<VaultInner>> = OnceLock::new();
        let inner = SHARED
            .get_or_init(|| Arc::new(VaultInner::new(KEYCHAIN_SERVICE.to_string())))
            .clone();
        Self { inner }
    }

    /// Prefetch keys (migrating legacy items) with a single vault write at the end.
    ///
    /// Call once at the start of `sign` / `certs` so password, Anisette, and
    /// cert material share one keychain unlock cycle as much as the OS allows.
    pub fn warmup(&self, keys: &[&str]) -> AnyResult<()> {
        self.inner
            .warmup(keys)
            .map_err(|err| anyhow!("keychain vault warmup failed: {err}"))
    }

    /// Vault keys whose names start with `prefix` (after the vault is loaded).
    pub fn keys_with_prefix(&self, prefix: &str) -> AnyResult<Vec<String>> {
        self.inner
            .keys_with_prefix(prefix)
            .map_err(|err| anyhow!("keychain vault list failed: {err}"))
    }
}

impl VaultInner {
    fn new(service: String) -> Self {
        Self {
            service,
            cache: Mutex::new(None),
        }
    }

    fn vault_entry(&self) -> Result<Entry, Report> {
        Entry::new(&self.service, VAULT_ACCOUNT)
            .map_err(|err| report!("keychain vault entry: {err}"))
    }

    fn legacy_entry(&self, key: &str) -> Result<Entry, Report> {
        Entry::new(&self.service, key).map_err(|err| report!("keychain entry {key}: {err}"))
    }

    fn lock_cache(
        &self,
    ) -> Result<std::sync::MutexGuard<'_, Option<HashMap<String, String>>>, Report> {
        Ok(self
            .cache
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()))
    }

    fn ensure_loaded(&self) -> Result<(), Report> {
        let mut guard = self.lock_cache()?;
        if guard.is_some() {
            return Ok(());
        }
        let map = match self.vault_entry()?.get_password() {
            Ok(json) => parse_vault_json(&json),
            Err(keyring::Error::NoEntry) => HashMap::new(),
            Err(err) => {
                return Err(report!("failed to read keychain vault: {err}"));
            }
        };
        *guard = Some(map);
        Ok(())
    }

    fn persist(map: &HashMap<String, String>, entry: &Entry) -> Result<(), Report> {
        let json = serde_json::to_string(map)
            .map_err(|err| report!("failed to serialize keychain vault: {err}"))?;
        entry
            .set_password(&json)
            .map_err(|err| report!("failed to write keychain vault: {err}"))?;
        Ok(())
    }

    fn read_legacy(&self, key: &str) -> Result<Option<String>, Report> {
        match self.legacy_entry(key)?.get_password() {
            Ok(value) => Ok(Some(value)),
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(err) => Err(report!("failed to read legacy keychain item {key}: {err}")),
        }
    }

    fn delete_legacy(&self, key: &str) {
        if let Ok(entry) = self.legacy_entry(key) {
            let _ = entry.delete_credential();
        }
    }

    fn warmup(&self, keys: &[&str]) -> Result<(), Report> {
        self.ensure_loaded()?;
        let mut dirty = false;
        {
            let mut guard = self.lock_cache()?;
            let map = guard
                .as_mut()
                .ok_or_else(|| report!("keychain vault cache missing after load"))?;
            for key in keys {
                if map.contains_key(*key) {
                    continue;
                }
                if let Some(value) = self.read_legacy(key)? {
                    map.insert((*key).to_string(), value);
                    self.delete_legacy(key);
                    dirty = true;
                }
            }
        }
        if dirty {
            let guard = self.lock_cache()?;
            let map = guard
                .as_ref()
                .ok_or_else(|| report!("keychain vault cache missing after migrate"))?;
            Self::persist(map, &self.vault_entry()?)?;
            log::info!("migrated legacy keychain items into vault account {VAULT_ACCOUNT}");
        }
        Ok(())
    }

    fn store_value(&self, key: &str, value: &str) -> Result<(), Report> {
        self.ensure_loaded()?;
        let entry = self.vault_entry()?;
        let mut guard = self.lock_cache()?;
        let map = guard
            .as_mut()
            .ok_or_else(|| report!("keychain vault cache missing after load"))?;
        map.insert(key.to_string(), value.to_string());
        Self::persist(map, &entry)?;
        // Best-effort cleanup if a legacy item still exists.
        drop(guard);
        self.delete_legacy(key);
        Ok(())
    }

    fn retrieve_value(&self, key: &str) -> Result<Option<String>, Report> {
        self.ensure_loaded()?;
        {
            let guard = self.lock_cache()?;
            if let Some(map) = guard.as_ref() {
                if let Some(value) = map.get(key) {
                    return Ok(Some(value.clone()));
                }
            }
        }
        // Transparent migration for callers that skip warmup.
        if let Some(value) = self.read_legacy(key)? {
            self.store_value(key, &value)?;
            return Ok(Some(value));
        }
        Ok(None)
    }

    fn delete_value(&self, key: &str) -> Result<bool, Report> {
        self.ensure_loaded()?;
        let entry = self.vault_entry()?;
        let mut removed;
        {
            let mut guard = self.lock_cache()?;
            let map = guard
                .as_mut()
                .ok_or_else(|| report!("keychain vault cache missing after load"))?;
            removed = map.remove(key).is_some();
            if removed {
                Self::persist(map, &entry)?;
            }
        }
        match self.legacy_entry(key)?.delete_credential() {
            Ok(()) => removed = true,
            Err(keyring::Error::NoEntry) => {}
            Err(err) => {
                return Err(report!(
                    "failed to delete legacy keychain item {key}: {err}"
                ));
            }
        }
        Ok(removed)
    }

    fn keys_with_prefix(&self, prefix: &str) -> Result<Vec<String>, Report> {
        self.ensure_loaded()?;
        let guard = self.lock_cache()?;
        let Some(map) = guard.as_ref() else {
            return Ok(Vec::new());
        };
        Ok(map
            .keys()
            .filter(|key| key.starts_with(prefix))
            .cloned()
            .collect())
    }
}

impl SideloadingStorage for VaultStorage {
    fn store(&self, key: &str, value: &str) -> Result<(), Report> {
        self.inner.store_value(key, value)
    }

    fn retrieve(&self, key: &str) -> Result<Option<String>, Report> {
        self.inner.retrieve_value(key)
    }

    fn delete(&self, key: &str) -> Result<bool, Report> {
        self.inner.delete_value(key)
    }
}

fn parse_vault_json(json: &str) -> HashMap<String, String> {
    match serde_json::from_str::<HashMap<String, String>>(json) {
        Ok(map) => map,
        Err(err) => {
            log::warn!("keychain vault JSON is invalid ({err}); starting empty");
            HashMap::new()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_vault_json_reads_map() {
        let map = parse_vault_json(r#"{"password:a@b.c":"secret","ani_state":"abc"}"#);
        assert_eq!(
            map.get("password:a@b.c").map(String::as_str),
            Some("secret")
        );
        assert_eq!(map.get("ani_state").map(String::as_str), Some("abc"));
        assert!(
            map.keys()
                .any(|key| key == "ani_state" || key.starts_with("ani_state:"))
        );
    }

    #[test]
    fn parse_vault_json_tolerates_garbage() {
        let map = parse_vault_json("not-json");
        assert!(map.is_empty());
    }
}

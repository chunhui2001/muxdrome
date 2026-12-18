//! Optional `--bundle-id` / `--name` rewrites applied to a copy of the IPA
//! before `sign` / `install`. The original archive is never modified.

use std::collections::HashMap;
use std::fs::File;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use anyhow::{anyhow, bail, Context, Result};
use plist::{Dictionary, Value};
use zip::write::SimpleFileOptions;
use zip::{ZipArchive, ZipWriter};

/// User-supplied identity overrides. Empty means Phase 1 behavior.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AppOverrides {
    pub bundle_id: Option<String>,
    pub name: Option<String>,
}

/// IPA path ready for `sign_app`. Temp copies are deleted on drop.
#[derive(Debug)]
pub struct PreparedIpa {
    pub path: PathBuf,
    temp: Option<PathBuf>,
}

impl Drop for PreparedIpa {
    fn drop(&mut self) {
        if let Some(path) = self.temp.take() {
            let _ = std::fs::remove_file(path);
        }
    }
}

impl AppOverrides {
    pub fn is_empty(&self) -> bool {
        self.bundle_id.is_none() && self.name.is_none()
    }

    /// Reject illegal flags before talking to Apple. Trims stored values.
    pub fn validate(&mut self) -> Result<()> {
        if let Some(bundle_id) = self.bundle_id.as_deref() {
            self.bundle_id = Some(validate_bundle_id(bundle_id)?);
        }
        if let Some(name) = self.name.as_deref() {
            self.name = Some(validate_display_name(name)?);
        }
        Ok(())
    }
}

pub fn validate_bundle_id(raw: &str) -> Result<String> {
    let id = raw.trim();
    if id.is_empty() {
        bail!("--bundle-id is empty; pass a reverse-DNS identifier such as com.example.app");
    }
    if id.chars().any(char::is_whitespace) {
        bail!("--bundle-id must not contain spaces: {id}");
    }
    if id.len() > 255 {
        bail!("--bundle-id is longer than 255 characters");
    }
    let segments: Vec<&str> = id.split('.').collect();
    if segments.len() < 2 {
        bail!("--bundle-id must look like reverse DNS (example: com.example.app), got {id}");
    }
    for segment in segments {
        if segment.is_empty() {
            bail!("--bundle-id has an empty segment: {id}");
        }
        if !segment
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || ch == '-')
        {
            bail!("--bundle-id contains invalid characters: {id}");
        }
        if segment.starts_with('-') || segment.ends_with('-') {
            bail!("--bundle-id segments must not start or end with '-': {id}");
        }
    }
    Ok(id.to_string())
}

pub fn validate_display_name(raw: &str) -> Result<String> {
    let name = raw.trim();
    if name.is_empty() {
        bail!("--name is empty; pass the home-screen display name");
    }
    Ok(name.to_string())
}

/// Validate overrides and, when needed, write a rewritten IPA copy.
pub fn prepare_ipa(ipa: &Path, overrides: &AppOverrides) -> Result<PreparedIpa> {
    if overrides.is_empty() {
        return Ok(PreparedIpa {
            path: ipa.to_path_buf(),
            temp: None,
        });
    }

    let mut archive = open_ipa(ipa)?;
    let app_prefix = main_app_prefix(&mut archive)?;
    let main_plist_name = format!("{app_prefix}Info.plist");
    let original = read_plist_from_zip(&mut archive, &main_plist_name)?;
    let original_id = plist_string(&original, "CFBundleIdentifier").unwrap_or_default();
    let original_name = display_name_of(&original);

    if let Some(new_id) = overrides.bundle_id.as_deref() {
        if original_id.is_empty() {
            bail!("invalid IPA: main Info.plist has no CFBundleIdentifier");
        }
        log::info!("bundle_id override: {original_id} → {new_id}");
    }
    if let Some(new_name) = overrides.name.as_deref() {
        let before = if original_name.is_empty() {
            "-"
        } else {
            original_name.as_str()
        };
        log::info!("name override: {before} → {new_name}");
    }

    let patches = collect_plist_patches(&mut archive, &app_prefix, &original_id, overrides)?;
    let temp = temp_ipa_path()?;
    write_patched_ipa(&mut archive, &temp, &patches)
        .with_context(|| format!("failed to write overridden IPA {}", temp.display()))?;
    Ok(PreparedIpa {
        path: temp.clone(),
        temp: Some(temp),
    })
}

fn open_ipa(ipa: &Path) -> Result<ZipArchive<File>> {
    let file =
        File::open(ipa).map_err(|err| anyhow!("failed to open IPA {}: {err}", ipa.display()))?;
    ZipArchive::new(file).map_err(|err| anyhow!("invalid IPA: {err}"))
}

fn main_app_prefix(archive: &mut ZipArchive<File>) -> Result<String> {
    let mut apps = Vec::new();
    for index in 0..archive.len() {
        let entry = archive
            .by_index(index)
            .map_err(|err| anyhow!("invalid IPA: {err}"))?;
        let name = zip_entry_name(&entry)?;
        if let Some(prefix) = payload_app_prefix(&name) {
            if !apps.iter().any(|item| item == &prefix) {
                apps.push(prefix);
            }
        }
    }
    match apps.as_slice() {
        [one] => Ok(one.clone()),
        [] => bail!("invalid IPA: no Payload/*.app bundle"),
        _ => bail!("invalid IPA: multiple .app directories in Payload"),
    }
}

fn zip_entry_name(entry: &zip::read::ZipFile<'_, File>) -> Result<String> {
    entry
        .name()
        .map(|name| name.replace('\\', "/"))
        .map_err(|err| anyhow!("invalid IPA: {err}"))
}

fn payload_app_prefix(name: &str) -> Option<String> {
    let rest = name.strip_prefix("Payload/")?;
    let app = rest.split('/').next()?;
    if app.ends_with(".app") && !app.is_empty() {
        Some(format!("Payload/{app}/"))
    } else {
        None
    }
}

fn collect_plist_patches(
    archive: &mut ZipArchive<File>,
    app_prefix: &str,
    original_id: &str,
    overrides: &AppOverrides,
) -> Result<HashMap<String, Vec<u8>>> {
    let mut patches = HashMap::new();
    let names: Vec<String> = (0..archive.len())
        .map(|index| {
            archive
                .by_index(index)
                .map_err(|err| anyhow!("invalid IPA: {err}"))
                .and_then(|entry| zip_entry_name(&entry))
        })
        .collect::<Result<Vec<_>>>()?;

    for name in names {
        if !is_override_plist(&name, app_prefix) {
            continue;
        }
        let mut info = read_plist_from_zip(archive, &name)?;
        let is_main = name == format!("{app_prefix}Info.plist");
        if is_main {
            apply_main_overrides(&mut info, overrides);
        } else if let Some(new_id) = overrides.bundle_id.as_deref() {
            rewrite_extension_id(&mut info, original_id, new_id);
        } else {
            continue;
        }
        patches.insert(name, encode_plist(&info)?);
    }
    Ok(patches)
}

fn is_override_plist(name: &str, app_prefix: &str) -> bool {
    if name == format!("{app_prefix}Info.plist") {
        return true;
    }
    let Some(rest) = name.strip_prefix(app_prefix) else {
        return false;
    };
    (rest.starts_with("PlugIns/") || rest.starts_with("Extensions/"))
        && rest.ends_with("/Info.plist")
}

fn apply_main_overrides(info: &mut Dictionary, overrides: &AppOverrides) {
    if let Some(new_id) = overrides.bundle_id.as_deref() {
        rewrite_bundle_identifier(info, new_id);
    }
    if let Some(new_name) = overrides.name.as_deref() {
        info.insert(
            "CFBundleDisplayName".to_string(),
            Value::String(new_name.to_string()),
        );
        info.insert(
            "CFBundleName".to_string(),
            Value::String(new_name.to_string()),
        );
    }
}

fn rewrite_extension_id(info: &mut Dictionary, original_id: &str, new_id: &str) {
    let Some(current) = plist_string(info, "CFBundleIdentifier") else {
        return;
    };
    if current == original_id {
        rewrite_bundle_identifier(info, new_id);
        return;
    }
    if let Some(suffix) = current.strip_prefix(original_id) {
        if suffix.starts_with('.') {
            rewrite_bundle_identifier(info, &format!("{new_id}{suffix}"));
        }
    }
}

fn rewrite_bundle_identifier(info: &mut Dictionary, new_id: &str) {
    let old_id = plist_string(info, "CFBundleIdentifier");
    if let (Some(old), Some(Value::Array(tasks))) = (
        old_id.as_deref(),
        info.get_mut("BGTaskSchedulerPermittedIdentifiers"),
    ) {
        for task in tasks.iter_mut() {
            if let Value::String(task_id) = task {
                if task_id.contains(old) {
                    *task_id = task_id.replace(old, new_id);
                }
            }
        }
    }
    info.insert(
        "CFBundleIdentifier".to_string(),
        Value::String(new_id.to_string()),
    );
}

fn display_name_of(info: &Dictionary) -> String {
    plist_string(info, "CFBundleDisplayName")
        .or_else(|| plist_string(info, "CFBundleName"))
        .unwrap_or_default()
}

fn plist_string(info: &Dictionary, key: &str) -> Option<String> {
    info.get(key)
        .and_then(Value::as_string)
        .map(ToString::to_string)
}

fn read_plist_from_zip(archive: &mut ZipArchive<File>, name: &str) -> Result<Dictionary> {
    let mut entry = archive
        .by_name(name)
        .map_err(|err| anyhow!("invalid IPA: missing {name}: {err}"))?;
    let mut bytes = Vec::new();
    entry
        .read_to_end(&mut bytes)
        .map_err(|err| anyhow!("invalid IPA: failed to read {name}: {err}"))?;
    plist::from_bytes(&bytes).map_err(|err| anyhow!("invalid IPA: {name} is not a plist: {err}"))
}

fn encode_plist(info: &Dictionary) -> Result<Vec<u8>> {
    let mut bytes = Vec::new();
    plist::to_writer_binary(&mut bytes, info)
        .map_err(|err| anyhow!("failed to encode Info.plist: {err}"))?;
    Ok(bytes)
}

fn write_patched_ipa(
    archive: &mut ZipArchive<File>,
    dest: &Path,
    patches: &HashMap<String, Vec<u8>>,
) -> Result<()> {
    let file =
        File::create(dest).map_err(|err| anyhow!("failed to create {}: {err}", dest.display()))?;
    let mut writer = ZipWriter::new(file);
    for index in 0..archive.len() {
        let mut entry = archive
            .by_index(index)
            .map_err(|err| anyhow!("invalid IPA: {err}"))?;
        let name = zip_entry_name(&entry)?;
        let options = SimpleFileOptions::default()
            .compression_method(entry.compression())
            .unix_permissions(entry.unix_mode().unwrap_or(if entry.is_dir() {
                0o755
            } else {
                0o644
            }));
        if name.ends_with('/') || entry.is_dir() {
            writer
                .add_directory(name.trim_end_matches('/'), options)
                .map_err(|err| anyhow!("failed to copy IPA directory {name}: {err}"))?;
            continue;
        }
        writer
            .start_file(&name, options)
            .map_err(|err| anyhow!("failed to write IPA entry {name}: {err}"))?;
        if let Some(patched) = patches.get(&name) {
            writer
                .write_all(patched)
                .map_err(|err| anyhow!("failed to write patched {name}: {err}"))?;
        } else {
            std::io::copy(&mut entry, &mut writer)
                .map_err(|err| anyhow!("failed to copy IPA entry {name}: {err}"))?;
        }
    }
    writer
        .finish()
        .map_err(|err| anyhow!("failed to finish overridden IPA: {err}"))?;
    Ok(())
}

fn temp_ipa_path() -> Result<PathBuf> {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_nanos())
        .unwrap_or(0);
    Ok(std::env::temp_dir().join(format!(
        "muxdrome-override-{}-{nanos}.ipa",
        std::process::id()
    )))
}

/// Read main-app identity from an IPA. Used by tests.
#[cfg(test)]
pub fn read_main_identity(ipa: &Path) -> Result<(String, String)> {
    let mut archive = open_ipa(ipa)?;
    let prefix = main_app_prefix(&mut archive)?;
    let info = read_plist_from_zip(&mut archive, &format!("{prefix}Info.plist"))?;
    Ok((
        plist_string(&info, "CFBundleIdentifier").unwrap_or_default(),
        display_name_of(&info),
    ))
}

#[cfg(test)]
pub fn write_test_ipa(
    path: &Path,
    main: Dictionary,
    extensions: &[(&str, Dictionary)],
) -> Result<()> {
    let file = File::create(path)?;
    let mut zip = ZipWriter::new(file);
    let dir = SimpleFileOptions::default().unix_permissions(0o755);
    zip.add_directory("Payload/Demo.app", dir)?;
    zip.start_file(
        "Payload/Demo.app/Info.plist",
        SimpleFileOptions::default().unix_permissions(0o644),
    )?;
    zip.write_all(&encode_plist(&main)?)?;
    zip.start_file(
        "Payload/Demo.app/Demo",
        SimpleFileOptions::default().unix_permissions(0o755),
    )?;
    zip.write_all(b"macho")?;
    for (rel, info) in extensions {
        if let Some(parent) = Path::new(rel).parent() {
            zip.add_directory(format!("Payload/Demo.app/{}", parent.display()), dir)?;
        }
        zip.start_file(
            format!("Payload/Demo.app/{rel}"),
            SimpleFileOptions::default().unix_permissions(0o644),
        )?;
        zip.write_all(&encode_plist(info)?)?;
    }
    zip.finish()?;
    Ok(())
}

#[cfg(test)]
pub fn plist_with(pairs: &[(&str, &str)]) -> Dictionary {
    let mut info = Dictionary::new();
    for (key, value) in pairs {
        info.insert((*key).to_string(), Value::String((*value).to_string()));
    }
    info
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_overrides_keep_original_path() {
        let ipa = PathBuf::from("/tmp/app-unsigned.ipa");
        let prepared = prepare_ipa(&ipa, &AppOverrides::default()).unwrap();
        assert_eq!(prepared.path, ipa);
    }

    #[test]
    fn bundle_id_must_be_reverse_dns() {
        assert!(validate_bundle_id("").is_err());
        assert!(validate_bundle_id("   ").is_err());
        assert!(validate_bundle_id("not a bundle id").is_err());
        assert!(validate_bundle_id("noperiods").is_err());
        assert!(validate_bundle_id("com.example.").is_err());
        assert!(validate_bundle_id("com..app").is_err());
        assert_eq!(
            validate_bundle_id(" com.example.muxdrome.phase2 ").unwrap(),
            "com.example.muxdrome.phase2"
        );
        assert_eq!(
            validate_bundle_id("com.anonymous.arko-mobile").unwrap(),
            "com.anonymous.arko-mobile"
        );
    }

    #[test]
    fn display_name_rejects_blank() {
        assert!(validate_display_name("").is_err());
        assert!(validate_display_name("  ").is_err());
        assert_eq!(
            validate_display_name(" Muxdrome Test ").unwrap(),
            "Muxdrome Test"
        );
    }

    #[test]
    fn name_override_changes_display_name_not_bundle_id() {
        let root = temp_test_dir("name");
        let ipa = root.join("Demo-unsigned.ipa");
        write_test_ipa(
            &ipa,
            plist_with(&[
                ("CFBundleIdentifier", "com.example.demo"),
                ("CFBundleDisplayName", "Demo"),
                ("CFBundleName", "Demo"),
            ]),
            &[],
        )
        .unwrap();

        let prepared = prepare_ipa(
            &ipa,
            &AppOverrides {
                bundle_id: None,
                name: Some("Muxdrome Test".into()),
            },
        )
        .unwrap();
        let (id, name) = read_main_identity(&prepared.path).unwrap();
        assert_eq!(id, "com.example.demo");
        assert_eq!(name, "Muxdrome Test");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn bundle_id_override_rewrites_main_and_extension() {
        let root = temp_test_dir("bundle");
        let ipa = root.join("Demo-unsigned.ipa");
        write_test_ipa(
            &ipa,
            plist_with(&[
                ("CFBundleIdentifier", "com.example.demo"),
                ("CFBundleName", "Demo"),
            ]),
            &[(
                "PlugIns/Share.appex/Info.plist",
                plist_with(&[("CFBundleIdentifier", "com.example.demo.share")]),
            )],
        )
        .unwrap();

        let prepared = prepare_ipa(
            &ipa,
            &AppOverrides {
                bundle_id: Some("com.example.muxdrome.phase2".into()),
                name: None,
            },
        )
        .unwrap();
        let (id, name) = read_main_identity(&prepared.path).unwrap();
        assert_eq!(id, "com.example.muxdrome.phase2");
        assert_eq!(name, "Demo");

        let file = File::open(&prepared.path).unwrap();
        let mut archive = ZipArchive::new(file).unwrap();
        let ext = read_plist_from_zip(
            &mut archive,
            "Payload/Demo.app/PlugIns/Share.appex/Info.plist",
        )
        .unwrap();
        assert_eq!(
            plist_string(&ext, "CFBundleIdentifier").as_deref(),
            Some("com.example.muxdrome.phase2.share")
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    fn temp_test_dir(label: &str) -> PathBuf {
        let root = std::env::temp_dir().join(format!(
            "muxdrome-override-test-{}-{label}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        root
    }
}

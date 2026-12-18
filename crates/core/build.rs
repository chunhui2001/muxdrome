//! Publish the `isideload` and `idevice` versions so `doctor` can report them.
//!
//! - `idevice` stays an exact crates.io pin (`=x.y.z`) in the workspace manifest.
//! - `isideload` is a path dependency under `third_party/isideload`; its version
//!   is read from that crate’s `Cargo.toml`.

use std::fs;
use std::path::PathBuf;

fn main() {
    let manifest_dir =
        PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR"));
    let workspace_root = manifest_dir
        .join("../..")
        .canonicalize()
        .unwrap_or_else(|err| panic!("canonicalize workspace root: {err}"));
    let workspace_manifest = workspace_root.join("Cargo.toml");
    println!("cargo:rerun-if-changed={}", workspace_manifest.display());

    let text = fs::read_to_string(&workspace_manifest)
        .unwrap_or_else(|err| panic!("read {}: {err}", workspace_manifest.display()));

    let isideload_manifest = workspace_root.join("third_party/isideload/Cargo.toml");
    println!("cargo:rerun-if-changed={}", isideload_manifest.display());
    let isideload_version = package_version(&isideload_manifest);
    assert_path_dep(&text, "isideload", "third_party/isideload");

    println!("cargo:rustc-env=MUXDROME_ISIDELOAD_VERSION={isideload_version}");
    println!(
        "cargo:rustc-env=MUXDROME_IDEVICE_VERSION={}",
        exact_version(&text, "idevice")
    );
}

fn assert_path_dep(manifest: &str, name: &str, expected_path: &str) {
    for line in manifest.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let Some(rest) = line.strip_prefix(&format!("{name} =")) else {
            continue;
        };
        if rest.contains("path") && rest.contains(expected_path) {
            return;
        }
        panic!("{name} must be a path dependency on {expected_path}, found: {line}");
    }
    panic!("workspace Cargo.toml does not declare {name}");
}

fn package_version(manifest: &PathBuf) -> String {
    let text = fs::read_to_string(manifest)
        .unwrap_or_else(|err| panic!("read {}: {err}", manifest.display()));
    let mut in_package = false;
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with('[') {
            in_package = trimmed == "[package]";
            continue;
        }
        if !in_package || trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let Some(rest) = trimmed.strip_prefix("version") else {
            continue;
        };
        let after_eq = rest
            .trim()
            .strip_prefix('=')
            .map(str::trim)
            .unwrap_or_else(|| {
                panic!(
                    "version in {} must use version = \"...\"",
                    manifest.display()
                )
            });
        let version = unquote(after_eq)
            .unwrap_or_else(|| panic!("version in {} must be a quoted string", manifest.display()));
        if version.is_empty()
            || !version
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '+'))
        {
            panic!("invalid version in {}: {version}", manifest.display());
        }
        return version.to_string();
    }
    panic!("{} has no [package] version", manifest.display());
}

/// `name = { version = "=x.y.z", ... }` → `x.y.z`.
fn exact_version(manifest: &str, name: &str) -> String {
    for line in manifest.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let Some(rest) = line.strip_prefix(&format!("{name} =")) else {
            continue;
        };
        let quoted = version_literal(rest.trim()).unwrap_or_else(|| {
            panic!("{name} in the workspace Cargo.toml must set version = \"=x.y.z\"");
        });
        let Some(version) = quoted.strip_prefix('=') else {
            panic!("{name} must be pinned to an exact version (=x.y.z), found {quoted}");
        };
        if version.is_empty()
            || !version
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '+'))
        {
            panic!("invalid exact version for {name}: {quoted}");
        }
        return version.to_string();
    }
    panic!("workspace Cargo.toml does not pin {name}");
}

fn version_literal(rest: &str) -> Option<&str> {
    let rest = rest.trim();
    if rest.starts_with('"') {
        return unquote(rest);
    }
    let after_key = rest.split_once("version")?.1.trim_start();
    let after_eq = after_key.strip_prefix('=')?.trim_start();
    unquote(after_eq)
}

fn unquote(value: &str) -> Option<&str> {
    let quote = value.chars().next()?;
    if quote != '"' && quote != '\'' {
        return None;
    }
    let body = &value[quote.len_utf8()..];
    let end = body.find(quote)?;
    Some(&body[..end])
}

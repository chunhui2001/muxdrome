//! Publish the exact `isideload` and `idevice` pins from the workspace manifest
//! so `doctor` reports those versions without a second copy of the numbers.

use std::fs;
use std::path::PathBuf;

fn main() {
    let manifest_dir =
        PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR"));
    let workspace_manifest = manifest_dir.join("../../Cargo.toml");
    println!("cargo:rerun-if-changed={}", workspace_manifest.display());

    let text = fs::read_to_string(&workspace_manifest)
        .unwrap_or_else(|err| panic!("read {}: {err}", workspace_manifest.display()));

    println!(
        "cargo:rustc-env=MUXDROME_ISIDELOAD_VERSION={}",
        exact_version(&text, "isideload")
    );
    println!(
        "cargo:rustc-env=MUXDROME_IDEVICE_VERSION={}",
        exact_version(&text, "idevice")
    );
}

/// `name = { version = "=x.y.z", ... }` → `x.y.z`.
///
/// The leading `=` is required. A caret or bare version fails the build.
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

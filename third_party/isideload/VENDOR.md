# Vendored `isideload`

This tree is a **local copy** of the `isideload` 0.6.4 crate sources, kept in-tree so muxdrome can patch login / portal / resign behavior without a crates.io or git dependency on upstream.

## Provenance

| Field | Value |
|-------|--------|
| Package | `isideload` 0.6.4 (crates.io publish) |
| Upstream VCS commit (from `.cargo_vcs_info.json`) | `aa13fece9b77eee5f16c682a1e36d3306a9befc9` |
| License | MIT — see `LICENSE` (Copyright (c) 2025 nab138) |
| Original author | Nicholas Sharp \<nab@nabdev.me\> |

`isideload-vfs` and `isideload-p12-keystore` remain crates.io dependencies of this package (not vendored here).

## Policy

- Edit sources under `third_party/isideload/src` as needed for muxdrome.
- Do **not** add a `git` / `repository` Cargo dependency back to upstream.
- When intentionally syncing with a newer upstream release, replace this tree carefully and update this file’s provenance table.
- Bump `version` in this crate’s `Cargo.toml` when muxdrome’s fork diverges in a way that should show up in `muxdrome doctor`.

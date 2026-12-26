# Agent notes

## Release

Before `make release-tag`:

1. Build first-party crates and **fix every `warning:` from `muxdrome-cli` / `muxdrome-core` / `muxdrome-gui`**. Do not ship iced-only dead code: helpers used by only one GUI feature (`gpui` vs `iced`) must be `cfg`-gated or actually called.

   ```bash
   cargo build --release -p muxdrome-cli
   cargo build --release -p muxdrome-gui --no-default-features --features iced
   cargo build --release -p muxdrome-gui --no-default-features --features gpui
   ```

   Skip the gpui line if this machine cannot build gpui-kit (needs full Xcode / Metal). Still build iced.

2. Dependency **future-incompat** lines (for example `block v0.1.6`) are not muxdrome code. Do not patch them; they do not block the release.

3. Then the usual release steps: bump `workspace.package.version`, sync README / roadmap, commit a clean tree, `make release-tag`.

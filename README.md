# muxdrome

**Sign and install iOS apps with your own Apple ID on macOS.**

[muxdrome](https://github.com/chunhui2001/muxdrome) is a Rust-based, open-source alternative to Sideloadly. It re-signs local unsigned `.ipa` files with a free or paid Apple ID and installs them over USB or Wi-Fi to trusted iPhone and iPad devices.

The repository provides three cooperating components:

- `muxdrome-cli` — a command-line interface for account, device, certificate, signing, installation, and refresh workflows.
- `muxdrome-gui` — a compact macOS GUI with selectable `gpui-kit` or `iced` shells.
- `muxdrome-core` — the shared library used by both interfaces for configuration, Apple ID sessions, devices, signing, installation, and certificates.

> **Status:** Phase 1 and Phase 2 are complete. Phase 3 GUI development is in progress; physical-device sign/install and cold-start verification is complete, while real Apple ID flows still require validation. See the [Phase 3 plan](docs/09-phase3-plan.md).

## Background

Installing a local unsigned IPA usually requires re-signing it with an Apple developer account and installing the result on a trusted device. muxdrome brings that workflow together in one project while reusing established open-source implementations for Apple ID, signing, and device communication instead of reimplementing those protocols.

## Features

- Sign unsigned IPAs and install signed IPAs or `.app` bundles.
- Install over USB or Wi-Fi, with explicit UDID selection when multiple devices are visible.
- Connect and disconnect Apple ID accounts, including terminal and GUI 2FA flows.
- List local devices and devices registered to the Apple developer team.
- List and revoke development certificates.
- List installed apps and refresh an app by bundle ID.
- Compact macOS GUI with Doctor, Certificates, device selection, IPA preview, signing, installation, and progress views.
- Shared core logic, Keychain-backed credentials, and redacted default logs.

## Prerequisites

- macOS is the supported development and GUI platform.
- Rust **1.100.1**, pinned by `rust-toolchain.toml`.
- Full Xcode and the Metal Toolchain for the optional `gpui-kit` GUI. The default `iced` GUI only requires the macOS Command Line Tools.
- A trusted iPhone or iPad and a working `usbmuxd` connection for device installation.
- An Anisette service for Apple ID connection workflows. Suggested servers are tried automatically; extra URLs can be added. muxdrome does not bundle a public Anisette service.

## Quick start

```bash
git clone https://github.com/chunhui2001/muxdrome.git
cd muxdrome
make help
make build-cli
make run-cli ARGS="doctor"
```

Use `make help` for the complete list of build, run, packaging, and release targets.

## CLI usage

The Make targets pass `ARGS` directly to `muxdrome-cli`:

```bash
# Inspect the local environment and connected devices
make run-cli ARGS="doctor"
make run-cli ARGS="devices"
make run-cli ARGS="team-devices"

# Connect or disconnect an Apple ID account
make run-cli ARGS="connect"
make run-cli ARGS="quit"

# Sign an unsigned IPA
make run-cli ARGS="sign ./app-unsigned.ipa"
# Register a new device UDID before signing when needed
make run-cli ARGS="sign ./app-unsigned.ipa --udid YOUR_UDID"

# Install an already-signed package
make run-cli ARGS="install path/to/app-signed.ipa"
make run-cli ARGS="install path/to/app-signed.ipa --udid YOUR_UDID"

# List installed apps or refresh one by bundle ID
make run-cli ARGS="refresh --list"
make run-cli ARGS="refresh com.example.app.YOUR_TEAM_ID --ipa ./app-unsigned.ipa"

# Manage development certificates
make run-cli ARGS="certs"
```

Run `make run-cli ARGS="--help"` for command-specific options. Signed packages are written under `$MUXDROME_HOME/work/`.

## GUI

```bash
# Default iced shell
make run-gui

# Alternative gpui-kit shell
make run-gui GUI_PROVIDER=gpui
```

Build a release archive or an architecture-specific DMG with:

```bash
make package-gui
make package-gui-dmg-apple   # Apple Silicon / arm64
make package-gui-dmg-intel   # Intel / x86_64
```

The DMG targets require the corresponding Rust target (`rustup target add`). GUI disk images are ad-hoc signed. If macOS blocks the app, allow it in **Privacy & Security**. GUI acceptance status and remaining device/account checks are tracked in the [Phase 3 plan](docs/09-phase3-plan.md).

## Development roadmap

[Open the styled HTML roadmap](https://chunhui2001.github.io/muxdrome/roadmap.html) for the full timeline and release history. The [milestone log](docs/05-roadmap.md) contains the detailed history.

<table>
  <thead>
    <tr>
      <th>Phase</th>
      <th>Status</th>
      <th>Completed</th>
      <th>Release</th>
    </tr>
  </thead>
  <tbody>
    <tr><td>Phase 0 — Repository and docs</td><td>Completed</td><td>2026-12-13</td><td>v0.1.0</td></tr>
    <tr><td>Phase 1 — MVP CLI</td><td>Completed</td><td>2026-12-19</td><td>v0.1.0</td></tr>
    <tr><td>Phase 2 — Practical enhancements</td><td>Completed</td><td>2026-12-19</td><td>v0.1.0</td></tr>
    <tr><td>Phase 3 — Experience</td><td>In progress</td><td>Milestones through 2026-12-27</td><td>v0.1.5 released; work continues</td></tr>
    <tr><td>Phase 4 — Advanced</td><td>Planned</td><td>—</td><td>Future</td></tr>
  </tbody>
</table>

**Release history:** [v0.1.5](https://github.com/chunhui2001/muxdrome/releases/tag/v0.1.5) (2026-12-27) hardens Apple ID login (GSA 503 retry, no hop after 2FA, extra Anisette), routes Certificates 2FA through the GUI, and ships JetBrains Maple Mono Logs (Phase 3 iteration 11). [v0.1.4](https://github.com/chunhui2001/muxdrome/releases/tag/v0.1.4) (2026-12-26) keeps hopping after identity-then-password GSA replies and uses a monospace Logs font. [v0.1.3](https://github.com/chunhui2001/muxdrome/releases/tag/v0.1.3) (2026-12-26) adds a live Logs window and per-URL Anisette identity retries. [v0.1.2](https://github.com/chunhui2001/muxdrome/releases/tag/v0.1.2) (2026-12-26) retries Apple ID login across Anisette servers after GSA identity rejection. [v0.1.1](https://github.com/chunhui2001/muxdrome/releases/tag/v0.1.1) (2026-12-26) adds the fused hamburger menu chrome. [v0.1.0](https://github.com/chunhui2001/muxdrome/releases/tag/v0.1.0) was the first public release and was republished with ad-hoc signed Apple Silicon/Intel GUI DMGs after the original installers were rejected as damaged on macOS. Phase 3 remains in progress. See the [HTML roadmap](https://chunhui2001.github.io/muxdrome/roadmap.html) for the complete status and remaining work.

## Configuration and security

See [`config.example.toml`](config.example.toml) for the local configuration format. Set your Apple ID and Anisette URL in your own `MUXDROME_HOME` configuration; do not edit or commit the example with real values.

Passwords, Apple session tokens, cookies, certificates, private keys, and pairing material must not be committed to the repository. Keep credentials in the macOS Keychain or another gitignored local location. Default logs redact sensitive fields; `DEBUG_SENSITIVE` is only for short-term local troubleshooting and must not be enabled in scripts, CI, or shared logs.

## Documentation

Detailed background, architecture, planning, and GUI design documents are available in [`docs/`](docs/README.md):

- [Architecture](docs/02-architecture.md)
- [Open-source references](docs/03-open-source.md)
- [Phase 3 plan](docs/09-phase3-plan.md)
- [GUI user experience](docs/12-gui-ux.md)
- [GPUI build environment](docs/11-gpui-build-env.md)

## Development

```bash
make update
make build-cli
make package-cli

# GUI test suites
cargo test -p muxdrome-gui --no-default-features --features gpui
cargo test -p muxdrome-gui --no-default-features --features iced
```

The workspace uses a shared `muxdrome-core` crate. Keep Apple ID, signing, and device logic out of the individual GUI shells.

## Contributing

Issues and pull requests are welcome at [github.com/chunhui2001/muxdrome](https://github.com/chunhui2001/muxdrome). Please keep credentials and private material out of contributions and follow the existing core / CLI / GUI boundaries.

## Acknowledgements

muxdrome builds on or references these projects:

- [isideload](https://github.com/nab138/isideload) — Apple ID and sideloading library
- [idevice](https://github.com/jkcoxson/idevice) — iOS device protocols
- [Impactor](https://github.com/claration/Impactor) — sideloading reference
- [sideport](https://github.com/van1dalgrr-arch/sideport) — terminal sideloading reference

## License

muxdrome is declared under the **MIT License** in `Cargo.toml`.

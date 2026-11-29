# Versi

Versi is a native desktop app for managing Node.js versions.

It drives a version manager installed on your system (`fnm` or `nvm`); backend-specific behavior is isolated from the GUI and platform layers.

![Versi screenshot](assets/screenshot.png)

## Features

- Installed versions grouped by release line (Node 24, Node 22, ...) with life-cycle status, release dates and known vulnerabilities
- One-click install of any supported release line that is not installed yet
- Update All: install the newest release of every installed major; the default version follows, and replaced versions can be removed in the same step
- Clean Up: remove everything but the newest version of each major, and/or end-of-life versions; the default version is always kept
- Per-major actions: update, remove older versions, remove all
- Search across all Node.js releases by version prefix, LTS codename, `lts` or `latest`
- Backend selection and detection during onboarding (`fnm` and `nvm`)
- Shell integration setup and verification
- Light/dark theme with system preference integration
- System tray with quick actions
- In-app update checks and platform-specific self-update flow

## Installation

### Download Pre-built Binaries

Download the latest release for your platform from the [Releases](https://github.com/almeidx/versi/releases) page.

| Platform              | Download                |
| --------------------- | ----------------------- |
| macOS (Apple Silicon) | `versi-macos-arm64.zip` |
| macOS (Intel)         | `versi-macos-x64.zip`   |
| Windows (x64)         | `versi-windows-x64.msi` |
| Linux (x64)           | `versi-linux-x64.zip`   |
| Linux (ARM64)         | `versi-linux-arm64.zip` |

### macOS Installation

1. Download the appropriate `.zip` file for your Mac.
2. Extract the archive.
3. Run the install script (recommended):
   ```bash
   ./install.sh
   ```
   This removes quarantine attributes and moves `Versi.app` to your Applications folder.

Manual install:

- Drag `Versi.app` to `/Applications`.
- If macOS blocks first launch:
  ```bash
  xattr -cr "/Applications/Versi.app"
  ```
  Or right-click the app and choose "Open".

### Windows Installation

1. Download `versi-windows-x64.msi`.
2. Run the installer.
3. Launch Versi from the Start Menu.

### Linux Installation

1. Download the appropriate `.zip` file.
2. Extract:
   ```bash
   unzip versi-linux-x64.zip
   ```
3. Move the binary to your `PATH`:
   ```bash
   sudo mv versi /usr/local/bin/
   ```
4. Optional desktop entry:
   ```bash
   mv dev.almeidx.versi.desktop ~/.local/share/applications/
   ```

## Build from Source

### Prerequisites

- [Rust](https://rustup.rs/) stable toolchain with Rust 2024 edition support
- Linux only: GTK/AppIndicator dev libraries
  ```bash
  sudo apt-get install -y libgtk-3-dev libayatana-appindicator3-dev
  ```

You do not need `fnm` or `nvm` installed to build. At runtime, Versi will detect configured backends and guide setup via onboarding.

### Build Steps

```bash
git clone https://github.com/almeidx/versi.git
cd versi
cargo build -p versi --release
```

Binary output:

- `target/release/versi`

## Usage

1. First launch: pick a version manager and complete setup if needed.
2. Versions: installed versions are listed per major; supported majors without an install are listed under "Available" with an Install button.
3. Update: use "Update to ..." on a release line, or "Update All" in the toolbar.
4. Set default: choose the version new shells use.
5. Clean up: "Clean Up..." in the toolbar, or right-click a release line for per-major removal.
6. Search: type a version (`22`, `v22.11`), a codename (`jod`), `lts` or `latest` to install any release.
7. Keyboard: press `?` for the list of shortcuts.
8. Settings: appearance, tray, shell integration, updates, logging.

## Development

```bash
# Run app
cargo run -p versi

# Build/check
cargo build --workspace
cargo check --workspace

# Tests
cargo test --workspace

# Format
cargo fmt --all
cargo fmt --all -- --check

# Lint (local strict mode used in CI)
cargo clippy --workspace --all-targets --all-features -- -D warnings
```

For contributor and agent-facing details, see [AGENTS.md](AGENTS.md).

## Runtime Requirements

- At least one backend available (`fnm` or `nvm`) for version management
- Shell integration configured for full command-line behavior

## Contributing

1. Fork and branch.
2. Implement changes with tests.
3. Run formatting, tests, and clippy.
4. Open a PR.

## License

GNU General Public License v3.0. See [LICENSE](LICENSE).

## Acknowledgments

- [fnm](https://github.com/Schniz/fnm)
- [nvm](https://github.com/nvm-sh/nvm)
- [Iced](https://iced.rs/)

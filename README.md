# Versi

A native desktop app for managing Node.js versions. It drives a version manager already on your system: `fnm`, `nvm`, or `pnpm` 11 or later.

![Versi screenshot](assets/screenshot.png)

## Features

- Installed versions grouped by release line, with life-cycle status, release dates and known vulnerabilities
- Install, update, set as default, or remove versions per release line
- Update All: install the newest release of every installed major
- Clean Up: remove older versions of each major and end-of-life versions; the default version is always kept
- Search all Node.js releases by version (`22`, `v22.11`), LTS codename (`jod`), `lts` or `latest`
- Shell integration setup and verification
- System tray, light/dark theme, in-app updates

With pnpm, installing another Node.js version replaces the current one: pnpm keeps a single global version.

## Install

Download the archive for your platform from [Releases](https://github.com/almeidx/versi/releases):

| Platform              | Download                |
| --------------------- | ----------------------- |
| macOS (Apple Silicon) | `versi-macos-arm64.zip` |
| macOS (Intel)         | `versi-macos-x64.zip`   |
| Linux (x64)           | `versi-linux-x64.zip`   |
| Linux (ARM64)         | `versi-linux-arm64.zip` |

**macOS:** extract and run `./install.sh`. It clears the quarantine attribute and moves `Versi.app` to Applications. To do it by hand, drag the app to `/Applications` and run `xattr -cr /Applications/Versi.app`.

**Linux:**

```bash
unzip versi-linux-x64.zip
sudo mv versi /usr/local/bin/
mv dev.almeidx.versi.desktop ~/.local/share/applications/   # optional desktop entry
```

On first launch Versi detects your version manager and walks you through setup. Press `?` for keyboard shortcuts.

## Build from source

Needs a stable [Rust](https://rustup.rs/) toolchain. On Linux, also the GTK and AppIndicator headers:

```bash
sudo apt-get install -y libgtk-3-dev libayatana-appindicator3-dev
```

```bash
git clone https://github.com/almeidx/versi.git
cd versi
cargo build -p versi --release   # target/release/versi
```

## Development

```bash
cargo run -p versi
cargo test --workspace
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --all-features -- -D warnings
```

See [AGENTS.md](AGENTS.md) for contributor details.

## License

GNU General Public License v3.0. See [LICENSE](LICENSE).

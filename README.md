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

[Releases](https://github.com/almeidx/versi/releases) have packages for Arch Linux and Fedora, and the app for macOS:

```sh
sudo pacman -U versi-*-x86_64.pkg.tar.zst # Arch
sudo dnf install ./versi-*.x86_64.rpm     # Fedora
```

On macOS, unzip `versi-*-macos-arm64.zip` (Apple Silicon) or `versi-*-macos-x64.zip` (Intel) and run `./install.sh`.
It moves `Versi.app` to Applications and clears the quarantine attribute, as the app is not notarized.

On first launch Versi detects your version manager and walks you through setup. Press `?` for keyboard shortcuts.

Versi tells you when a new release is out. On macOS it installs the update itself; on Linux, install the new package.

## Build from source

Requires a stable [Rust](https://rustup.rs/) toolchain and, on Linux, GTK 3 and libayatana-appindicator.

```sh
# Arch
cd packaging && makepkg -sif

# Fedora
sudo dnf install rpm-build
sudo dnf builddep packaging/versi.spec
rpmbuild -bb --build-in-place --define "_topdir $PWD/rpmbuild" packaging/versi.spec
sudo dnf install ./rpmbuild/RPMS/*/versi-*.rpm

# macOS
cargo build -p versi --release # target/release/versi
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

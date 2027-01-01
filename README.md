# Versi

A native desktop app for managing Node.js versions. It drives a version manager already on your system: `fnm`, `nvm`, or `pnpm` 11 or later.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="assets/screenshot-dark.png">
  <source media="(prefers-color-scheme: light)" srcset="assets/screenshot-light.png">
  <img src="assets/screenshot-light.png" alt="Versi listing the installed Node.js versions by release line" width="900">
</picture>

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

On Arch Linux, RHEL 10, Debian 13 and Ubuntu 24.04 or newer, Versi comes from a package repository and updates with
the rest of the system.

### 1. Add the repository

You only need to do this once. [My other apps](https://almeidx.dev/projects) come from the same repository.

```sh
# Arch
curl -fsSL https://pkgs.almeidx.dev/key.asc | sudo pacman-key --add -
sudo pacman-key --lsign-key E24E5216F8F7623055A806469D332CA71800DFB8
grep -q '^\[almeidx\]' /etc/pacman.conf ||
  printf '\n[almeidx]\nServer = https://pkgs.almeidx.dev/arch/$arch\n' | sudo tee -a /etc/pacman.conf
```

```sh
# RHEL 10, AlmaLinux 10, Rocky Linux 10
sudo tee /etc/yum.repos.d/almeidx.repo << 'EOF'
[almeidx]
name=almeidx
baseurl=https://pkgs.almeidx.dev/rpm/$basearch
gpgcheck=1
repo_gpgcheck=1
gpgkey=https://pkgs.almeidx.dev/key.asc
EOF
```

```sh
# Debian 13, Ubuntu 24.04
sudo install -d /etc/apt/keyrings
sudo curl -fsSL https://pkgs.almeidx.dev/key.asc -o /etc/apt/keyrings/almeidx.asc
echo "deb [signed-by=/etc/apt/keyrings/almeidx.asc] https://pkgs.almeidx.dev/apt stable main" |
  sudo tee /etc/apt/sources.list.d/almeidx.list
```

### 2. Install Versi

```sh
# Arch
sudo pacman -Syu versi
```

```sh
# RHEL 10, AlmaLinux 10, Rocky Linux 10, with EPEL enabled
sudo dnf install versi
```

```sh
# Debian 13, Ubuntu 24.04
sudo apt update && sudo apt install versi
```

Arch is the main target; the other packages hold the same binary and get less testing.

On macOS, download `versi-*-macos-arm64.zip` (Apple Silicon) or `versi-*-macos-x64.zip` (Intel) from
[Releases](https://github.com/almeidx/versi/releases), unzip it and run `./install.sh`. It moves `Versi.app` to
Applications and clears the quarantine attribute, as the app is not notarized. Versi then updates itself.

On first launch Versi detects your version manager and walks you through setup. Press `?` for keyboard shortcuts.

## Build from source

Requires a stable [Rust](https://rustup.rs/) toolchain and, on Linux, GTK 3 and libayatana-appindicator.

```sh
cargo build -p versi --release # target/release/versi

# Linux: the pacman, dnf and apt packages in dist/, with nfpm (https://nfpm.goreleaser.com) installed
scripts/package.sh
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

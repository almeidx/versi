#!/usr/bin/env bash
# Build the release binary, then the rpm, deb and Arch packages around it into dist/.
# Needs nfpm (https://nfpm.goreleaser.com).
set -euo pipefail
cd "$(dirname "$0")/.."

version="$(sed -n 's/^version = "\(.*\)"$/\1/p' Cargo.toml | head -n 1)"

cargo build --release --locked --package versi
rm -rf dist
mkdir -p dist
# Each format sorts a prerelease before its release only when it is spelled its way:
# 1.2.3-beta.1 becomes 1.2.3~beta.1 for rpm and deb, and 1.2.3beta.1 for pacman.
PACKAGE_VERSION="${version/-/\~}" nfpm package --config packaging/nfpm.yaml --packager rpm --target dist/
PACKAGE_VERSION="${version/-/\~}" nfpm package --config packaging/nfpm.yaml --packager deb --target dist/
PACKAGE_VERSION="${version/-/}" nfpm package --config packaging/nfpm.yaml --packager archlinux --target dist/
ls -l dist

#!/usr/bin/env bash
# Install the pinned nfpm release into /usr/local/bin (CI).
set -euo pipefail
version=2.49.0
sha256=2afaa5ffb5e3493402e31e7c67a5a1fb42133e3f66fc315ca0051934125561c7
tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT
curl -fsSL -o "$tmp/nfpm.tar.gz" \
  "https://github.com/goreleaser/nfpm/releases/download/v${version}/nfpm_${version}_Linux_x86_64.tar.gz"
echo "${sha256}  $tmp/nfpm.tar.gz" | sha256sum --check --quiet
sudo tar -xzf "$tmp/nfpm.tar.gz" -C /usr/local/bin nfpm
nfpm --version >/dev/null

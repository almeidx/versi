#!/usr/bin/env bash
# Writes the licenses the binary has to come with to the file named: those of the crates in it, and
# of the icons taken from Feather and Lucide. The packages and the macOS bundles install that file.
# Downloads cargo-about unless it is installed.
#
# Usage: third-party-licenses.sh <output file>
set -euo pipefail

output="${1:?usage: third-party-licenses.sh <output file>}"
root="$(cd "$(dirname "$0")/.." && pwd)"

# The crates differ by platform; both architectures of one share a file.
case "$(uname -s)" in
  Linux) targets=(x86_64-unknown-linux-gnu aarch64-unknown-linux-gnu) ;;
  Darwin) targets=(x86_64-apple-darwin aarch64-apple-darwin) ;;
  *)
    echo "Unsupported platform: $(uname -s)" >&2
    exit 1
    ;;
esac

cargo_about=cargo-about
if ! command -v cargo-about > /dev/null; then
  case "$(uname -sm)" in
    "Linux x86_64")
      release=x86_64-unknown-linux-musl
      sha256=3ad1e94ea1e63d69d1961f4fb15ccbbe9575d906111f96d2cb4dce6df48f71b4
      ;;
    "Linux aarch64")
      release=aarch64-unknown-linux-musl
      sha256=eb4d9ff6ebd2518152a8308729431a04b3836e71d2bd5ead7aea69f91a71162e
      ;;
    "Darwin arm64")
      release=aarch64-apple-darwin
      sha256=45520df8680978a6e7c4023ace0e3f311c73efc208cd68e5a7f4ed4822fa0349
      ;;
    *)
      echo "No cargo-about download for $(uname -sm); run: cargo install cargo-about" >&2
      exit 1
      ;;
  esac
  release="cargo-about-0.9.3-$release"
  tmp="$(mktemp -d)"
  trap 'rm -rf "$tmp"' EXIT
  curl -fsSL -o "$tmp/cargo-about.tar.gz" \
    "https://github.com/EmbarkStudios/cargo-about/releases/download/0.9.3/$release.tar.gz"
  # macOS has shasum where Linux has sha256sum.
  if command -v sha256sum > /dev/null; then
    actual="$(sha256sum "$tmp/cargo-about.tar.gz")"
  else
    actual="$(shasum -a 256 "$tmp/cargo-about.tar.gz")"
  fi
  if [[ "${actual%% *}" != "$sha256" ]]; then
    echo "$release.tar.gz does not match its checksum" >&2
    exit 1
  fi
  tar -xzf "$tmp/cargo-about.tar.gz" -C "$tmp" --strip-components=1 "$release/cargo-about"
  cargo_about="$tmp/cargo-about"
fi

"$cargo_about" generate --locked --fail "${targets[@]/#/--target=}" \
  --manifest-path "$root/crates/versi/Cargo.toml" --config "$root/packaging/about.toml" \
  --output-file "$output" "$root/packaging/third-party-licenses.hbs"

# cargo-about only knows crates. Lucide's license covers the icons it took over from Feather.
{
  printf '\n%s\n' "================================================================================"
  printf 'Icons from Feather (https://feathericons.com) and Lucide (https://lucide.dev)\n\n'
  cat "$root/assets/icons/LICENSE-LUCIDE"
} >> "$output"

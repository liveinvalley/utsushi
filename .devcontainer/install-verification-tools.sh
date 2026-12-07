#!/usr/bin/env bash
# Installs the pinned Kani and Verus releases for the current user.
# Used by .devcontainer/Dockerfile and by the CI job `verify`, so both always
# run the same versions. Needs rustup, cargo, curl and unzip, and glibc 2.39 or
# later (Debian 13, Ubuntu 24.04).
set -euo pipefail

KANI_VERSION=0.68.0
# Keep in step with the vstd version in tools/verif-probe/Cargo.toml.
VERUS_VERSION=0.2026.12.06.d8ac11a
VERUS_RUST_TOOLCHAIN=1.100.1

case "$(uname -m)" in
  aarch64)
    verus_arch=arm64-linux
    verus_sha256=c3efc923d46dbfa1020ef208474613302580981d8f8f289b71172382f68b7828
    kani_sha256=0042d2688bf1550270def4a79c96aaeea138631818cb4ab5480120f2d51a942c
    ;;
  x86_64)
    verus_arch=x86-linux
    verus_sha256=48b15010f46aa5a8f9bf3452dd8729643db2b99bd536dc74367310e15a156d0e
    kani_sha256=32e2b484d73ede0bbf64a2cf0879c4259422497d8aec4ee67d448de9ae7843d3
    ;;
  *)
    echo "unsupported architecture: $(uname -m)" >&2
    exit 1
    ;;
esac

tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT

fetch() { # url sha256 output-file
  curl -sSfL --retry 3 -o "$3" "$1"
  echo "$2  $3" | sha256sum -c -
}

# Verus: the release binaries need the exact Rust toolchain they were built with.
fetch "https://github.com/verus-lang/verus/releases/download/release/${VERUS_VERSION}/verus-${VERUS_VERSION}-${verus_arch}.zip" \
  "$verus_sha256" "$tmp/verus.zip"
unzip -q "$tmp/verus.zip" -d "$tmp"
rm -rf "$HOME/.verus"
mv "$tmp/verus-${verus_arch}" "$HOME/.verus"
rustup toolchain install "$VERUS_RUST_TOOLCHAIN" --profile minimal
# Both programs find their siblings through the resolved link.
ln -sf "$HOME/.verus/verus" "$HOME/.verus/cargo-verus" "${CARGO_HOME:-$HOME/.cargo}/bin/"

# Kani: `setup` unpacks the bundle into ~/.kani and installs the nightly
# toolchain named inside the bundle.
fetch "https://github.com/model-checking/kani/releases/download/kani-${KANI_VERSION}/kani-${KANI_VERSION}-$(uname -m)-unknown-linux-gnu.tar.gz" \
  "$kani_sha256" "$tmp/kani.tar.gz"
cargo install --locked "kani-verifier@${KANI_VERSION}"
cargo kani setup --use-local-bundle "$tmp/kani.tar.gz"

verus --version
cargo kani --version

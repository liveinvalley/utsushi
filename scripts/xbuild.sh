#!/usr/bin/env bash
# Cross-builds the workspace for both Windows targets (release profile).
# The first run downloads the Microsoft CRT and Windows SDK to
# ~/.cache/cargo-xwin. Running this script means accepting their licence:
# https://go.microsoft.com/fwlink/?LinkId=2086102
set -euo pipefail
cd "$(dirname "$0")/.."

# Visual Studio 2022 (17), MSVC 14.44, SDK for the minimum supported build.
export XWIN_VERSION=17
export XWIN_CRT_VERSION=14.44.17.14
export XWIN_SDK_VERSION=10.0.26100
export XWIN_ARCH=x86_64,aarch64

for target in x86_64-pc-windows-msvc aarch64-pc-windows-msvc; do
  echo "== $target"
  cargo xwin build --workspace --locked --release --target "$target"
done

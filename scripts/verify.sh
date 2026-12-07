#!/usr/bin/env bash
# Runs all formal verification: Verus on every workspace crate marked with
# `[package.metadata.verus] verify = true`, then every Kani harness.
set -euo pipefail
cd "$(dirname "$0")/.."

# A target directory per tool keeps their artefacts away from normal builds.
echo "== Verus"
cargo verus verify --workspace --locked --check-toolchain --target-dir target/verus

echo "== Kani"
cargo kani --workspace --target-dir target/kani --output-format terse

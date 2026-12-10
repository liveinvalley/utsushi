#!/usr/bin/env bash
# Runs all formal verification: Verus on every workspace crate marked with
# `[package.metadata.verus] verify = true`, then every Kani harness.
#
# A crate marked with `[package.metadata.utsushi] proofs-pending = true` has
# its specifications written but not proved yet (the first stage of a phase,
# ADR-015). For such a crate Verus only checks the specifications
# (`--no-verify`) and Kani only compiles the harnesses (`--only-codegen`).
# Nothing is proved for it, and the script says so.
set -euo pipefail
cd "$(dirname "$0")/.."

# CBMC and Z3 can use all memory on a large harness. In the devcontainer
# (WSL 2, no cgroup limit) that takes down the whole VM, so cap the virtual
# memory of every process this script starts; a harness over the cap fails
# with an out-of-memory message instead (design §14.2).
ulimit -v $(( ${VERIFY_MEMORY_LIMIT_GB:-8} * 1024 * 1024 ))

# The Verus driver sets VERUS_Z3_PATH to "<verus dir>/./z3" when it is unset
# and records it as an environment dependency of every crate it checks. Cargo
# itself sees the variable unset, so without this export it marks vstd dirty
# on every run and Verus re-verifies all of vstd (about 50 s) even when nothing
# changed. Exporting the same value keeps vstd fresh between runs.
if [ -z "${VERUS_Z3_PATH:-}" ]; then
  VERUS_Z3_PATH="$(dirname "$(readlink -f "$(command -v cargo-verus)")")/./z3"
  export VERUS_Z3_PATH
fi

# Workspace packages as "<name> <verus> <pending>" lines.
packages="$(cargo metadata --no-deps --format-version 1 --locked | python3 -c '
import json, sys
for p in json.load(sys.stdin)["packages"]:
    meta = p.get("metadata") or {}
    verus = (meta.get("verus") or {}).get("verify") is True
    pending = (meta.get("utsushi") or {}).get("proofs-pending") is True
    print(p["name"], int(verus), int(pending))
')"

exclude=()
kani_packages=()
pending=()
pending_kani=()
pending_verus=()
while read -r name is_verus is_pending; do
  if [ "$is_pending" = 1 ]; then
    pending+=("$name")
    exclude+=(--exclude "$name")
    pending_kani+=(-p "$name")
    if [ "$is_verus" = 1 ]; then pending_verus+=("$name"); fi
  else
    kani_packages+=(-p "$name")
  fi
done <<<"$packages"

# A target directory per tool keeps their artefacts away from normal builds.
echo "== Verus"
cargo verus verify --workspace "${exclude[@]}" --locked --check-toolchain --target-dir target/verus
for name in "${pending_verus[@]}"; do
  echo "== Verus, specifications only (proofs pending): $name"
  cargo verus verify -p "$name" --locked --check-toolchain --target-dir target/verus -- --no-verify
done

echo "== Kani"
cargo kani "${kani_packages[@]}" --target-dir target/kani --output-format terse
if [ "${#pending[@]}" -gt 0 ]; then
  echo "== Kani, harnesses compiled only (proofs pending): ${pending[*]}"
  cargo kani "${pending_kani[@]}" --only-codegen --target-dir target/kani
  echo "NOTE: proofs pending, nothing proved for: ${pending[*]}"
fi

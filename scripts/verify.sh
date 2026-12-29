#!/usr/bin/env bash
# Runs all formal verification: Verus on every workspace crate marked with
# `[package.metadata.verus] verify = true`, then every Kani harness.
#
# A crate marked with `[package.metadata.utsushi] proofs-pending = true` has
# its specifications written but not proved yet (the first stage of a phase,
# ADR-015). For such a crate Verus only checks the specifications
# (`--no-verify`) and Kani only compiles the harnesses (`--only-codegen`).
# Nothing is proved for it, and the script says so.
#
# `proofs-pending-modules = ["a::b", ...]` says the same of some modules of a
# Verus crate, each with its submodules: Verus checks the specifications of the
# whole crate and proves every other module.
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

# Workspace packages as "<name> <verus> <pending> <partly pending>" lines.
packages="$(cargo metadata --no-deps --format-version 1 --locked | python3 -c '
import json, sys
for p in json.load(sys.stdin)["packages"]:
    meta = p.get("metadata") or {}
    verus = (meta.get("verus") or {}).get("verify") is True
    pending = (meta.get("utsushi") or {}).get("proofs-pending") is True
    partly = bool((meta.get("utsushi") or {}).get("proofs-pending-modules"))
    print(p["name"], int(verus), int(pending), int(partly and not pending))
')"

# The Verus arguments that prove every module of package $1 but the pending ones.
proved_modules() {
  cargo metadata --no-deps --format-version 1 --locked | python3 -c '
import json, pathlib, re, sys
p = next(p for p in json.load(sys.stdin)["packages"] if p["name"] == sys.argv[1])
pending = p["metadata"]["utsushi"]["proofs-pending-modules"]
src = pathlib.Path(p["manifest_path"]).parent / "src"
files = list(src.rglob("*.rs"))
# Unit tests and Kani harnesses are not in the build that Verus sees.
unseen = {
    name
    for f in files
    for name in re.findall(r"#\[cfg\([^\]]*\b(?:test|kani)\b[^\]]*\)\]\s*(?:#\[[^\]]*\]\s*)*(?:pub )?mod (\w+);", f.read_text())
}
modules = set()
for f in files:
    parts = f.relative_to(src).with_suffix("").parts
    if parts[-1] == "mod":
        parts = parts[:-1]
    if parts[-1] != "lib" and parts[-1] not in unseen:
        modules.add("::".join(parts))
for m in pending:
    if m not in modules:
        sys.exit(f"proofs-pending-modules: no module {m} in {sys.argv[1]}")
# Verus fails if it is told of a root without code; unit tests are none.
if "fn " in (src / "lib.rs").read_text().split("#[cfg(test)]\nmod tests {")[0]:
    print("--verify-root")
for m in sorted(modules):
    # Verus knows no module without code of its own: a file with nothing marked
    # for it holds nothing to prove.
    f = src.joinpath(*m.split("::"))
    f = f.with_suffix(".rs") if f.with_suffix(".rs").exists() else f / "mod.rs"
    if not re.search(r"verus!|#\[verus_", f.read_text()):
        continue
    if not any(m == q or m.startswith(q + "::") for q in pending):
        print("--verify-only-module", m, sep="\n")
' "$1"
}

# Crates without the mark hold nothing to verify, and Verus must not build them
# either: a trait of a marked crate may have a `spec fn`, which exists only in
# the Verus build and which their implementations of it do not have.
not_verus=()
exclude=()
partly=()
kani_packages=()
pending=()
pending_kani=()
pending_verus=()
while read -r name is_verus is_pending is_partly; do
  if [ "$is_verus" = 0 ]; then not_verus+=(--exclude "$name"); fi
  if [ "$is_pending" = 1 ]; then
    pending+=("$name")
    exclude+=(--exclude "$name")
    pending_kani+=(-p "$name")
    if [ "$is_verus" = 1 ]; then pending_verus+=("$name"); fi
  else
    kani_packages+=(-p "$name")
    if [ "$is_partly" = 1 ]; then partly+=("$name"); fi
  fi
done <<<"$packages"

# A target directory per tool keeps their artefacts away from normal builds.
echo "== Verus"
# `verify` also verifies every dependency, so it fails on one with pending
# proofs; `focus` verifies the packages named, but not vstd.
command=verify
if [ "$(( ${#pending[@]} + ${#partly[@]} ))" -gt 0 ]; then command=focus; fi
verus_exclude=("${exclude[@]}" "${not_verus[@]}")
for name in "${partly[@]}"; do verus_exclude+=(--exclude "$name"); done
cargo verus "$command" --workspace "${verus_exclude[@]}" --locked --check-toolchain --target-dir target/verus
for name in "${partly[@]}"; do
  echo "== Verus, specifications of every module: $name"
  cargo verus focus -p "$name" --locked --check-toolchain --target-dir target/verus -- --no-verify
  echo "== Verus, every module without pending proofs: $name"
  arguments="$(proved_modules "$name")"
  mapfile -t arguments <<<"$arguments"
  cargo verus focus -p "$name" --locked --check-toolchain --target-dir target/verus -- "${arguments[@]}"
done
for name in "${pending_verus[@]}"; do
  echo "== Verus, specifications only (proofs pending): $name"
  cargo verus focus -p "$name" --locked --check-toolchain --target-dir target/verus -- --no-verify
done

echo "== Kani"
cargo kani "${kani_packages[@]}" --target-dir target/kani --output-format terse
if [ "${#pending[@]}" -gt 0 ]; then
  echo "== Kani, harnesses compiled only (proofs pending): ${pending[*]}"
  cargo kani "${pending_kani[@]}" --only-codegen --target-dir target/kani
  echo "NOTE: proofs pending, nothing proved for: ${pending[*]}"
fi
if [ "${#partly[@]}" -gt 0 ]; then
  echo "NOTE: proofs pending for some modules (proofs-pending-modules) of: ${partly[*]}"
fi

#!/usr/bin/env bash
# Fails if a function of a crate marked `[package.metadata.verus] verify = true`
# is outside `verus!` and has neither #[verus_spec] nor #[verus_verify]: Verus
# skips such a function without a message. Files in verification-allowlist.txt
# are not checked. See tools/verus-coverage.
set -euo pipefail
cd "$(dirname "$0")/.."

# Library and binary roots of the Verus-checked packages, relative paths.
roots="$(cargo metadata --no-deps --format-version 1 --locked | python3 -c '
import json, os, sys
for p in json.load(sys.stdin)["packages"]:
    if ((p.get("metadata") or {}).get("verus") or {}).get("verify") is not True:
        continue
    for t in p["targets"]:
        if set(t["kind"]) & {"lib", "bin"}:
            print(os.path.relpath(t["src_path"]))
')"
if [ -z "$roots" ]; then
  echo "no Verus-checked crates found" >&2
  exit 1
fi

mapfile -t root_list <<<"$roots"
cargo run --quiet --locked -p verus-coverage -- verus-coverage-allowlist.txt "${root_list[@]}"

#!/usr/bin/env bash
# Runs every cargo-fuzz target of fuzz/ for the given number of seconds each
# (default 60, P1 instruction 3.5). The corpus starts from fuzz/seeds/<target>;
# what the fuzzer adds goes to fuzz/corpus/<target>, which git ignores.
# Needs cargo-fuzz and the nightly named in fuzz/rust-toolchain.toml.
set -euo pipefail
cd "$(dirname "$0")/../fuzz"

seconds="${1:-60}"
targets=(parser handshake x509plain helper_messages service_messages section_reader clipboard zrle tight)

for target in "${targets[@]}"; do
  echo "== fuzz $target for ${seconds}s"
  mkdir -p "corpus/$target"
  cargo fuzz run "$target" "corpus/$target" "seeds/$target" -- \
    -max_total_time="$seconds" -timeout=10 -rss_limit_mb=4096
done

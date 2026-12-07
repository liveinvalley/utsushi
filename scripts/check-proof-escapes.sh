#!/usr/bin/env bash
# Fails if a Rust file uses a proof escape and is not listed in
# verification-allowlist.txt (one repository-relative path per line).
# The check is textual: comments count, and so does `kani::assume(`.
set -euo pipefail
cd "$(dirname "$0")/.."

# The last alternative also covers `#![verifier::external`, and the older
# `#[verifier(external`.
pattern='\b(assume|admit)[[:space:]]*\(|external_body|#!?\[[[:space:]]*verifier[[:space:]]*(::|\()[[:space:]]*external'

# Tracked files and new files that are not ignored. Deleted files are skipped.
files="$(git ls-files --cached --others --exclude-standard -- '*.rs')"
if [ -z "$files" ]; then
  echo "no Rust files found" >&2
  exit 1
fi

status=0
while IFS= read -r file; do
  [ -f "$file" ] || continue
  grep -qxF -- "$file" verification-allowlist.txt && continue
  if grep -nHE -- "$pattern" "$file"; then
    status=1
  fi
done <<<"$files"

if [ "$status" -ne 0 ]; then
  echo "proof escapes found outside verification-allowlist.txt" >&2
fi
exit "$status"

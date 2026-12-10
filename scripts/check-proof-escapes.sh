#!/usr/bin/env bash
# Fails if a Rust file uses a proof escape and is not listed in
# verification-allowlist.txt (one repository-relative path per line).
# The check is textual, so comments count. `kani::assume(` is allowed: it bounds
# a harness and adds no trusted fact to a Verus proof; review checks that each
# one restates a premise of the property (design §14.3, G3). `uninterp` spec
# functions and `kani::stub` replace code or meaning by an assumption, so they
# count as escapes.
set -euo pipefail
cd "$(dirname "$0")/.."

# Perl regular expressions, one per line. Review the list on every Verus update.
escapes=(
  '(?<!\bkani::)\bassume\s*\('
  '\bassume_\s*\('
  '\bassume_(new|specification|termination|external_impl)'
  '\badmit\s*\('
  '\baxiom\s+fn\b'
  'external_body'
  '\b(verifier\s*(::|\()|verus_verify\s*\()\s*external'
  '\bexec_allows_no_decreases_clause\b'
  '\buninterp\b'
  '\bkani::stub\b'
)
pattern="$(IFS='|'; echo "${escapes[*]}")"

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
  # grep: 0 = match, 1 = no match, 2 = error. Only 1 is a pass.
  result=0
  grep -nHP -- "$pattern" "$file" || result=$?
  [ "$result" -eq 1 ] || status=1
done <<<"$files"

if [ "$status" -ne 0 ]; then
  echo "check failed: proof escapes outside verification-allowlist.txt, or a grep error (see above)" >&2
fi
exit "$status"

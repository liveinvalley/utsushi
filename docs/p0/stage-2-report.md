# P0 stage 2 report: verification tooling

Date: 2026-12-07. Branch: `p0/stage-2-verification-tooling`. Pull request: <https://github.com/liveinvalley/utsushi/pull/2>.

## Status

**Not complete.** Both scripts pass in x86_64 CI. They have not run on arm64: the new Dockerfile needs a container rebuild, which only the Owner can do.

## Done

- Devcontainer moved from Debian 12 to Debian 13 and pinned by digest (Owner decisions; see [tooling.md](tooling.md)).
- `.devcontainer/install-verification-tools.sh`: installs pinned Kani and Verus; used by the Dockerfile and by CI.
- `tools/verif-probe`: Verus proof, Kani harness, and Kani harness on the Verus-annotated function.
- `scripts/verify.sh`, `scripts/check-proof-escapes.sh`, empty `verification-allowlist.txt`.
- CI job `verify`.

Versions, outcomes and run times are in [tooling.md](tooling.md).

## Remaining

1. Owner: rebuild the devcontainer without cache and note how long it takes.
2. Implementer, in the rebuilt container: run the commands below, time a clean and a repeated `verify.sh`, and check that a deliberately wrong `checked_len` makes both tools fail.
3. Implementer: fill the **pending** entries in `tooling.md`, update this report, mark the pull request ready.

## Reproduce

```
scripts/check-proof-escapes.sh
scripts/verify.sh
cargo test -p verif-probe
```

## Open questions (Owner, Architect)

1. `check-proof-escapes.sh` is textual, as instructed, so `kani::assume(` also counts as an escape. The probe avoids it, but later Kani harnesses will probably need it. Should it be exempt? **Decided (Owner, 2026-12-07):** yes; done. An imported, unqualified `assume(` still fails.
2. The instruction lists four patterns. Verus has other ways to add trusted facts, for example `assume_specification`. Should the check cover them? **Decided (Owner, 2026-12-07):** yes; done. Added: `assume_specification`, `assume_termination`, `assume_external_impl`, `assume_new`, `assume_(`, `axiom fn`, `exec_allows_no_decreases_clause`, and the spellings `verifier(external` and `verus_verify(external`. The list comes from the source of the pinned Verus release and needs a review on every Verus update.
3. The specification of `checked_len` fixes only when `Some` is returned and the length of the result, not which bytes are returned. That is enough for the probe; P1 parser specifications should also state the content.
4. The apt packages and the devcontainer features in the image still float (features are resolved by the lock file).

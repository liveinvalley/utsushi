# P0 stage 1 report: repository skeleton

Date: 2026-12-07. Branch: `p0/stage-1-skeleton`.

## Status

All Stage 1 files exist and the four check commands pass in the arm64 devcontainer. **The exit criterion is not fully met:** there is no pull request and CI has never run, because the GitHub repository does not exist yet (see Blocker).

## Blocker (Owner)

Stage 0 steps 2, 4 and 5 are incomplete. `gh repo view liveinvalley/utsushi` answers `Could not resolve to a Repository with the name 'liveinvalley/utsushi'`, and the local clone has no remote. Creating the public repository is an Owner step, so it was not done here. Once it exists and `main` is pushed:

```
git push -u origin p0/stage-1-skeleton
gh pr create --base main
```

## Done

- `LICENSE-APACHE`: unmodified download from <https://www.apache.org/licenses/LICENSE-2.0.txt> (SHA-256 `cfc7749b96f63bd31c3c42b5c471bf756814053e847c10f3eb003417bc523d30`).
- `LICENSE-MIT`: SPDX text; only the copyright line was changed.
- Cargo workspace (edition 2024) with `utsushi-rfb`, `utsushi-fb`, `utsushi-ipc` and `utsushi-session`; `Cargo.lock` is committed.
- `rust-toolchain.toml`, `rustfmt.toml`, `.gitignore`, `.gitattributes`, `deny.toml`, `README.md`.
- CI job `linux` in `.github/workflows/ci.yml`.
- `cargo-deny` in the devcontainer Dockerfile: official release binary for arm64 or x86_64, checked against a pinned SHA-256.

`cargo-deny` has no licence deny list. Anything not on the allow-list is rejected, so GPL, LGPL and AGPL are denied by omission. Advisory checks are always on.

## Reproduce

```
cargo fmt --check
cargo clippy --workspace -- -D warnings
cargo test --workspace
cargo deny check
```

## Versions

| Tool | Version |
|---|---|
| Rust (rustc, cargo) | 1.100.0 |
| rustup (devcontainer) | 1.29.3 |
| cargo-deny | 0.22.3 |
| actions/checkout | v7.0.1 (`3d3c42e5aac5ba805825da76410c181273ba90b1`) |

## Not verified

- The CI workflow has not run; only its YAML syntax was checked.
- The devcontainer image was not rebuilt (no Docker inside the container). The arm64 download, checksum and extraction were run by hand into a temporary directory, and that binary ran `cargo deny check`. The x86_64 binary was not tried.

## Open questions (Owner)

1. Who is the copyright holder in `LICENSE-MIT`? **Decided (Owner, 2026-12-07):** `liveinvalley and utsushi contributors`.
2. The devcontainer base image `rust:1-bookworm`, the devcontainer features (`:1`, resolved by the lock file) and the apt packages float. Rule 9 asks for pinned versions in the final Dockerfile. **Decided (Owner, 2026-12-07):** pin the base image by digest in Stage 2.
3. The workspace directory is named `utushi`, not `utsushi`. **Answered (Owner, 2026-12-07):** a mistake; the Owner will move the directory. Nothing in the repository depends on the name.
4. Git in the container rejects the workspace with "dubious ownership" because its top directory belongs to root. Stage 1 passed `-c safe.directory=/workspaces/utushi` on each command and left the global configuration alone. A permanent fix is `git config --global --add safe.directory <workspace path>`.

# P0 stage 3 report: Windows builds

Date: 2026-12-07. Branch: `p0/stage-3-windows-builds`. Pull request: <https://github.com/liveinvalley/utsushi/pull/3>.

## Status

Complete. Both cross builds succeed in the devcontainer, both Windows CI jobs are green, and the artefacts download. The changed Dockerfile has not been built yet: the same `cargo install` and `rustup` steps were run by hand in the current container.

## Done

- Both Windows targets in `rust-toolchain.toml` and in the Dockerfile; `cargo-xwin` in the Dockerfile.
- `tools/utsushi-probe`: prints OS build and process architecture; a stub on other systems.
- `scripts/xbuild.sh`: release build of the workspace for both targets.
- CI jobs `windows-x64` and `windows-arm64`: native build, tests, one run of the probe, artefacts `utsushi-probe-x64` and `utsushi-probe-arm64`. The run of the probe is an addition to the instruction.

## Licence of the Microsoft CRT and Windows SDK

`cargo-xwin` downloads the Microsoft CRT and Windows SDK. Using it means accepting <https://go.microsoft.com/fwlink/?LinkId=2086102>. **Accepted by the Owner on 2026-12-07.** The files are stored in `~/.cache/cargo-xwin`, not in the repository or the image.

## Versions

| Item | Version |
|---|---|
| Rust | 1.100.0 |
| `cargo-xwin` | 0.24.2 |
| MSVC CRT for cross builds | 14.44.17.14 (Visual Studio 2022) |
| Windows SDK for cross builds | 10.0.26100 |
| `lld-link` | 19.1.7 (Debian) |
| `windows` crate | 0.101.0 |
| `actions/upload-artifact` | 7.0.2 |

## Results

| CI job | Runner image | Rust host | OS build printed | Architecture printed |
|---|---|---|---|---|
| `windows-x64` | windows-2025-vs2026, 20261129.326.1 | `x86_64-pc-windows-msvc` | 26100 | `x86_64` |
| `windows-arm64` | windows-11-vs2026-arm64, 20261127.230.1 | `aarch64-pc-windows-msvc` | 26200 | `aarch64` |

The cross-built executables have the right machine type for each target. They have not been run on Windows; CI runs the natively built ones.

`scripts/xbuild.sh` takes 64 s with an empty cache, including the download, and under 1 s when nothing changed. The cache takes 1.1 GB and is lost when the container is rebuilt.

## Deviation: `cargo-xwin` is built from source

The official release binary is linked with musl and is extremely slow at unpacking the SDK in this arm64 container. It was stopped, unfinished, after more than 14 minutes; with one thread it was also unfinished after 8 minutes, most of it kernel time. The same version built with `cargo install --locked` (29 s) unpacks everything in 35 s. The musl memory allocator is the likely cause, but this was not investigated. x86_64 was not tested.

## Reproduce

```
scripts/xbuild.sh
gh run download <run id>
```

## Open questions (Owner, Architect)

1. The executables need `VCRUNTIME140.dll`, which a fresh Windows installation may not have. Stage 5 runs the probe on such machines. Proposal for stage 4: link the CRT statically (`-C target-feature=+crt-static`).
2. Microsoft can service the CRT and SDK packages without changing the version numbers above, so the downloaded files are not pinned by hash.
3. `windows-latest` and `windows-11-arm` change over time, and with them the MSVC toolset. The instruction names these labels.
4. CI runs `clippy` only on Linux, so it does not see Windows-only code. `cargo clippy --target` for both Windows targets passes in the devcontainer. Should a CI step be added in stage 4?

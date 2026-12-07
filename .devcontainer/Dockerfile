# Bootstrap image for utsushi development (works on arm64 and x86_64 hosts).
# Deliberately minimal: Kani, Verus, cargo-deny and cargo-xwin are added,
# with pinned versions, by P0 stages 1-3 (see docs/instructions/p0.md).
FROM mcr.microsoft.com/devcontainers/rust:1-bookworm

RUN apt-get update \
 && export DEBIAN_FRONTEND=noninteractive \
 && apt-get install -y --no-install-recommends \
      build-essential clang lld llvm cmake ninja-build pkg-config \
      python3 python3-pip python3-venv \
      curl wget unzip xz-utils ca-certificates git jq \
 && rm -rf /var/lib/apt/lists/*

USER vscode
RUN rustup component add rustfmt clippy

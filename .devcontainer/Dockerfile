# Image for utsushi development (works on arm64 and x86_64 hosts).
# Debian 13, because the Kani and Verus release binaries need glibc 2.39.
FROM mcr.microsoft.com/devcontainers/rust:1-trixie@sha256:b7d424781c0e8b5b2897f0c57cb69a15675cc2bbd260be24dce6e0672914830e

RUN apt-get update \
 && export DEBIAN_FRONTEND=noninteractive \
 && apt-get install -y --no-install-recommends \
      build-essential clang lld llvm cmake ninja-build pkg-config \
      python3 python3-pip python3-venv \
      curl wget unzip xz-utils ca-certificates git jq \
 && rm -rf /var/lib/apt/lists/*

# cargo-deny: official release binary. Keep the version in step with
# .github/workflows/ci.yml.
ARG CARGO_DENY_VERSION=0.22.3
RUN set -eu; \
    case "$(uname -m)" in \
      aarch64) sha256=7058ed596d0c395c793f8b9da2a5f9c1701bcf80988bead0e3774b30fc15b68d ;; \
      x86_64)  sha256=f035cdae94653ba549241b4ef9e442b35649e9f7f5c1ee462381571763a9ff8c ;; \
      *) echo "unsupported architecture: $(uname -m)" >&2; exit 1 ;; \
    esac; \
    name="cargo-deny-${CARGO_DENY_VERSION}-$(uname -m)-unknown-linux-musl"; \
    curl -sSfL -o /tmp/cargo-deny.tar.gz "https://github.com/EmbarkStudios/cargo-deny/releases/download/${CARGO_DENY_VERSION}/${name}.tar.gz"; \
    echo "${sha256}  /tmp/cargo-deny.tar.gz" | sha256sum -c -; \
    tar -xzf /tmp/cargo-deny.tar.gz -C /usr/local/bin --strip-components=1 --no-same-owner "${name}/cargo-deny"; \
    rm /tmp/cargo-deny.tar.gz; \
    cargo-deny --version

# cargo-xwin: official release binary. The Microsoft CRT and Windows SDK are not
# part of the image; scripts/xbuild.sh downloads them on first use.
ARG CARGO_XWIN_VERSION=0.24.2
RUN set -eu; \
    case "$(uname -m)" in \
      aarch64) sha256=e06ef6883ee0f84039b4ba030c6e9955c2298f1f411474a45b11a999f0ef1eb6 ;; \
      x86_64)  sha256=b17075336a26dbbb11e6ad02c91b198da175f2fab7e252ca60cce532ab61337d ;; \
      *) echo "unsupported architecture: $(uname -m)" >&2; exit 1 ;; \
    esac; \
    curl -sSfL -o /tmp/cargo-xwin.tar.gz "https://github.com/rust-cross/cargo-xwin/releases/download/v${CARGO_XWIN_VERSION}/cargo-xwin-v${CARGO_XWIN_VERSION}.$(uname -m)-unknown-linux-musl.tar.gz"; \
    echo "${sha256}  /tmp/cargo-xwin.tar.gz" | sha256sum -c -; \
    tar -xzf /tmp/cargo-xwin.tar.gz -C /usr/local/bin --no-same-owner cargo-xwin; \
    rm /tmp/cargo-xwin.tar.gz; \
    cargo-xwin --version

USER vscode
RUN rustup component add rustfmt clippy \
 && rustup target add x86_64-pc-windows-msvc aarch64-pc-windows-msvc

# Kani and Verus: official release binaries, also used by the CI job `verify`.
COPY install-verification-tools.sh /tmp/
RUN bash /tmp/install-verification-tools.sh

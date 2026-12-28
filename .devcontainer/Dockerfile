# A plain Debian image with only mise and Git, so building it also proves `mise run setup` (TOOL-2).
FROM debian:trixie-slim@sha256:faa19aad47c2bab02ff384beff2e98af8a452d6a089015a639b502e123d48979 AS base

ENV MISE_VERSION=2026.12.19 \
    MISE_SHA256=7fee46c8757c9f54917b913f79658f9861b0f9fe02034c415277c94a6958fcf9 \
    MISE_DATA_DIR=/opt/mise RUSTUP_HOME=/opt/rustup CARGO_HOME=/opt/cargo \
    MISE_TRUSTED_CONFIG_PATHS=/workspace

RUN apt-get update -qq \
 && apt-get install -y -qq --no-install-recommends ca-certificates curl git \
 && curl -fsSLo /tmp/mise.tar.gz "https://github.com/jdx/mise/releases/download/v${MISE_VERSION}/mise-v${MISE_VERSION}-linux-x64.tar.gz" \
 && echo "${MISE_SHA256}  /tmp/mise.tar.gz" | sha256sum -c - \
 && tar -xzf /tmp/mise.tar.gz -C /usr/local --strip-components=1 \
 && rm /tmp/mise.tar.gz \
 && git config --system --add safe.directory /workspace

WORKDIR /workspace
COPY mise.toml mise.lock ./

# What the checks of documents and scripts need, so that they start quickly (CHK-7). The last stage doesn't build on it,
# because setup.sh has to show that it installs everything itself. Node.js needs libatomic.
FROM base AS small
RUN apt-get update -qq \
 && apt-get install -y -qq --no-install-recommends libatomic1 \
 && mise install --locked node aqua:crate-ci/typos aqua:pnpm/pnpm aqua:zizmorcore/zizmor

FROM base
COPY tools/setup.sh tools/
# Installers and unpacked sources are only needed while installing. Cargo keeps its archives and unpacks them again.
RUN mise run setup \
 && rm -rf /root/.cache/mise/downloads-cas /opt/cargo/registry/src

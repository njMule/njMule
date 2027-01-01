# syntax=docker/dockerfile:1
# SPDX-FileCopyrightText: 2026 Salvatore Coppola and the njMule contributors
# SPDX-License-Identifier: GPL-3.0-or-later
#
# The headless engine with its web interface, run as an unprivileged user: on both amd64 and arm64
# the Rust njmule executable built fully static with musl, alone on an empty base (no libc, no
# shell, no package manager, plus CA certificates for TLS). From the repository root, for the
# platform of the machine that builds it:
#
#   docker build -f packaging/docker/Dockerfile -t njmule .
#
# The release workflow compiles nothing here: it hands over the static executables of its Linux
# jobs as the build context "binary", a directory with amd64/njmule and arm64/njmule, and builds
# both platforms of the image from them.

FROM node:26.15.1-slim@sha256:a74d637856659a6f5bb7e8e815a0c9c0be1901711ae0d0279c1e8a53e8d0c27e AS ui
WORKDIR /src
COPY njmule-engine/assets/openapi.yaml njmule-engine/assets/openapi.yaml
COPY njmule-ui/ njmule-ui/
WORKDIR /src/njmule-ui
RUN npm ci && npm run build && npm run translations && npm run flags && npm run compress

FROM rust:1.100.1@sha256:d8efef4176c256ac3b3a94cb964ce570e37906df5a818b4e8a0993a886b5932f AS build
ARG TARGETARCH
WORKDIR /src
COPY . .
COPY --from=ui /src/njmule-ui/build/shipped /src/njmule-ui/build/shipped
RUN --mount=type=cache,target=/usr/local/cargo/registry,id=njmule-cargo-registry,sharing=locked \
    --mount=type=cache,target=/src/njmule-engine/target,id=njmule-cargo-target,sharing=locked \
    set -eu; \
    mkdir -p "/out/${TARGETARCH}"; \
    case "$TARGETARCH" in \
        amd64) target=x86_64-unknown-linux-musl; cc_var=CC_x86_64_unknown_linux_musl ;; \
        arm64) target=aarch64-unknown-linux-musl; cc_var=CC_aarch64_unknown_linux_musl ;; \
        *) echo "unsupported TARGETARCH: $TARGETARCH" >&2; exit 1 ;; \
    esac; \
    apt-get update -qq && apt-get install -y -qq --no-install-recommends musl-tools; \
    rustup target add "$target"; \
    env "${cc_var}=musl-gcc" cargo build --manifest-path njmule-engine/Cargo.toml \
        --locked --release --target "$target" --bin njmule; \
    cp "njmule-engine/target/${target}/release/njmule" "/out/${TARGETARCH}/njmule"

FROM scratch AS binary
COPY --from=build /out/ /

# Only its CA certificate bundle and passwd/group files are copied into the scratch image.
FROM gcr.io/distroless/base-debian13:latest@sha256:f5e95195e998742ff590b7569bae479accce1226e51ae6c3118954030121cdcb AS distroless

# The user, its directories, /tmp and the notices (with musl's notice, which the static executable
# holds), prepared on the build platform: no emulation.
FROM --platform=${BUILDPLATFORM} busybox:1.38.0@sha256:850f8d5ddea5167d5818f023fbbf809d9dcffc9d3c844e597e26b27b401ab7d5 AS layout
COPY --from=distroless /etc/passwd /etc/group /out/etc/
COPY LICENSE NOTICE THIRD-PARTY.tx[t] packaging/synology/licenses/musl-COPYRIGHT /out/doc/
RUN echo 'njmule:x:1000:1000:njMule:/njmule:/sbin/nologin' >> /out/etc/passwd \
    && echo 'njmule:x:1000:' >> /out/etc/group \
    && chmod 644 /out/doc/* \
    && mkdir -p /out/home/njmule/config /out/home/njmule/data /out/home/njmule/temp \
        /out/home/njmule/incoming /out/tmp

# The static musl executable needs only the CA certificate bundle (taken from distroless) and the
# resolver files Docker mounts.
FROM scratch
ARG TARGETARCH
LABEL org.opencontainers.image.title="njMule" \
    org.opencontainers.image.description="eMule-compatible eD2K and Kad client: headless engine with web interface" \
    org.opencontainers.image.licenses="GPL-3.0-or-later" \
    org.opencontainers.image.source="https://github.com/njMule/njMule" \
    org.opencontainers.image.url="https://github.com/njMule/njMule"
COPY --from=distroless /etc/ssl/certs/ca-certificates.crt /etc/ssl/certs/ca-certificates.crt
COPY --from=layout /out/etc/passwd /out/etc/group /etc/
COPY --from=layout --chmod=1777 /out/tmp /tmp
COPY --from=layout --chown=1000:1000 /out/home/ /
COPY --from=layout /out/doc/ /usr/share/doc/njmule/
COPY --from=binary --chmod=755 /${TARGETARCH}/njmule /usr/local/bin/njmule
USER 1000:1000
WORKDIR /njmule
ENV HOME=/njmule
# The update check tells that a new image is pulled, never that njMule replaces itself.
ENV NJMULE_INSTALL_KIND=docker
# Keep all profile data under /njmule so `docker exec njmule njmule --remote ...` works without --config-dir.
ENV NJMULE_CONFIG_DIR=/njmule
# Listen on every container address by default; set NJMULE_WEBUI_LAN=false to bind loopback only.
# When no password option is given, njMule reads /run/secrets/njmule_webui_password automatically.
ENV NJMULE_WEBUI_LAN=true
# eD2K TCP, client UDP (eD2K and Kad), web interface.
EXPOSE 4662/tcp 4672/udp 4711/tcp
# One volume for everything; temp and incoming may be mounted on their own below it.
VOLUME ["/njmule"]
ENTRYPOINT ["/usr/local/bin/njmule"]

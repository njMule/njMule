#!/usr/bin/env bash
# SPDX-FileCopyrightText: 2026 Salvatore Coppola and the njMule contributors
# SPDX-License-Identifier: GPL-3.0-or-later
#
# Builds a self-hosted single-file Flatpak bundle of njMule offline inside org.gnome.Sdk,
# checks it with flatpak-builder-lint (when available), and exports njmule-<ver>-linux-<arch>.flatpak.
#
# Usage: packaging/linux/flatpak/build-flatpak.sh <version> <arch> <out-dir>
#   arch: x64 or arm64
#   Requires njmule-ui/build/site and njmule-ui/build/shipped to be built beforehand.
set -euo pipefail

if [[ $# -ne 3 ]]; then
    echo "usage: $0 <version> <arch: x64|arm64> <out-dir>" >&2
    exit 1
fi

version="$1"
arch="$2"
out_dir="$(mkdir -p "$3" && cd "$3" && pwd)"

case "$arch" in
    x64)   flatpak_arch="x86_64" ;;
    arm64) flatpak_arch="aarch64" ;;
    *)     echo "unsupported arch: $arch (expected x64 or arm64)" >&2; exit 1 ;;
esac

repo_root="$(cd "$(dirname "$0")/../../.." && pwd)"
cd "$repo_root"

test -f njmule-ui/build/site/index.html || { echo "missing njmule-ui/build/site/index.html" >&2; exit 1; }
test -f njmule-ui/build/shipped/index.html || { echo "missing njmule-ui/build/shipped/index.html" >&2; exit 1; }

# Keep the staging directory under the repository (not /tmp) so sandboxed org.flatpak.Builder can read it.
work="$(mktemp -d "${repo_root}/.flatpak-build.XXXXXX")"
trap 'rm -rf "$work"' EXIT

# Stage only what the Flatpak build needs, avoiding target/, node_modules/, .git/ and .local/.
mkdir -p "$work/src/njmule-ui/build"
for item in \
    VERSION LICENSE NOTICE README.md CHANGELOG.md \
    branding \
    packaging/linux/flatpak \
    njmule-engine/Cargo.toml njmule-engine/Cargo.lock njmule-engine/build.rs \
    njmule-engine/src njmule-engine/assets \
    njmule-desktop/src-tauri/Cargo.toml njmule-desktop/src-tauri/Cargo.lock \
    njmule-desktop/src-tauri/build.rs njmule-desktop/src-tauri/tauri.conf.json \
    njmule-desktop/src-tauri/capabilities njmule-desktop/src-tauri/src
do
    mkdir -p "$work/src/$(dirname "$item")"
    cp -a "$item" "$work/src/$item"
done
cp -a njmule-ui/build/site "$work/src/njmule-ui/build/site"
cp -a njmule-ui/build/shipped "$work/src/njmule-ui/build/shipped"
# njmule-engine/Cargo.toml declares [[test]] path = "tests/main.rs"; keep an empty stub so Cargo parses it.
mkdir -p "$work/src/njmule-engine/tests"
: > "$work/src/njmule-engine/tests/main.rs"
if [[ -f THIRD-PARTY.txt ]]; then
    cp -a THIRD-PARTY.txt "$work/src/THIRD-PARTY.txt"
fi

# Stage the pinned Rust toolchain from the host so flatpak-builder uses the exact MSRV in
# rust-toolchain.toml strictly offline inside org.gnome.Sdk.
rust_sysroot="$(rustc --print sysroot)"
cp -a "$rust_sysroot" "$work/rust-toolchain"

# Vendor both Cargo workspaces into one shared directory so flatpak-builder runs strictly offline.
cargo vendor --locked --manifest-path njmule-engine/Cargo.toml \
    --sync njmule-desktop/src-tauri/Cargo.toml \
    "$work/vendor" > /dev/null

cat > "$work/cargo-config.toml" <<'EOF'
[source.crates-io]
replace-with = "vendored-sources"

[source.vendored-sources]
directory = "vendor"
EOF

# Extract the release date for this version from CHANGELOG.md, falling back to today's UTC date.
release_date="$(awk -v v="$version" '
    $0 ~ "^## \\[" v "\\] - [0-9]{4}-[0-9]{2}-[0-9]{2}" {
        sub(/^.* - /, "")
        print substr($0, 1, 10)
        exit
    }
' CHANGELOG.md)"
if [[ -z "$release_date" ]]; then
    release_date="$(date -u +%Y-%m-%d)"
fi

sed -e "s/@VERSION@/${version}/g" -e "s/@DATE@/${release_date}/g" \
    packaging/linux/flatpak/io.github.njmule.njMule.metainfo.xml \
    > "$work/metainfo-rendered.xml"

if command -v appstreamcli >/dev/null 2>&1; then
    appstreamcli validate --no-net --explain "$work/metainfo-rendered.xml"
    # Pre-check appstreamcli compose on metadata + icons before spending minutes compiling Rust.
    mkdir -p "$work/as-check/root/share/applications" \
             "$work/as-check/root/share/metainfo" \
             "$work/as-check/root/share/icons/hicolor/scalable/apps" \
             "$work/as-check/out"
    cp packaging/linux/flatpak/io.github.njmule.njMule.desktop \
        "$work/as-check/root/share/applications/io.github.njmule.njMule.desktop"
    cp "$work/metainfo-rendered.xml" \
        "$work/as-check/root/share/metainfo/io.github.njmule.njMule.metainfo.xml"
    sed -n '/^<svg/,$p' branding/njmule-icon.svg \
        > "$work/as-check/root/share/icons/hicolor/scalable/apps/io.github.njmule.njMule.svg"
    for size in 32 64 128 256 512; do
        mkdir -p "$work/as-check/root/share/icons/hicolor/${size}x${size}/apps"
        cp "branding/generated/njmule-${size}.png" \
            "$work/as-check/root/share/icons/hicolor/${size}x${size}/apps/io.github.njmule.njMule.png"
    done
    appstreamcli compose \
        --components=io.github.njmule.njMule \
        --prefix=/ \
        --origin=io.github.njmule.njMule \
        --print-report=full \
        --result-root="$work/as-check/out" \
        --data-dir="$work/as-check/out/xml" \
        --icons-dir="$work/as-check/out/icons" \
        "$work/as-check/root"
fi

cp packaging/linux/flatpak/io.github.njmule.njMule.yml "$work/io.github.njmule.njMule.yml"

user_flag=()
builder_extra=()
if ! flatpak info --system org.gnome.Sdk//51 >/dev/null 2>&1 \
    && flatpak info --user org.gnome.Sdk//51 >/dev/null 2>&1; then
    user_flag=(--user)
    flatpak_user_dir="${FLATPAK_USER_DIR:-${XDG_DATA_HOME:-${HOME}/.local/share}/flatpak}"
    builder_extra=(
        "--filesystem=${flatpak_user_dir}:ro"
        "--env=FLATPAK_USER_DIR=${flatpak_user_dir}"
    )
fi

builder_cmd=()
if command -v flatpak-builder >/dev/null 2>&1; then
    builder_cmd=(flatpak-builder)
elif flatpak info org.flatpak.Builder >/dev/null 2>&1; then
    builder_cmd=(flatpak run "${builder_extra[@]}" org.flatpak.Builder)
else
    echo "neither flatpak-builder nor org.flatpak.Builder is installed" >&2
    exit 1
fi

lint_cmd=()
if command -v flatpak-builder-lint >/dev/null 2>&1; then
    lint_cmd=(flatpak-builder-lint)
elif flatpak info org.flatpak.Builder >/dev/null 2>&1; then
    lint_cmd=(flatpak run --command=flatpak-builder-lint org.flatpak.Builder)
fi

"${builder_cmd[@]}" \
    "${user_flag[@]}" \
    --state-dir="$work/state" \
    --force-clean \
    --sandbox \
    --arch="$flatpak_arch" \
    --repo="$work/repo" \
    "$work/build-dir" \
    "$work/io.github.njmule.njMule.yml"

if [[ ${#lint_cmd[@]} -gt 0 ]]; then
    # Run the full Flathub linter and allow only the two errors that require Flathub's own
    # dl.flathub.org/media screenshot mirror (self-hosted bundles host screenshots on GitHub Pages).
    lint_json="$("${lint_cmd[@]}" repo "$work/repo" || true)"
    printf '%s\n' "$lint_json"
    python3 -c '
import json, sys
allowed = {
    "appstream-external-screenshot-url",
    "appstream-screenshots-not-mirrored-in-ostree",
}
data = json.loads(sys.stdin.read())
unexpected = [e for e in data.get("errors", []) if e not in allowed]
if unexpected:
    print("Unexpected flatpak-builder-lint errors:", unexpected, file=sys.stderr)
    sys.exit(1)
' <<< "$lint_json"
fi

bundle="${out_dir}/njmule-${version}-linux-${arch}.flatpak"
flatpak build-bundle \
    --arch="$flatpak_arch" \
    --runtime-repo=https://flathub.org/repo/flathub.flatpakrepo \
    "$work/repo" \
    "$bundle" \
    io.github.njmule.njMule

ls -lh "$bundle"

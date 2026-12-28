#!/bin/sh
# Builds the release archive: dist/yappr-<version>-x86_64-linux.tar.gz
#
#   scripts/package.sh             with Vulkan
#   scripts/package.sh --cpu-only  without
#
# scripts/stage.sh puts the files together; the Arch package uses it as well.
set -eu
cd "$(dirname "$0")/.."

features=
[ "${1:-}" != --cpu-only ] || features=--no-default-features

export YAPPR_RELEASE=1
# shellcheck disable=SC2086
cargo build --release --locked --workspace $features

version="$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -n 1)"
name="yappr-$version"
rm -rf "dist/$name"
mkdir -p "dist/$name"
scripts/stage.sh "dist/$name" "dist/$name/lib"
cp packaging/install.sh packaging/uninstall.sh packaging/launcher.sh \
    packaging/yappr.desktop packaging/yappr.service \
    README.md LICENSE THIRD_PARTY_NOTICES.md "dist/$name/"
mkdir "dist/$name/icons"
for icon in assets/logo/icon-*.png; do
    size="$(basename "$icon" .png)"
    cp "$icon" "dist/$name/icons/${size#icon-}.png"
done

archive="dist/$name-x86_64-linux.tar.gz"
tar --sort=name --owner=0 --group=0 --numeric-owner -C dist -cf - "$name" | gzip -9 >"$archive"
echo "$archive"

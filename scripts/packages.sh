#!/bin/sh
# Makes the packages for Ubuntu, Fedora and Arch, and the AppImage, from what
# scripts/package.sh left in dist/yappr-<version>. Needs nfpm, mksquashfs and the
# start of every AppImage; scripts/build-machine.sh gets them.
#
#   scripts/packages.sh [folder with the source]
#
# The other folder is for a version that is out already and knows nothing of
# packages yet.
set -eu
here="$(cd "$(dirname "$0")/.." && pwd)"
cd "${1:-$here}"

VERSION="$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -n 1)"
export VERSION
files="$PWD/dist/yappr-$VERSION"
[ -x "$files/yappr" ] || {
    echo "packages.sh: run scripts/package.sh first" >&2
    exit 1
}
mkdir -p dist/packages
packages="$PWD/dist/packages"
cd "$files"
for kind in deb rpm archlinux; do
    nfpm package --config "$here/packaging/nfpm.yaml" --packager "$kind" --target "$packages/"
done

# An AppImage is a small program that mounts the files that come after it.
runtime="${APPIMAGE_RUNTIME:-/usr/local/lib/appimage-runtime-x86_64}"
image="$packages/yappr-$VERSION-x86_64.AppImage"
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
inside="$work/AppDir"
install -D -m 755 yappr "$inside/usr/bin/yappr"
mkdir -p "$inside/usr/lib"
cp -R lib "$inside/usr/lib/yappr"
install -D -m 644 yappr.service "$inside/usr/lib/systemd/user/yappr.service"
install -D -m 644 -t "$inside/usr/share/doc/yappr" README.md LICENSE THIRD_PARTY_NOTICES.md
install -m 644 yappr.desktop "$inside/yappr.desktop"
install -m 644 icons/256.png "$inside/yappr.png"
ln -s yappr.png "$inside/.DirIcon"
install -m 755 "$here/packaging/AppRun" "$inside/AppRun"
mksquashfs "$inside" "$work/files" -root-owned -noappend -no-progress -quiet \
    -comp zstd -Xcompression-level 19
cat "$runtime" "$work/files" >"$image"
chmod 755 "$image"

ls -l "$packages"

#!/bin/sh
# Makes the packages for Ubuntu, Fedora and Arch from what scripts/package.sh
# left in dist/yappr-<version>. Needs nfpm; scripts/build-machine.sh gets it.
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
ls -l "$packages"

#!/bin/sh
# Turns a fresh Ubuntu 22.04, such as its container, into a machine that can
# build Yappr and its packages. Run it as root.
#
# A program only runs where glibc is at least as new as the one it was built
# with, so the oldest system we support has to do the building.
set -eu

export DEBIAN_FRONTEND=noninteractive
apt-get update
apt-get install -y --no-install-recommends \
    build-essential ca-certificates clang cmake curl git ninja-build pkg-config \
    python-is-python3 squashfs-tools \
    libasound2-dev libfontconfig-dev libfreetype-dev libvulkan-dev \
    libwayland-dev libxkbcommon-dev

work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT

fetch() { # repository, tag, commit
    folder="$work/${1##*/}"
    git clone -q --depth 1 --branch "$2" -c advice.detachedHead=false "https://github.com/$1" "$folder"
    # Someone can move a tag, but not a commit.
    [ "$(git -C "$folder" rev-parse HEAD)" = "$3" ] || {
        echo "build-machine.sh: $1 $2 isn't what it was" >&2
        exit 1
    }
}

# What Vulkan needs is too old here or missing. These are the versions of
# Ubuntu 24.04, which builds the archive.
fetch KhronosGroup/Vulkan-Headers v1.3.275 217e93c664ec6704ec2d8c36fa116c1a4a1e2d40
fetch KhronosGroup/SPIRV-Headers vulkan-sdk-1.3.275.0 1c6bb2743599e6eb6f37b2969acc0aef812e32e3
fetch google/shaderc v2023.8 e6edd6d48fa5bdd9d176794c6810fae7f8e938e1
for headers in Vulkan-Headers SPIRV-Headers; do
    cmake -S "$work/$headers" -B "$work/$headers/build" -G Ninja \
        -DSPIRV_HEADERS_SKIP_EXAMPLES=ON -DCMAKE_INSTALL_PREFIX=/usr/local
    cmake --install "$work/$headers/build"
done
# Every commit it needs is written down in its DEPS.
(cd "$work/shaderc" && ./utils/git-sync-deps)
cmake -S "$work/shaderc" -B "$work/shaderc/build" -G Ninja -DCMAKE_BUILD_TYPE=Release \
    -DSHADERC_SKIP_TESTS=ON -DSHADERC_SKIP_EXAMPLES=ON -DSHADERC_SKIP_COPYRIGHT_CHECK=ON
cmake --build "$work/shaderc/build" --target glslc_exe
install -m 755 "$work/shaderc/build/glslc/glslc" /usr/local/bin/glslc

nfpm=nfpm_2.49.2_Linux_x86_64.tar.gz
curl -fsSL -o "$work/$nfpm" "https://github.com/goreleaser/nfpm/releases/download/v2.49.2/$nfpm"
echo "494554fc9105c0bcea5c5e8e6cb9b4ac155ff5b22f27501c9e9e8d8803ca1c15  $work/$nfpm" | sha256sum -c -
tar -xzf "$work/$nfpm" -C /usr/local/bin nfpm

runtime="runtime-x86_64"
curl -fsSL -o "$work/$runtime" "https://github.com/AppImage/type2-runtime/releases/download/20251108/$runtime"
echo "2fca8b443c92510f1483a883f60061ad09b46b978b2631c807cd873a47ec260d  $work/$runtime" | sha256sum -c -
install -m 644 "$work/$runtime" "/usr/local/lib/appimage-$runtime"

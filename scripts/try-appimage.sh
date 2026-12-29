#!/bin/sh
# Starts the AppImage on a fresh system, checks what it puts in place, moves it
# and starts it again. Run it as root in a container that may use FUSE, never on
# your own computer:
#
#   docker run --device /dev/fuse --cap-add SYS_ADMIN --security-opt apparmor=unconfined …
#
#   scripts/try-appimage.sh <folder with the AppImage> <version>
set -eu
folder="$(cd "$1" && pwd)"
version="$2"

fail() {
    echo "try-appimage.sh: $*" >&2
    exit 1
}

# What every desktop has, but not a container.
if command -v apt-get >/dev/null; then
    export DEBIAN_FRONTEND=noninteractive
    apt-get update -q
    sound=libasound2t64
    apt-cache show "$sound" >/dev/null 2>&1 || sound=libasound2
    apt-get install -yq --no-install-recommends fuse3 "$sound" libvulkan1 libwayland-client0 \
        libxkbcommon0 libstdc++6 fonts-dejavu-core
elif command -v dnf >/dev/null; then
    dnf install -y fuse3 alsa-lib vulkan-loader libwayland-client libxkbcommon libstdc++ \
        dejavu-sans-fonts
else
    pacman -Syu --noconfirm fuse3 alsa-lib vulkan-icd-loader wayland libxkbcommon libstdc++ \
        ttf-dejavu
fi

HOME="$(mktemp -d)"
XDG_RUNTIME_DIR="$(mktemp -d)"
export HOME XDG_RUNTIME_DIR
unset XDG_DATA_HOME XDG_CONFIG_HOME
link="$HOME/.local/bin/yappr"
mkdir "$HOME/My downloads"
image="$HOME/My downloads/yappr.AppImage"
cp "$folder"/*.AppImage "$image"
chmod +x "$image"

said="$("$image" --version)"
[ "$said" = "yappr $version" ] || fail "it says \"$said\""
[ ! -e "$link" ] || fail "a command alone has put things in place"

(cd "$HOME" && "$image" --appimage-extract >/dev/null)
inside="$HOME/squashfs-root"
[ -d "$inside" ] || inside="$HOME/AppDir"
missing="$(LC_ALL=C ldd "$inside/usr/bin/yappr" "$inside"/usr/lib/yappr/*.so 2>&1 |
    grep -E 'not found|not defined' || true)"
[ -z "$missing" ] || fail "$missing"

try() { # Starts it and asks it something through the link.
    "$image" --background >"$HOME/log" 2>&1 &
    left=100
    until [ -e "$link" ] && "$link" status >"$HOME/status" 2>&1; do
        left=$((left - 1))
        if [ "$left" -le 0 ] || ! kill -0 "$!" 2>/dev/null; then
            cat "$HOME/log" "$HOME/status" >&2
            fail "it doesn't answer"
        fi
        sleep 0.2
    done
    [ "$(readlink "$link")" = "$image" ] || fail "the link goes to $(readlink "$link")"
    "$link" quit
    wait "$!" || { cat "$HOME/log" >&2; fail "it didn't end well"; }
    left=25
    while grep -q '/\.mount_yappr' /proc/mounts; do
        left=$((left - 1))
        [ "$left" -gt 0 ] || fail "it is still mounted"
        sleep 0.2
    done
}

try
for file in "$HOME/.config/systemd/user/yappr.service" "$HOME/.local/share/applications/yappr.desktop"; do
    grep -F "=\"$link\"" "$file" || fail "$file doesn't start it"
done
[ -r "$HOME/.local/share/icons/hicolor/256x256/apps/yappr.png" ] || fail "no icon"

mv "$image" "$HOME/moved.AppImage"
image="$HOME/moved.AppImage"
try
echo "yappr $version works here as an AppImage"

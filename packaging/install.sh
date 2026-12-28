#!/bin/sh
# Installs Yappr for the user who runs it. Everything goes into their home
# directory, so no root is needed. ./uninstall.sh removes it again.
set -eu

here="$(cd "$(dirname "$0")" && pwd)"
data="${XDG_DATA_HOME:-$HOME/.local/share}"
config="${XDG_CONFIG_HOME:-$HOME/.config}"
app="$data/yappr/app"
bin="$HOME/.local/bin"

fail() {
    echo "install.sh: $*" >&2
    exit 1
}

[ "$(id -u)" -ne 0 ] || fail "run this as yourself, not as root"
[ "$(uname -s)-$(uname -m)" = Linux-x86_64 ] || fail "this archive is for 64-bit x86 Linux"
[ -x "$here/yappr" ] || fail "run this from the unpacked archive"

missing="$(ldd "$here/yappr" "$here"/lib/libtranscribe.so* | sed -n 's/^[[:space:]]*\(.*\) => not found.*/\1/p' | sort -u)"
[ -z "$missing" ] || fail "these libraries are missing:
$missing
On Arch: sudo pacman -S --needed alsa-lib libgcc libstdc++ libxkbcommon vulkan-icd-loader wayland"

version="$("$here/yappr" --version | sed -n 's/^yappr //p')"
[ -n "$version" ] || fail "yappr doesn't start on this computer"

if [ -e /usr/bin/yappr ]; then
    echo "Note: a package has installed Yappr in /usr/bin as well. Keep only one of them."
fi

# The new version arrives complete or not at all.
umask 022
mkdir -p "$data/yappr"
chmod 700 "$data/yappr"
mkdir -p "$app/versions" "$bin" "$data/applications" "$config/systemd/user"
new="$app/versions/.installing"
rm -rf "$new"
cp -R "$here" "$new"
rm -rf "$app/versions/.old"
[ ! -e "$app/versions/$version" ] || mv "$app/versions/$version" "$app/versions/.old"
mv "$new" "$app/versions/$version"
rm -rf "$app/versions/.old"

cp "$here/launcher.sh" "$app/launcher.new"
chmod 755 "$app/launcher.new"
mv -f "$app/launcher.new" "$app/launcher"
rm -f "$app/current.new" "$app/trial" "$app/trying" "$app/failed"
ln -s "versions/$version" "$app/current.new"
mv -fT "$app/current.new" "$app/current"

if [ -e "$bin/yappr" ] && [ ! -L "$bin/yappr" ]; then
    mv "$bin/yappr" "$bin/yappr.old"
    echo "Your earlier $bin/yappr is now $bin/yappr.old"
fi
ln -sfn "$app/launcher" "$bin/yappr"

sed "s|^Exec=yappr|Exec=\"$app/launcher\"|" "$here/yappr.desktop" >"$data/applications/yappr.desktop"
for icon in "$here"/icons/*.png; do
    size="$(basename "$icon" .png)"
    mkdir -p "$data/icons/hicolor/${size}x$size/apps"
    cp "$icon" "$data/icons/hicolor/${size}x$size/apps/yappr.png"
done
sed "s|^ExecStart=/usr/bin/yappr|ExecStart=\"$app/launcher\"|" "$here/yappr.service" >"$config/systemd/user/yappr.service"

if command -v update-desktop-database >/dev/null; then
    update-desktop-database -q "$data/applications" || true
fi
if systemctl --user daemon-reload 2>/dev/null && systemctl --user is-active --quiet yappr.service; then
    systemctl --user restart yappr.service
    echo "Yappr is running again, as version $version."
fi

echo "Yappr $version is installed."
for tool in wtype wl-copy; do
    command -v "$tool" >/dev/null || echo "Still needed for inserting text: $tool (packages wtype and wl-clipboard)"
done
case ":$PATH:" in
*":$bin:"*) ;;
*) echo "Note: $bin isn't in your PATH, so a terminal doesn't find the command yappr." ;;
esac
echo "Start it from your app menu, or with: $bin/yappr"

#!/bin/sh
# Installs a package on a fresh system, checks that Yappr can start there, and
# removes it again. Run it as root in a container, never on your own computer.
#
#   scripts/try-package.sh <folder with the packages> <version>
set -eu
folder="$(cd "$1" && pwd)"
version="$2"

if command -v apt-get >/dev/null; then
    export DEBIAN_FRONTEND=noninteractive
    apt-get update -q
    apt-get install -yq "$folder"/*.deb
    remove="apt-get remove -yq yappr"
elif command -v dnf >/dev/null; then
    dnf install -y "$folder"/*.rpm
    remove="dnf remove -y yappr"
else
    # A partly updated Arch isn't one that exists.
    pacman -Syu --noconfirm
    pacman -U --noconfirm "$folder"/*.pkg.tar.zst
    remove="pacman -R --noconfirm yappr"
fi

said="$(yappr --version)"
[ "$said" = "yappr $version" ] || {
    echo "try-package.sh: it says \"$said\"" >&2
    exit 1
}
# The engine's modules are loaded while it runs, so a missing library would
# only show when someone dictates.
missing="$(LC_ALL=C ldd /usr/bin/yappr /usr/lib/yappr/*.so 2>&1 | grep -E 'not found|not defined' || true)"
[ -z "$missing" ] || {
    echo "$missing" >&2
    exit 1
}
for file in /usr/lib/systemd/user/yappr.service /usr/share/applications/yappr.desktop \
    /usr/share/icons/hicolor/256x256/apps/yappr.png; do
    [ -r "$file" ] || { echo "try-package.sh: no $file" >&2; exit 1; }
done
for program in wl-copy wtype; do
    command -v "$program" >/dev/null || { echo "try-package.sh: no $program" >&2; exit 1; }
done

$remove
[ ! -e /usr/bin/yappr ] && [ ! -e /usr/lib/yappr ] || {
    echo "try-package.sh: something is left behind" >&2
    exit 1
}
echo "yappr $version works here"

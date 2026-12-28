#!/bin/sh
# Removes what install.sh installed. Your history, settings and models stay,
# unless you ask for --everything.
set -eu

data="${XDG_DATA_HOME:-$HOME/.local/share}"
config="${XDG_CONFIG_HOME:-$HOME/.config}"
state="${XDG_STATE_HOME:-$HOME/.local/state}"
cache="${XDG_CACHE_HOME:-$HOME/.cache}"
app="$data/yappr/app"
bin="$HOME/.local/bin/yappr"

[ "$(id -u)" -ne 0 ] || {
    echo "uninstall.sh: run this as yourself, not as root" >&2
    exit 1
}

everything=
case "${1:-}" in
"") ;;
--everything)
    echo "This also deletes your history, recordings, settings, pairings and all"
    echo "models in $data/yappr, including those of the old Yappr."
    printf 'Type yes to go on: '
    read -r answer
    [ "$answer" = yes ] || exit 1
    everything=yes
    ;;
*)
    echo "usage: uninstall.sh [--everything]" >&2
    exit 1
    ;;
esac

if [ -x "$app/current/yappr" ]; then
    "$app/current/yappr" quit >/dev/null 2>&1 || true
fi
systemctl --user disable --now yappr.service >/dev/null 2>&1 || true

rm -f "$config/systemd/user/yappr.service" "$data/applications/yappr.desktop"
rm -f "$data"/icons/hicolor/*/apps/yappr.png
if [ "$(readlink "$bin" 2>/dev/null)" = "$app/launcher" ]; then
    rm -f "$bin"
fi
rm -rf "$app"
systemctl --user daemon-reload 2>/dev/null || true
if command -v update-desktop-database >/dev/null; then
    update-desktop-database -q "$data/applications" || true
fi

if [ -n "$everything" ]; then
    rm -rf "$data/yappr" "$config/yappr" "$state/yappr" "$cache/yappr"
    echo "Yappr and everything it saved are gone."
else
    echo "Yappr is gone. Your history and models are still in $data/yappr,"
    echo "your settings in $config/yappr."
fi
echo "If you added a key for it, remove those lines from your Hyprland settings."

#!/bin/sh
# Starts Yappr. Updates replace everything except this file: it starts the
# version in use, gives a new version a try, and goes back if that fails.
#
#   current         the version in use, a link into versions/
#   trial           a new version to try at the next start
#   trying          the version being tried, the process that watches it, and
#                   which start of the computer that was; the new version
#                   deletes this once it works, and turns it back into "trial"
#                   if it is asked to quit before that
#   failed          a version that didn't start, for the old one to report
#   backup/         the history and settings from before the trial

data="${XDG_DATA_HOME:-$HOME/.local/share}/yappr"
config="${XDG_CONFIG_HOME:-$HOME/.config}/yappr"
app="$data/app"
seconds="${YAPPR_TRIAL_SECONDS:-60}"
boot="$(cat /proc/sys/kernel/random/boot_id 2>/dev/null)"

start() {
    exec "$app/current/yappr" "$@"
}

# Only starting the app itself can be a trial. Commands always go to the
# version in use.
case "${1:-}" in
"" | --background) ;;
*) start "$@" ;;
esac

# Whatever can't be put back stays in backup/. The history is moved and not
# copied, because the disk may be full.
go_back() {
    if [ -f "$app/backup/yappr.db" ]; then
        rm -f "$data/yappr.db-wal" "$data/yappr.db-shm"
        mv -f "$app/backup/yappr.db" "$data/yappr.db"
    fi
    if [ -f "$app/backup/settings.toml" ]; then
        cp -p "$app/backup/settings.toml" "$config/settings.toml.restored" &&
            mv -f "$config/settings.toml.restored" "$config/settings.toml" &&
            rm -f "$app/backup/settings.toml"
    fi
    mv -f "$app/trying" "$app/failed"
}

gone() { # process
    [ -r "/proc/$1/stat" ] || return 0
    case "$(cat "/proc/$1/stat" 2>/dev/null)" in
    "" | *") Z "* | *") X "*) return 0 ;;
    esac
    return 1
}

watched() { # Whether the process that wrote "trying" is still at it.
    new='' watcher='' when=''
    { read -r new && read -r watcher && read -r when; } 2>/dev/null <"$app/trying"
    [ -n "$watcher" ] && [ "$watcher" != "$$" ] && [ "$when" = "$boot" ] &&
        ! gone "$watcher" && grep -q yappr "/proc/$watcher/cmdline" 2>/dev/null
}

# A trial is running right now, and this is someone asking for the window.
# Starting the old version before that is decided would get in its way.
left=$((seconds * 5 + 50))
while [ -f "$app/trying" ] && watched; do
    [ "$left" -gt 0 ] || start "$@"
    sleep 0.2
    left=$((left - 1))
done

if [ -f "$app/trying" ]; then
    # The computer went off during the trial.
    if [ "$(readlink "$app/current")" = "versions/$new" ]; then
        rm -f "$app/trying"
    else
        rm -f "$app/trial"
        go_back
    fi
fi

[ -f "$app/trial" ] || start "$@"

read -r new <"$app/trial"
printf '%s\n%s\n%s\n' "$new" "$$" "$boot" >"$app/trying.$$"
# A link can't replace a file, so only one of two launchers gets to try.
if ! ln "$app/trying.$$" "$app/trying" 2>/dev/null; then
    rm -f "$app/trying.$$"
    [ -f "$app/trying" ] || start "$@"
    exec "$0" "$@"
fi
rm -f "$app/trying.$$" "$app/trial"

stopping=
child=
trap 'stopping=yes; [ -n "$child" ] && kill -TERM "$child" 2>/dev/null' TERM INT HUP

"$app/versions/$new/yappr" "$@" &
child=$!
left=$((seconds * 5))
while [ -e "$app/trying" ] && ! gone "$child" && [ "$left" -gt 0 ] && [ -z "$stopping" ]; do
    sleep 0.2
    left=$((left - 1))
done

if [ -e "$app/trying" ] && [ -z "$stopping" ]; then
    kill -KILL "$child" 2>/dev/null
    wait "$child" 2>/dev/null
    trap - TERM INT HUP
    go_back
    start "$@"
fi

# It works, or someone stopped it before that was clear.
wait "$child"
code=$?
while ! gone "$child"; do
    wait "$child"
    code=$?
done
if [ -e "$app/trying" ]; then
    printf '%s\n' "$new" >"$app/trial"
    rm -f "$app/trying"
fi
exit "$code"

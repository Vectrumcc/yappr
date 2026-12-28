#!/bin/sh
# Starts Yappr. Updates replace everything except this file: it starts the
# version in use, gives a new version a try, and goes back if that fails.
#
#   current         the version in use, a link into versions/
#   trial           a new version to try at the next start
#   trying          the version being tried, and the process that watches it;
#                   the new version deletes this once it works
#   failed          a version that didn't start, for the old one to report
#   backup/         the history and settings from before the trial

data="${XDG_DATA_HOME:-$HOME/.local/share}/yappr"
config="${XDG_CONFIG_HOME:-$HOME/.config}/yappr"
app="$data/app"
seconds="${YAPPR_TRIAL_SECONDS:-60}"

start() {
    exec "$app/current/yappr" "$@"
}

# Only starting the app itself can be a trial. Commands always go to the
# version in use.
case "${1:-}" in
"" | --background) ;;
*) start "$@" ;;
esac

restore() { # from backup, to
    [ -f "$app/backup/$1" ] || return 0
    cp -p "$app/backup/$1" "$2.restored" && mv -f "$2.restored" "$2"
}

go_back() {
    if [ -f "$app/backup/yappr.db" ]; then
        rm -f "$data/yappr.db-wal" "$data/yappr.db-shm"
        restore yappr.db "$data/yappr.db"
    fi
    restore settings.toml "$config/settings.toml"
    mv -f "$app/trying" "$app/failed"
}

gone() { # process
    [ -r "/proc/$1/stat" ] || return 0
    case "$(cat "/proc/$1/stat" 2>/dev/null)" in
    "" | *") Z "* | *") X "*) return 0 ;;
    esac
    return 1
}

if [ -f "$app/trying" ]; then
    { read -r new && read -r watcher; } <"$app/trying"
    if ! gone "$watcher" && grep -q yappr "/proc/$watcher/cmdline" 2>/dev/null; then
        # A trial is running right now; this is someone asking for the window.
        start "$@"
    fi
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
printf '%s\n%s\n' "$new" "$$" >"$app/trying.new"
mv -f "$app/trying.new" "$app/trying"
rm -f "$app/trial"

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

#!/usr/bin/env bash
# Probe of the Nextcloud window (174 NA1, the folders): its content at the
# float size with fake states, no service. Folders (synced, syncing,
# conflict, paused, error, pending, one added here), not signed in, then
# the account's steps: 1 the server, 2 waiting (the page opened once, on
# the press), 3 done, then "Add folder…" (the server's folders filtered and
# opened, one already syncing refused, add_folder sent), then failed
# folders (each says why; its actions pressed: sync_now, skip_file,
# unskip_file, pause; Show log opens the last run's log), then "Choose
# what to sync" from a pair's skipped-folders line (a folder unticked, one
# ticked again, a config one locked; Apply sends skip_folder and
# unskip_folder). Prints PROBE
# lines; with an output dir also the pictures. Isolated: a private Xvfb
# (-nolisten unix), temporary XDG dirs and socket, no D-Bus, a fake
# xdg-open that only records.
#   KIT=<kit checkout> nix develop -c tools/window-probe/run.sh [<outdir>]
# KIT defaults to ../kit beside this repo (it needs the kit's shared-account
# QML: the kit branch `nextcloud` until it is tagged).
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
repo=$(cd "$here/../.." && pwd)
kit=$(cd "${KIT:-$repo/../kit}" && pwd)
out=${1:-}
qs=${QS:-$(command -v qs || true)}
[ -n "$qs" ] || {
    echo "run.sh: qs not found (run in nix develop or set QS)" >&2
    exit 1
}
. "$repo/tools/lib/xvfb.sh"
rt=$(mktemp -d "${TMPDIR:-/tmp}/ncwin.XXXX")
xpid=""
cleanup() {
    [ -n "$xpid" ] && {
        kill "$xpid" 2>/dev/null || true
        wait "$xpid" 2>/dev/null || true
    }
    rm -r -- "$rt"
}
trap cleanup EXIT
# Quickshell loads only files inside its config folder: the app's own QML
# (links left out), the kit's at the links.txt paths, and the probe.
mkdir -p "$rt/cfg" "$rt/bin"
(cd "$repo/shell" && find . -type f -name '*.qml' -o -type f -name qmldir -o -type f -name '*.js') |
    while read -r f; do
        mkdir -p "$rt/cfg/$(dirname "$f")"
        cp "$repo/shell/$f" "$rt/cfg/$f"
    done
while read -r p r t; do
    case "$p" in "" | "#"*) continue ;; esac
    [ "$r" = kit ] || continue
    p=${p#shell/}
    mkdir -p "$rt/cfg/$(dirname "$p")"
    # Already there as files (a tree the kit package filled in): keep them.
    [ -e "$rt/cfg/$p" ] && continue
    src="$kit/$t"
    # A checkout has qml/…; the kit package (a flake check) has it at its top.
    [ -e "$src" ] || src="$kit/${t#qml/}"
    ln -s "$src" "$rt/cfg/$p"
done <"$repo/links.txt"
[ -d "$rt/cfg/assets/fonts" ] || ln -sfn "${SPECTRA_FONT_DIR:-$(cd "$repo/shell/assets/fonts" && pwd -P)}" "$rt/cfg/assets/fonts"
cp "$here/shell.qml" "$rt/cfg/"
printf '#!/bin/sh\necho "$@" >>"%s/opened"\n' "$rt" >"$rt/bin/xdg-open"
chmod +x "$rt/bin/xdg-open"
[ -z "$out" ] || mkdir -p "$out"
# Pictures need a real X server; the PROBE lines alone (a flake check) run offscreen.
platform=offscreen display=""
if [ -n "$out" ]; then
    xvfb_up 900x560x24 "$rt/xvfb.log"
    xpid=$XVFB_PID platform=xcb display=$XVFB_DISPLAY
fi
env -i HOME="$rt" PATH="$rt/bin:$PATH" LANG="${LANG:-C.UTF-8}" XDG_RUNTIME_DIR="$rt" XDG_CACHE_HOME="$rt/c" \
    XDG_STATE_HOME="$rt/s" XDG_CONFIG_HOME="$rt/cf" DISPLAY="$display" QT_QPA_PLATFORM=$platform LIBGL_ALWAYS_SOFTWARE=1 \
    DBUS_SESSION_BUS_ADDRESS=disabled: SPECTRA_SOCKET="$rt/probe.sock" SPECTRA_NEXTCLOUD_APP=1 \
    PROBE_OUT="${out:+$(cd "$out" && pwd)}" \
    timeout 60 "$qs" -p "$rt/cfg/shell.qml" >"$rt/log" 2>&1 || true
grep -E "PROBE|WARN|ERROR|TypeError|ReferenceError|Cannot|not a type|is not" "$rt/log" |
    grep -vE "DBus|HYPRLAND|wl_display|IPC server" || true
echo "PROBE xdg-open calls: $(cat "$rt/opened" 2>/dev/null | wc -l) $(cat "$rt/opened" 2>/dev/null | tr '\n' ' ')"
# A check: QML errors or no probe lines fail it.
if grep -qE "TypeError|ReferenceError|not a type|is not defined|is not installed" "$rt/log" || ! grep -q "PROBE" "$rt/log"; then
    echo "run.sh: the probe failed (log above)" >&2
    exit 1
fi
# One open per press: Continue, then the later "Open the page again"; a
# double click on Continue must not open the page a second time.
opened=$(cat "$rt/opened" 2>/dev/null | wc -l)
if [ "$opened" != 2 ]; then
    echo "run.sh: the login page opened $opened times, expected 2 (Continue, then Open the page again)" >&2
    exit 1
fi

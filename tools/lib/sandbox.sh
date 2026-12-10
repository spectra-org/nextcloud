#!/usr/bin/env bash
# Runs a live check so that it cannot reach the user's session and nothing it
# starts outlives it (bash; executable as tools/sandbox, or sourced).
#   tools/sandbox [--net] [--wayland] [--vgem] [--env VAR=VAL]... [--] <cmd> [args...]
#   . tools/lib/sandbox.sh; sandbox_reexec "$0" "$@"   (a script re-runs itself inside)
# Inside: own user, PID and mount namespace (the command's PID 1 dies with the
# wrapper, killed or not, and takes every child, double-forked ones too); a
# fresh tmpfs over /run/user/$UID (no real session bus, Wayland, Hyprland,
# PipeWire, keyring or systemd sockets), empty ~/.config/spectra and
# ~/.local/state/spectra; temp HOME and XDG dirs on it; a private session bus
# with no service activation; SPECTRA_SOCKET/CONFIG/VAULT_CONFIG on temp files
# (features that touch hardware or the network off, vault fill off);
# SPECTRA_SERVICES=spawn; PATH without the user's and system profiles (no
# installed spectra-*); no network but loopback.
#   --net      keep the host network (an inner 127.0.0.1 server works without it)
#   --wayland  pass the real WAYLAND_DISPLAY socket in (a nested Hyprland's window)
#   --env      set a variable inside, after the defaults
#   --vgem     keep vgem's card node (a VM without a GPU renders with llvmpipe
#              on vgem, spectra-org/shell/nix/vm/demo-video.nix; it has no display to take)
# A private tmpfs over /tmp (its own /tmp/.X11-unix; no session lock files or
# sockets) with these host paths bound back in: /tmp/claude-$UID, $TMPDIR and
# every /tmp/... path among the command's arguments and --env values (also
# after a `=`; a missing one keeps its nearest existing parent), so an output
# dir passed in stays visible outside; anything else written to /tmp, and a
# path only named in an inherited variable, is gone with the sandbox (pass it
# as an argument, --env or under /tmp/claude-$UID). No /dev/input and no DRM card nodes (vgem's with --vgem)
# (/dev/dri/renderD* stay, for GPU rendering).
# Your own uid inside; the system bus stays shared.

sandbox_reexec() {
    local self=$1
    shift
    [ "${SPECTRA_SANDBOX:-}" = 1 ] && return 0
    exec "$(dirname "$(readlink -f "${BASH_SOURCE[0]}")")/sandbox.sh" "${SANDBOX_OPTS[@]}" -- "$(readlink -f "$self")" "$@"
}

_sandbox_path() {
    local d out='' block=$1 h=$SANDBOX_REAL_HOME
    local IFS=:
    for d in $PATH; do
        case $d in
        /etc/profiles/* | "$h"/.nix-profile/* | "$h"/.local/state/nix/* | /nix/profile/* | /nix/var/nix/profiles/*) continue ;;
        /run/current-system/*) out=$out:$block ;;
        esac
        out=$out:$d
    done
    echo "${out#:}"
}

# The host /tmp paths to keep (see the header), one per line.
_sandbox_tmp_keep() {
    local a p
    local -a envs
    read -r -a envs <<<"$SANDBOX_ENVS"
    printf '%s\n' "/tmp/claude-$SANDBOX_UID" "${TMPDIR:-}" "$@" "${envs[@]}" | while IFS= read -r a; do
        case $a in /tmp/?*) ;; *=/tmp/?*) a=/tmp/${a#*=/tmp/} ;; *) continue ;; esac
        p=$(realpath -m -- "$a" 2>/dev/null) || continue
        while [ "$p" != / ] && [ "$p" != /tmp ] && [ ! -e "$p" ]; do p=$(dirname "$p"); done
        case $p in /tmp/?*) printf '%s\n' "$p" ;; esac
    done | LC_ALL=C sort -u
}

# A private /tmp with the kept host paths bound back in.
_sandbox_tmp() {
    local rt=$1 p rel last=
    shift
    local -a keep
    mapfile -t keep < <(_sandbox_tmp_keep "$@")
    mkdir "$rt/.host-tmp"
    # Recursive: in a user namespace a plain bind of a tree with mounts
    # below it (a VM's shares under /tmp) fails.
    mount --rbind /tmp "$rt/.host-tmp"
    mount -t tmpfs -o mode=1777,size=4g sandbox-tmp /tmp
    mkdir -m 1777 /tmp/.X11-unix
    for p in "${keep[@]}"; do
        # Sorted, so a parent comes first and already carries its children
        # (a missed one is bound twice, harmlessly).
        [ -n "$last" ] && [[ $p/ == "$last"* ]] && continue
        last=$p/
        rel=${p#/tmp/}
        if [ -d "$rt/.host-tmp/$rel" ]; then
            mkdir -p "/tmp/$rel"
        else
            mkdir -p "$(dirname "/tmp/$rel")"
            touch "/tmp/$rel"
        fi
        mount --rbind "$rt/.host-tmp/$rel" "/tmp/$rel"
    done
    umount -l "$rt/.host-tmp"
    rmdir "$rt/.host-tmp"
}

# Whether a DRM node is vgem's (a faux device on newer kernels, else its driver).
#   sandbox_is_vgem /dev/dri/<node>
sandbox_is_vgem() {
    local d=/sys/class/drm/${1##*/}/device
    [ "$(basename "$(readlink -f "$d")")" = vgem ] || [ "$(basename "$(readlink -f "$d/driver")")" = vgem ]
}

# No input devices and no DRM card nodes (vgem's with --vgem); the render nodes stay.
_sandbox_dev() {
    local rt=$1 n
    [ ! -d /dev/input ] || mount -t tmpfs -o mode=755,size=4k sandbox-input /dev/input
    [ -d /dev/dri ] || return 0
    mkdir "$rt/.dri"
    for n in /dev/dri/renderD* /dev/dri/card*; do
        [ -e "$n" ] || continue
        case $n in /dev/dri/card*) [ "$SANDBOX_VGEM" = 1 ] && sandbox_is_vgem "$n" || continue ;; esac
        touch "$rt/.dri/${n##*/}"
        mount --bind "$n" "$rt/.dri/${n##*/}"
    done
    mount -t tmpfs -o mode=755,size=4k sandbox-dri /dev/dri
    for n in "$rt"/.dri/*; do
        [ -e "$n" ] || continue
        touch "/dev/dri/${n##*/}"
        mount --bind "$n" "/dev/dri/${n##*/}"
        umount "$n"
        rm -f -- "$n"
    done
    rmdir "$rt/.dri"
}

# Root inside the namespace: mounts, then the command as the user, not as PID 1.
_sandbox_root() {
    local uid=$SANDBOX_UID rt=/run/user/$SANDBOX_UID h=$SANDBOX_REAL_HOME d
    exec 3<"$rt"
    mount -t tmpfs -o mode=700,size=512m sandbox "$rt"
    for d in "$h/.config/spectra" "$h/.local/state/spectra"; do
        [ -d "$d" ] && mount -t tmpfs -o ro,mode=755,size=4k sandbox "$d"
    done
    if [ "$SANDBOX_WAYLAND" = 1 ]; then
        touch "$rt/$WAYLAND_DISPLAY"
        mount --bind "/proc/self/fd/3/$WAYLAND_DISPLAY" "$rt/$WAYLAND_DISPLAY"
    fi
    exec 3<&-
    _sandbox_tmp "$rt" "$@"
    _sandbox_dev "$rt"
    [ "$SANDBOX_NET" = 1 ] || ip link set lo up 2>/dev/null || true
    mkdir -p "$rt/home" "$rt/config" "$rt/state" "$rt/cache" "$rt/data" "$rt/block"
    for d in /run/current-system/sw/bin/spectra*; do
        [ -e "$d" ] || continue
        printf '#!/bin/sh\necho "sandbox: installed %s is blocked" >&2\nexit 127\n' "${d##*/}" >"$rt/block/${d##*/}"
        chmod +x "$rt/block/${d##*/}"
    done
    cat >"$rt/bus.conf" <<EOF
<busconfig>
  <type>session</type>
  <listen>unix:dir=$rt</listen>
  <auth>EXTERNAL</auth>
  <policy context="default">
    <allow send_destination="*" eavesdrop="true"/>
    <allow eavesdrop="true"/>
    <allow own="*"/>
  </policy>
</busconfig>
EOF
    printf '%s\n' '[notifications]' 'enable = false' '[weather]' 'enable = false' \
        '[screenshot]' 'enable = false' '[record]' 'enable = false' \
        '[brightness]' 'enable = false' >"$rt/config.toml"
    printf '%s\n' '[fill]' 'enable = false' >"$rt/vault.toml"

    local keep=()
    [ "$SANDBOX_WAYLAND" = 1 ] && keep=(WAYLAND_DISPLAY="$WAYLAND_DISPLAY")
    local -a envs
    read -r -a envs <<<"$SANDBOX_ENVS"
    unshare --user --map-user="$uid" --map-group="$SANDBOX_GID" -- \
        env -u WAYLAND_DISPLAY -u DISPLAY -u HYPRLAND_INSTANCE_SIGNATURE -u SWAYSOCK -u NIRI_SOCKET \
        -u XAUTHORITY -u DBUS_SESSION_BUS_ADDRESS -u SSH_AUTH_SOCK -u GNOME_KEYRING_CONTROL \
        -u PULSE_SERVER -u PIPEWIRE_REMOTE -u TMUX -u TMUX_PANE -u HYPRLAND_CMD -u XDG_CURRENT_DESKTOP -u XDG_SESSION_ID -u XDG_SEAT -u XDG_VTNR \
        -u SANDBOX_STAGE -u SANDBOX_NET -u SANDBOX_WAYLAND -u SANDBOX_VGEM -u SANDBOX_ENVS -u SANDBOX_UID -u SANDBOX_GID -u SANDBOX_REAL_HOME \
        "${keep[@]}" \
        SPECTRA_SANDBOX=1 PATH="$(_sandbox_path "$rt/block")" \
        CARGO_HOME="${CARGO_HOME:-$h/.cargo}" HOME="$rt/home" XDG_RUNTIME_DIR="$rt" \
        XDG_CONFIG_HOME="$rt/config" XDG_STATE_HOME="$rt/state" XDG_CACHE_HOME="$rt/cache" \
        XDG_DATA_HOME="$rt/data" SPECTRA_SOCKET="$rt/s" SPECTRA_CONFIG="$rt/config.toml" \
        SPECTRA_VAULT_CONFIG="$rt/vault.toml" SPECTRA_SERVICES=spawn \
        "${envs[@]}" \
        dbus-run-session --config-file="$rt/bus.conf" -- "$@"
}

_sandbox_main() {
    if [ "${SANDBOX_STAGE:-}" = root ]; then
        shift # the --
        _sandbox_root "$@"
        return
    fi
    if [ "${SPECTRA_SANDBOX:-}" = 1 ]; then
        echo "sandbox: already inside one" >&2
        return 2
    fi
    local net=0 wl=0 vgem=0 envs=() a
    while [ $# -gt 0 ]; do
        case $1 in
        --net) net=1 ;;
        --vgem) vgem=1 ;;
        --wayland) wl=1 ;;
        --env)
            a=$2
            case $a in *' '*)
                echo "sandbox: --env value with a space: $a" >&2
                return 2
                ;;
            esac
            envs+=("$a")
            shift
            ;;
        --) shift && break ;;
        -*)
            echo "sandbox: unknown option $1" >&2
            return 2
            ;;
        *) break ;;
        esac
        shift
    done
    [ $# -gt 0 ] || {
        echo "usage: tools/sandbox [--net] [--wayland] [--vgem] [--env VAR=VAL]... [--] <cmd> [args...]" >&2
        return 2
    }
    if [ "$wl" = 1 ] && [ -z "${WAYLAND_DISPLAY:-}" ]; then
        echo "sandbox: --wayland without WAYLAND_DISPLAY" >&2
        return 2
    fi
    local nsflags=(--user --map-root-user --pid --fork --kill-child --mount-proc)
    [ "$net" = 1 ] || nsflags+=(--net)
    # unshare --fork ignores SIGINT/SIGTERM, but its SIGKILL takes the
    # namespace's PID 1 (--kill-child) and so everything inside. So: SIGKILL
    # it on any signal here, and via pdeathsig when this wrapper is killed.
    exec 3<&0
    env SANDBOX_STAGE=root SANDBOX_NET=$net SANDBOX_WAYLAND=$wl SANDBOX_VGEM=$vgem SANDBOX_ENVS="${envs[*]}" \
        SANDBOX_UID="$(id -u)" SANDBOX_GID="$(id -g)" SANDBOX_REAL_HOME="$HOME" \
        setpriv --pdeathsig KILL -- \
        unshare "${nsflags[@]}" -- bash "$(readlink -f "${BASH_SOURCE[0]}")" -- "$@" <&3 &
    local child=$! rc=0
    exec 3<&-
    trap 'kill -KILL $child 2>/dev/null; exit 130' INT
    trap 'kill -KILL $child 2>/dev/null; exit 143' TERM
    trap 'kill -KILL $child 2>/dev/null; exit 129' HUP
    wait "$child" || rc=$?
    return "$rc"
}

if [ "${BASH_SOURCE[0]}" = "$0" ]; then
    set -euo pipefail
    _sandbox_main "$@"
fi

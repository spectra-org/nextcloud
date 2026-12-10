# A private Xvfb display for test tools (sourced, bash). Never :0 or any
# display in use: Xvfb -displayfd checks only lock files and its own socket
# kinds, so with -nolisten unix it could take a number whose server listens
# only on a file socket (an Xwayland), and X clients of the session (which
# try the abstract socket first) would reach the test server. So: an
# explicit number from 90 up with no lock file, no file socket and no
# abstract socket (read-only checks: never touch /tmp/.X11-unix or the
# locks), abstract socket only (-nolisten unix), and a loud failure when
# the display would be the session's own.
#   xvfb_free_display            prints a free number (≥ 90) or fails
#   xvfb_start <num> <WxHxD> <log>  starts Xvfb :<num>, sets XVFB_PID, waits
#   xvfb_guard <num>             fails when :<num> is the session's DISPLAY

xvfb_free_display() {
    local used n
    used=$(ss -xl 2>/dev/null | grep -o '@/tmp/.X11-unix/X[0-9]*' | tr -dc '0-9\n' || true)
    for n in $(seq 90 189); do
        [ -e "/tmp/.X$n-lock" ] && continue
        [ -e "/tmp/.X11-unix/X$n" ] && continue
        grep -qx "$n" <<<"$used" && continue
        echo "$n"
        return 0
    done
    echo "xvfb.sh: no free X display in 90-189" >&2
    return 1
}

xvfb_guard() {
    local mine=${DISPLAY:-} n=$1
    mine=${mine#:}
    mine=${mine%%.*}
    if [ "$n" -lt 90 ] || { [ -n "$mine" ] && [ "$mine" = "$n" ]; }; then
        echo "xvfb.sh: refusing display :$n (the session's is :${mine:-none}; tests use 90+)" >&2
        exit 1
    fi
}

xvfb_start() {
    local n=$1 screen=$2 log=$3
    xvfb_guard "$n"
    Xvfb ":$n" -screen 0 "$screen" -nolisten tcp -nolisten unix >"$log" 2>&1 &
    XVFB_PID=$!
    local _
    for _ in $(seq 50); do
        ss -xl 2>/dev/null | grep -q "@/tmp/.X11-unix/X$n\b" && return 0
        kill -0 "$XVFB_PID" 2>/dev/null || break
        sleep 0.1
    done
    echo "xvfb.sh: Xvfb :$n did not start (see $log)" >&2
    return 1
}

# Picks and starts one (a few tries: another test may take the same
# number at the same moment); sets XVFB_DISPLAY (":N") and XVFB_PID.
xvfb_up() {
    local screen=$1 log=$2 n _
    for _ in 1 2 3 4 5; do
        n=$(xvfb_free_display) || return 1
        if xvfb_start "$n" "$screen" "$log"; then
            XVFB_DISPLAY=":$n"
            return 0
        fi
        kill "$XVFB_PID" 2>/dev/null || true
    done
    return 1
}

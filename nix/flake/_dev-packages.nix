pkgs:
with pkgs; [
    dbus # the tests' private bus (dbus-daemon), tools/sandbox
    socat
    coreutils
]

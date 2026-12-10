# The VM checks' helpers (sync.nix, ocs.nix). Set before: PASS (alice's
# login password), NC (the service's binary), BASE (the server), OPENED
# (the stand-in for qs and the window).
import json
import re
import shlex
import time
from urllib.parse import quote, unquote

HOME = "/home/alice"
t_start = time.time()


def dav_url(path, who="alice"):
    return f"{BASE}/remote.php/dav/files/{who}" + quote(path)


def user(cmd, check=True):
    c = ("runuser -u alice -- env HOME=/home/alice XDG_RUNTIME_DIR=/run/user/1000 "
         "DBUS_SESSION_BUS_ADDRESS=unix:path=/run/user/1000/bus sh -c " + shlex.quote(cmd))
    return machine.succeed(c) if check else machine.execute(c)


def dav(method, path, data=None, check=True, who="alice", pw=None):
    pw = pw or PASS
    c = f"curl -sS -f -u {who}:{shlex.quote(pw)} -X {method} {shlex.quote(dav_url(path, who))}"
    if data is not None:
        c = f"printf %s {shlex.quote(data)} | " + c + " --data-binary @-"
    return machine.succeed(c) if check else machine.execute(c)


def server_files(path, who="alice"):
    body = machine.succeed(f"curl -sS -f -u {who}:{shlex.quote(PASS)} -X PROPFIND -H 'Depth: 1' {shlex.quote(dav_url(path, who))}")
    names = re.findall(r"<d:href>([^<]*)</d:href>", body)
    return sorted(unquote(n).rstrip("/").rsplit("/", 1)[-1] for n in names[1:])


def service_log():
    return machine.succeed("journalctl --no-pager _SYSTEMD_USER_UNIT=spectra-nextcloud.service | tail -n 60")


def status():
    return json.loads(user(f"{NC} status --json"))


def call(msg):
    return json.loads(user(f"nc-client call {shlex.quote(json.dumps(msg))}"))


def folder(name, s=None):
    s = s or status()
    return next(f for f in s["folders"] if f["name"] == name)


def until(what, ok, timeout=120):
    end = time.time() + timeout
    while True:
        s = status()
        if ok(s):
            return s
        if time.time() > end:
            print(json.dumps(s, indent=1))
            print(service_log())
            raise Exception(f"timed out waiting for: {what}")
        time.sleep(1)


def idle(s):
    return all(f["state"] == "idle" and f.get("last_sync") for f in s["folders"])


def file_until(path, want, timeout=120):
    machine.wait_until_succeeds(f"test \"$(cat {shlex.quote(path)} 2>/dev/null)\" = {shlex.quote(want)}", timeout=timeout)


def server_until(path, want, timeout=120):
    end = time.time() + timeout
    while True:
        rc, out = dav("GET", path, check=False)
        if rc == 0 and out == want:
            return
        if time.time() > end:
            print(service_log())
            raise Exception(f"server {path}: {out!r}, want {want!r}")
        time.sleep(1)


def run_log(slug):
    return user(f"cat {HOME}/.local/state/spectra/nextcloud/logs/{slug}.log", check=False)[1]


def occ(args):
    return machine.succeed("nextcloud-occ " + args)


def add_user(name):
    machine.succeed(f"NC_PASS={shlex.quote(PASS)} nextcloud-occ user:add {name} --password-from-env")


def app_password(name="alice"):
    out = machine.succeed(f"NC_PASS={shlex.quote(PASS)} nextcloud-occ user:auth-tokens:add --password-from-env --name vm-test {name}")
    pw = out.strip().splitlines()[-1].strip()
    assert len(pw) > 20, out
    return pw


def boot():
    machine.wait_for_unit("multi-user.target")
    machine.wait_until_succeeds(f"curl -sf {BASE}/status.php")
    add_user("alice")
    machine.wait_for_unit("user@1000.service")
    user("mkdir -p ~/.config/spectra")
    user("systemd-run --user --unit=fake-notifyd fake-notifyd /tmp/notified")
    machine.wait_until_succeeds("runuser -u alice -- env DBUS_SESSION_BUS_ADDRESS=unix:path=/run/user/1000/bus "
                                "busctl --user status org.freedesktop.Notifications")


def config(text):
    text = "\n".join(line.strip() for line in text.splitlines()) + "\n"
    user(f"printf %s {shlex.quote(text)} > ~/.config/spectra/nextcloud.toml")


def start_service():
    user(f"systemd-run --user --unit=spectra-nextcloud --setenv=SPECTRA_QS={OPENED} "
         f"--setenv=SPECTRA_NEXTCLOUD_OPEN={OPENED} {NC} serve")
    machine.wait_until_succeeds("test -S /run/user/1000/spectra-nextcloud.sock")


def notifications():
    rc, out = machine.execute("cat /tmp/notified")
    return out.strip().splitlines() if rc == 0 else []


def nothing_opened():
    machine.fail("test -e /tmp/opened")
    machine.fail("pgrep -u alice -f 'xdg-open|/bin/qs'")

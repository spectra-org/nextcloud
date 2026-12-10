# The account and the calls behind Files' Nextcloud menu against a real
# Nextcloud over HTTPS (its own CA, trusted by the system), in one NixOS VM:
# Login Flow v2 through the server's pages into a real keyring, sync and
# notify_push over TLS, share link and options, the internal link,
# versions, activity, folders added here, the WebDAV address, and "sign
# out everywhere".
{
    pkgs,
    spectra-nextcloud,
}: let
    pass = "Vm-ocs-Pass-5127!";
    opened = pkgs.writeShellScript "opened" ''
        echo "$0 $*" >> /tmp/opened
    '';
in
    pkgs.testers.runNixOSTest {
        name = "spectra-nextcloud-ocs";
        nodes.machine = import ./server.nix {
            inherit pkgs spectra-nextcloud;
            https = true;
            extraPackages = [pkgs.gnome-keyring pkgs.libsecret];
        };

        testScript =
            ''
                PASS = "${pass}"
                NC = "${spectra-nextcloud}/bin/spectra-nextcloud"
                BASE = "https://nextcloud"
                OPENED = "${opened}"
            ''
            + builtins.readFile ./common.py
            + ''
                boot()
                add_user("bob")
                # Nextcloud's own HTTP client (notify_push's self-test) trusts only
                # its bundle and what an admin imported.
                occ("security:certificates:import /etc/vm-ca.crt")
                machine.succeed("systemctl restart nextcloud-notify_push_setup")
                machine.wait_until_succeeds("nextcloud-occ notify_push:self-test", timeout=60)

                # A real keyring (unlocked, as after a login).
                user("systemd-run --user --unit=keyring sh -c "
                     "'printf vm-keyring | gnome-keyring-daemon --unlock --foreground --components=secrets'")
                machine.wait_until_succeeds("runuser -u alice -- env DBUS_SESSION_BUS_ADDRESS=unix:path=/run/user/1000/bus "
                                            "busctl --user status org.freedesktop.secrets")
                user("printf x | timeout 20 secret-tool store --label=probe service vm-probe account probe")
                assert user("timeout 20 secret-tool lookup service vm-probe account probe") == "x"

                for d in ["/Documents", "/Projects"]:
                    dav("MKCOL", d)
                dav("PUT", "/Documents/report.txt", "one")
                dav("PUT", "/Projects/plan.txt", "plan")

                config("""enable = true
                [sync]
                poll_secs = 30
                debounce_secs = 1
                [[sync.folders]]
                local = "~/Documents"
                remote = "/Documents"
                """)
                start_service()

                def keyring_pw():
                    rc, out = user("timeout 20 secret-tool lookup service spectra account spectra/nextcloud", check=False)
                    return out.strip() if rc == 0 else ""

                def tokens():
                    return json.loads(occ("user:auth-tokens:list alice --output=json"))

                REPORT = f"{HOME}/Documents/report.txt"

                with subtest("no account: signin, one notification, nothing opened"):
                    s = until("signin", lambda s: s["state"] == "signin")
                    time.sleep(2)
                    assert len(notifications()) == 1, notifications()
                    nothing_opened()

                with subtest("Login Flow v2 through the server's pages, into the keyring"):
                    r = call({"type": "account_add", "form": {"url": BASE, "share": True}})
                    assert r == {"type": "done", "seq": 7}, r
                    s = until("the login page", lambda s: (s.get("signin") or {}).get("url"))
                    print(json.dumps(s["signin"]))
                    page = user(f"nc-client browser {shlex.quote(s['signin']['url'])} alice {shlex.quote(PASS)}")
                    print("browser:", page)
                    s = until("signed in", lambda s: (s.get("account") or {}).get("login") == "ok", timeout=90)
                    print(json.dumps(s["account"], indent=1))
                    kpw = keyring_pw()
                    assert len(kpw) > 20, "no app password in the keyring"
                    print("tokens:", [(t.get("name"), t.get("type")) for t in tokens()])
                    assert s["account"]["shared"] and s["account"]["user"] == "alice", s["account"]
                    shared_file = user("cat ~/.local/state/spectra/accounts.json")
                    assert "https://nextcloud" in shared_file and kpw not in shared_file, shared_file
                    nothing_opened()

                with subtest("sync and notify_push over TLS with the system's CA"):
                    s = until("synced", idle)
                    assert user(f"cat {REPORT}") == "one"
                    assert s["account"]["push"], s["account"]
                    time.sleep(6)
                    t0 = time.time()
                    dav("PUT", "/Documents/pushed.txt", "pushed")
                    file_until(f"{HOME}/Documents/pushed.txt", "pushed", timeout=60)
                    took = time.time() - t0
                    print(f"pushed over wss in {took:.1f} s")
                    assert took < 20, took
                    until("idle", idle)

                def fileid(path):
                    body = machine.succeed(
                        f"curl -sS -f -u alice:{shlex.quote(PASS)} -X PROPFIND -H 'Depth: 0' "
                        "--data '<d:propfind xmlns:d=\"DAV:\" xmlns:oc=\"http://owncloud.org/ns\"><d:prop><oc:fileid/></d:prop></d:propfind>' "
                        + shlex.quote(dav_url(path)))
                    m = re.search(r"<oc:fileid>(\d+)</oc:fileid>", body)
                    assert m, body
                    return m.group(1)

                with subtest("internal link"):
                    r = call({"type": "internal_link", "path": REPORT})
                    fid = fileid("/Documents/report.txt")
                    assert r["type"] == "link" and r["url"] == f"{BASE}/f/{fid}", (r, fid)
                    landed = json.loads(user(f"nc-client open {shlex.quote(r['url'])} alice {shlex.quote(PASS)}"))["url"]
                    print("the internal link lands on", landed)
                    assert fid in landed and "/apps/files" in landed, landed

                with subtest("share link: made once, then the same"):
                    a = call({"type": "share_link", "path": REPORT})
                    b = call({"type": "share_link", "remote": "/Documents/report.txt"})
                    assert a["type"] == "link" and a["url"] == b["url"], (a, b)
                    got = machine.succeed(f"curl -sS -f -L {shlex.quote(a['url'] + '/download')}")
                    assert got == "one", got[:500]

                with subtest("share options: list, a link with password and expiry, update, bob, remove"):
                    target = {"path": REPORT}
                    r = call({"type": "share_options", **target})
                    assert r["type"] == "shares" and [s["kind"] for s in r["shares"]] == ["link"], r
                    first = r["shares"][0]["id"]
                    week = machine.succeed("date -d +7days +%F").strip()
                    fortnight = machine.succeed("date -d +14days +%F").strip()
                    r = call({"type": "share_options", **target,
                              "action": {"do": "create_link", "password": "Share-Pass-77!x", "expires": week}})
                    new = [s for s in r["shares"] if s["id"] != first]
                    assert len(new) == 1 and new[0]["password"] and new[0]["expires"] == week, r
                    token = new[0]["url"].rstrip("/").rsplit("/", 1)[-1]
                    public = f"{BASE}/public.php/dav/files/{token}/"
                    machine.fail(f"curl -sS -f -X PROPFIND {public}")
                    machine.succeed(f"curl -sS -f -X PROPFIND -u {token}:Share-Pass-77!x {public}")
                    r = call({"type": "share_options", **target,
                              "action": {"do": "update", "id": new[0]["id"], "expires": fortnight}})
                    got = next(s for s in r["shares"] if s["id"] == new[0]["id"])
                    assert got["expires"] == fortnight, got
                    r = call({"type": "share_options", **target, "action": {"do": "add_user", "user": "bob"}})
                    bobs = [s for s in r["shares"] if s["kind"] == "user"]
                    assert len(bobs) == 1 and bobs[0]["with"] == "bob" and not bobs[0]["permissions"] & 2, r
                    seen = machine.succeed(f"curl -sS -f -u bob:{shlex.quote(PASS)} -H 'OCS-APIRequest: true' "
                                           f"'{BASE}/ocs/v2.php/apps/files_sharing/api/v1/shares?shared_with_me=true&format=json'")
                    assert "report.txt" in seen, seen
                    for s in r["shares"]:
                        r = call({"type": "share_options", **target, "action": {"do": "remove", "id": s["id"]}})
                    assert r["type"] == "shares" and r["shares"] == [], r

                with subtest("versions: list, open a copy, restore"):
                    user(f"printf second > {REPORT}")
                    server_until("/Documents/report.txt", "second")
                    until("idle", idle)
                    time.sleep(2)
                    user(f"printf 'third one' > {REPORT}")
                    server_until("/Documents/report.txt", "third one")
                    until("idle", idle)
                    r = call({"type": "versions", "path": REPORT})
                    print(json.dumps(r, indent=1))
                    old = [v for v in r["versions"] if not v["current"]]
                    assert {v["size"] for v in old} >= {3, 6}, r
                    assert [v["size"] for v in r["versions"] if v["current"]] == [9], r
                    first = next(v for v in old if v["size"] == 3)
                    f = call({"type": "versions", "path": REPORT, "action": {"do": "open", "id": first["id"]}})
                    assert f["type"] == "file" and user(f"cat {shlex.quote(f['path'])}") == "one", f
                    r = call({"type": "versions", "path": REPORT, "action": {"do": "restore", "id": first["id"]}})
                    assert r == {"type": "done", "seq": 7}, r
                    server_until("/Documents/report.txt", "one")
                    file_until(REPORT, "one", timeout=60)
                    until("idle", idle)

                with subtest("activity: there with the app, unavailable without"):
                    r = call({"type": "activity", "path": REPORT})
                    print(json.dumps(r, indent=1)[:2000])
                    assert r["type"] == "activity" and r["available"] and r["items"], r
                    occ("app:disable activity")
                    # PHP keeps the app list in APCu until it restarts.
                    machine.succeed("systemctl restart phpfpm-nextcloud")
                    machine.wait_until_succeeds(f"curl -sf {BASE}/status.php")
                    print("the server without the app:", machine.succeed(
                        f"curl -sS -o /dev/null -w '%{{http_code}}' -u alice:{shlex.quote(PASS)} -H 'OCS-APIRequest: true' "
                        f"'{BASE}/ocs/v2.php/apps/activity/api/v2/activity/filter?format=json&object_type=files&object_id=1'"))
                    r = call({"type": "activity", "path": REPORT})
                    assert r["type"] == "activity" and not r["available"] and r["items"] == [], r
                    until("Activity hidden", lambda s: not s["account"]["activity"], timeout=30)

                with subtest("a folder added here, and removed"):
                    r = call({"type": "add_folder", "remote": "/Projects"})
                    assert r == {"type": "done", "seq": 7}, r
                    s = until("Projects synced", lambda s: any(f["name"] == "Projects" for f in s["folders"]) and idle(s))
                    p = folder("Projects", s)
                    assert p["source"] == "app" and p["local"].endswith("Nextcloud/Projects"), p
                    assert user("cat ~/Nextcloud/Projects/plan.txt") == "plan"
                    r = call({"type": "remove_folder", "folder": p["id"]})
                    assert r == {"type": "done", "seq": 7}, r
                    until("Projects gone", lambda s: not any(f["name"] == "Projects" for f in s["folders"]))
                    assert user("cat ~/Nextcloud/Projects/plan.txt") == "plan", "the files stay"
                    r = call({"type": "remove_folder", "folder": f"{HOME}/Documents"})
                    print("removing a config pair:", r)
                    assert r["type"] == "done" and r.get("error"), r

                with subtest("the WebDAV address for Places"):
                    r = call({"type": "browse_url"})
                    assert r == {"type": "link", "seq": 7, "url": "davs://alice@nextcloud/remote.php/dav/files/alice/"}, r
                    machine.succeed(f"curl -sS -f -X PROPFIND -u alice:{shlex.quote(keyring_pw())} https://nextcloud/remote.php/dav/files/alice/")

                with subtest("sign out everywhere"):
                    kpw = keyring_pw()
                    before = len(notifications())
                    r = call({"type": "account_logout"})
                    assert r == {"type": "done", "seq": 7}, r
                    assert keyring_pw() == "", "the app password is still in the keyring"
                    rc, _ = machine.execute(f"curl -sS -f -X PROPFIND -u alice:{shlex.quote(kpw)} https://nextcloud/remote.php/dav/files/alice/")
                    assert rc != 0, "the app password still works on the server"
                    print("tokens after:", [(t.get("name"), t.get("type")) for t in tokens()])
                    s = until("signin", lambda s: s["state"] == "signin")
                    assert "https://nextcloud" not in user("cat ~/.local/state/spectra/accounts.json"), "the account stayed"
                    time.sleep(3)
                    assert len(notifications()) == before, notifications()
                    nothing_opened()

                print(service_log())
                print(f"the check took {time.time() - t_start:.0f} s")
            '';
    }

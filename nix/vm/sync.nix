# The service against a real Nextcloud (with notify_push) and the real
# nextcloudcmd, in one NixOS VM: first sync, both directions, push and the
# poll, real conflicts and their three resolutions, selective sync, a name
# the server refuses, offline, and a revoked app password.
{
    pkgs,
    spectra-nextcloud,
}: let
    inherit (pkgs) lib;
    # Nextcloud's password policy refuses simple ones.
    pass = "Vm-sync-Pass-8231!";
    client = pkgs.writeScriptBin "nc-client" ''
        #!${pkgs.python3}/bin/python3
        ${builtins.readFile ./nc-client.py}
    '';
    notifyd = pkgs.writeScriptBin "fake-notifyd" ''
        #!${pkgs.python3.withPackages (ps: [ps.dbus-next])}/bin/python3
        ${builtins.readFile ./fake-notifyd.py}
    '';
    # Stands in for qs and the window: anything that opens leaves a mark.
    opened = pkgs.writeShellScript "opened" ''
        echo "$0 $*" >> /tmp/opened
    '';
in
    pkgs.testers.runNixOSTest {
        name = "spectra-nextcloud-sync";
        nodes.machine = {config, ...}: {
            virtualisation = {
                memorySize = 3072;
                cores = 2;
                diskSize = 4096;
            };
            users.users.alice = {
                isNormalUser = true;
                uid = 1000;
                linger = true;
            };
            services.nextcloud = {
                enable = true;
                package = pkgs.nextcloud35;
                hostName = "nextcloud";
                https = false;
                config.dbtype = "pgsql";
                database.createLocally = true;
                configureRedis = true;
                # notify_push needs Postgres or MariaDB and Redis.
                notify_push = {
                    enable = true;
                    bendDomainToLocalhost = true;
                    logLevel = "debug";
                };
                # No sample files for new users.
                settings.skeletondirectory = "";
            };
            environment.systemPackages = [spectra-nextcloud pkgs.nextcloud-client client notifyd pkgs.curl];
        };

        testScript = ''
            import json, re, shlex, time
            from urllib.parse import quote, unquote

            PASS = "${pass}"
            NC = "${spectra-nextcloud}/bin/spectra-nextcloud"
            DAV = "http://nextcloud/remote.php/dav/files/alice"
            HOME = "/home/alice"
            t_start = time.time()

            def user(cmd, check=True):
                c = ("runuser -u alice -- env HOME=/home/alice XDG_RUNTIME_DIR=/run/user/1000 "
                     "DBUS_SESSION_BUS_ADDRESS=unix:path=/run/user/1000/bus sh -c " + shlex.quote(cmd))
                return machine.succeed(c) if check else machine.execute(c)

            def dav(method, path, data=None, check=True):
                c = f"curl -sS -f -u alice:{shlex.quote(PASS)} -X {method} {shlex.quote(DAV + quote(path))}"
                if data is not None:
                    c = f"printf %s {shlex.quote(data)} | " + c + " --data-binary @-"
                return machine.succeed(c) if check else machine.execute(c)

            def server_files(path):
                body = machine.succeed(f"curl -sS -f -u alice:{shlex.quote(PASS)} -X PROPFIND -H 'Depth: 1' {DAV}{path}")
                names = re.findall(r"<d:href>([^<]*)</d:href>", body)

                return sorted(unquote(n).rstrip("/").rsplit("/", 1)[-1] for n in names[1:])

            def status():
                return json.loads(user(f"{NC} status --json"))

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

            def service_log():
                return machine.succeed("journalctl --no-pager _SYSTEMD_USER_UNIT=spectra-nextcloud.service | tail -n 60")

            def run_log(slug):
                return user(f"cat {HOME}/.local/state/spectra/nextcloud/logs/{slug}.log", check=False)[1]

            def vm_now():
                return int(machine.succeed("date +%s"))

            machine.wait_for_unit("multi-user.target")
            machine.wait_for_unit("nextcloud-notify_push.service")
            machine.wait_until_succeeds("curl -sf http://nextcloud/status.php")
            machine.succeed(f"NC_PASS={shlex.quote(PASS)} nextcloud-occ user:add alice --password-from-env")
            out = machine.succeed(f"NC_PASS={shlex.quote(PASS)} nextcloud-occ user:auth-tokens:add --password-from-env --name vm-test alice")
            app_password = out.strip().splitlines()[-1].strip()
            assert len(app_password) > 20, out

            # The server's side before the first sync.
            for d in ["/Documents", "/Photos", "/Photos/Raw", "/Photos/Raw/2026", "/Scratch"]:
                dav("MKCOL", d)
            dav("PUT", "/Documents/existing.txt", "from the server")
            dav("PUT", "/Photos/a.jpg", "jpeg")
            dav("PUT", "/Photos/Raw/raw1.dng", "raw")
            dav("PUT", "/Photos/Raw/2026/raw2.dng", "raw2")

            machine.wait_for_unit("user@1000.service")
            user(f"mkdir -p ~/.config/spectra && printf %s {shlex.quote(app_password)} > ~/.config/spectra/nc-pass")
            CONFIG = """enable = true
            [account]
            server = "http://nextcloud"
            user = "alice"
            password_file = "/home/alice/.config/spectra/nc-pass"
            [sync]
            poll_secs = 30
            debounce_secs = 1
            [[sync.folders]]
            local = "~/Documents"
            remote = "/Documents"
            [[sync.folders]]
            local = "~/Photos"
            remote = "/Photos"
            %s
            """
            def config(skip):
                text = "\n".join(l.strip() for l in (CONFIG % skip).splitlines()) + "\n"
                user(f"printf %s {shlex.quote(text)} > ~/.config/spectra/nextcloud.toml")
            config('skip = ["/Photos/Raw"]')

            user("systemd-run --user --unit=fake-notifyd fake-notifyd /tmp/notified")
            machine.wait_until_succeeds("runuser -u alice -- env DBUS_SESSION_BUS_ADDRESS=unix:path=/run/user/1000/bus "
                                        "busctl --user status org.freedesktop.Notifications")
            user(f"systemd-run --user --unit=spectra-nextcloud --setenv=SPECTRA_QS=${opened} "
                 f"--setenv=SPECTRA_NEXTCLOUD_OPEN=${opened} {NC} serve")
            machine.wait_until_succeeds("test -S /run/user/1000/spectra-nextcloud.sock")

            with subtest("the first sync downloads, skips the skipped folder"):
                s = until("both folders synced", idle)
                print(json.dumps(s, indent=1))
                assert user("cat ~/Documents/existing.txt") == "from the server"
                assert user("cat ~/Photos/a.jpg") == "jpeg"
                user("test ! -e ~/Photos/Raw")
                assert s["account"]["user"] == "alice", s["account"]

            with subtest("a local new file uploads"):
                user("printf 'from here' > ~/Documents/local.txt")
                server_until("/Documents/local.txt", "from here")
                until("idle after the upload", idle)

            with subtest("a server change arrives by notify_push"):
                s = status()
                print("push:", s["account"].get("push"))
                time.sleep(6)  # past the quiet time after our own run
                t0 = time.time()
                dav("PUT", "/Documents/server2.txt", "pushed")
                file_until(f"{HOME}/Documents/server2.txt", "pushed", timeout=120)
                took = time.time() - t0
                print(f"server change arrived after {took:.1f} s")
                assert s["account"].get("push"), "the service does not listen to notify_push"
                assert took < 20, f"{took:.1f} s: by the poll, not by notify_push"
                until("idle", idle)

            with subtest("the run log reaches the service (progress, per-file errors)"):
                l = run_log("home_alice_Documents")
                print(l[-2000:])
                assert re.search(r'Completed propagation of "server2\.txt" .* with status OCC::SyncFileItem::Success', l), "no propagation lines in the run log"

            with subtest("the journal: the GUI client's name, reused"):
                import hashlib
                for name, remote in (("Documents", "/Documents"), ("Photos", "/Photos")):
                    want = ".sync_" + hashlib.md5(f"alice@http://nextcloud:{remote}".encode()).hexdigest()[:12] + ".db"
                    got = user(f"cd ~/{name} && ls -a | grep '^\\.sync_.*\\.db$'").split()
                    assert got == [want], (name, got, want)
                # A folder another engine (the GUI client's libsync, here nextcloudcmd
                # with its own confdir) synced: the service takes over its journal.
                dav("MKCOL", "/Old")
                dav("PUT", "/Old/kept.txt", "kept")
                user("mkdir ~/Old && NC_USER=alice NC_PASSWORD=$(cat ~/.config/spectra/nc-pass) QT_QPA_PLATFORM=offscreen "
                     "nextcloudcmd --non-interactive --confdir /tmp/gui --path /Old ~/Old http://nextcloud > /tmp/gui.log 2>&1")
                inode = user("stat -c %i ~/Old/kept.txt")
                user(f"{NC} add /Old ~/Old")
                until("Old synced", lambda s: any(f["name"] == "Old" and f["state"] == "idle" and f.get("last_sync") for f in s["folders"]) and idle(s))
                l = run_log("home_alice_Old")
                assert "Sync with existing sync journal" in l, l[-3000:]
                assert user("ls -a ~/Old | grep -c '^\\.sync_'").strip() == "1"
                assert user("stat -c %i ~/Old/kept.txt") == inode, "re-downloaded"
                assert 'propagation of "kept.txt"' not in l, "re-downloaded"

            with subtest("nextcloudcmd itself: a conflict's name and exit code"):
                user("mkdir -p ~/scratch && printf base > ~/scratch/s.txt")
                cmd = ("NC_USER=alice NC_PASSWORD=$(cat ~/.config/spectra/nc-pass) QT_QPA_PLATFORM=offscreen "
                       "nextcloudcmd --non-interactive --confdir /tmp/cc --path /Scratch ~/scratch http://nextcloud")
                rc, out = user(cmd + " > /tmp/scratch1.log 2>&1", check=False)
                assert rc == 0, user("cat /tmp/scratch1.log")
                user("sleep 1; printf mine > ~/scratch/s.txt")
                dav("PUT", "/Scratch/s.txt", "theirs")
                rc, _ = user(cmd + " > /tmp/scratch2.log 2>&1", check=False)
                print(f"nextcloudcmd exit code with a conflict: {rc}")
                print(user("ls -la ~/scratch"))
                print(user("grep -i -E 'conflict|Completed propagation' /tmp/scratch2.log | head -40", check=False)[1])
                print("server /Scratch:", server_files("/Scratch"))
                print("journal:", user("ls -a ~/scratch | grep sync_ || true"))

            with subtest("a real conflict, kept three ways"):
                # The base: written here, uploaded.
                for n in (1, 2, 3):
                    user(f"printf 'base {n}' > ~/Documents/c{n}.txt")
                for n in (1, 2, 3):
                    server_until(f"/Documents/c{n}.txt", f"base {n}")
                until("base synced", idle)
                # Both sides change while the pair is paused (sizes differ: equal
                # size and time count as the same file to the client).
                user(f"{NC} pause ~/Documents")
                until("Documents paused", lambda s: folder("Documents", s)["state"] == "paused")
                for n in (1, 2, 3):
                    user(f"printf 'mine {n} changed here' > ~/Documents/c{n}.txt")
                    dav("PUT", f"/Documents/c{n}.txt", f"theirs {n}")
                user(f"{NC} resume ~/Documents")
                s = until("Documents in conflict", lambda s: folder("Documents", s)["state"] in ("conflict", "error"), timeout=120)
                f = folder("Documents", s)
                print(json.dumps(f, indent=1))
                print(run_log("home_alice_Documents")[-3000:])
                print(user("ls -la ~/Documents"))
                print("server /Documents:", server_files("/Documents"))
                assert f["state"] == "conflict", f
                assert len(f["conflicts"]) == 3, f["conflicts"]
                names = {c.split(" (conflicted copy ")[0]: c for c in f["conflicts"]}
                assert set(names) == {"c1", "c2", "c3"}, f["conflicts"]
                for c in f["conflicts"]:
                    assert re.fullmatch(r"c\d \(conflicted copy \d{4}-\d\d-\d\d \d{6}\)\.txt", c), c
                assert not any("conflicted copy" in n for n in server_files("/Documents")), "a conflict copy was uploaded"

                user(f"nc-client resolve {shlex.quote(HOME + '/Documents/' + names['c1'])} mine")
                user(f"nc-client resolve {HOME}/Documents/c2.txt theirs")
                user(f"nc-client resolve {shlex.quote(HOME + '/Documents/' + names['c3'])} both")
                server_until("/Documents/c1.txt", "mine 1 changed here")
                both = re.sub(r"\(conflicted copy (\d{4}-\d\d-\d\d) \d{6}\)", r"(alice, \1)", names["c3"])
                server_until(f"/Documents/{both}", "mine 3 changed here")
                s = until("idle after resolving", idle)
                print(user("ls -la ~/Documents"))
                print("server /Documents:", server_files("/Documents"))
                assert user("cat ~/Documents/c1.txt") == "mine 1 changed here"
                assert user("cat ~/Documents/c2.txt") == "theirs 2"
                assert dav("GET", "/Documents/c2.txt") == "theirs 2"
                assert user("cat ~/Documents/c3.txt") == "theirs 3"
                assert dav("GET", "/Documents/c3.txt") == "theirs 3"
                assert user(f"cat {shlex.quote(HOME + '/Documents/' + both)}") == "mine 3 changed here"
                user("test $(ls ~/Documents | grep -c 'conflicted copy') -eq 0")
                assert not any("conflicted copy" in n for n in server_files("/Documents"))
                # Theirs and mine put the other side in the trash.
                print(user("ls -la ~/.local/share/Trash/files", check=False)[1])

            with subtest("selective sync: un-skipping a folder downloads it"):
                print("unsynced list:", user("cat ~/.local/state/spectra/nextcloud/runs/home_alice_Photos/unsynced.lst", check=False)[1])
                config("")
                file_until(f"{HOME}/Photos/Raw/raw1.dng", "raw", timeout=120)
                file_until(f"{HOME}/Photos/Raw/2026/raw2.dng", "raw2", timeout=60)
                until("idle", idle)

            with subtest("a name the server refuses is a per-file error"):
                user("printf x > ~/Documents/'bad\\name.txt'")
                s = until("the run named the file", lambda s: folder("Documents", s).get("errors") or folder("Documents", s)["state"] == "error", timeout=90)
                f = folder("Documents", s)
                print(json.dumps(f, indent=1))
                print(run_log("home_alice_Documents")[-3000:])
                assert "bad\\name.txt" in f.get("errors", []), f
                user("rm ~/Documents/'bad\\name.txt'")
                until("idle again", idle)

            with subtest("without notify_push the poll brings a server change"):
                machine.succeed("systemctl stop nextcloud-notify_push")
                time.sleep(6)
                t0 = time.time()
                dav("PUT", "/Documents/polled.txt", "polled")
                file_until(f"{HOME}/Documents/polled.txt", "polled", timeout=90)
                print(f"by the poll after {time.time() - t0:.1f} s")
                until("idle", idle)

            with subtest("an unreachable server is error offline"):
                machine.succeed("systemctl stop nginx")
                user(f"{NC} sync")
                s = until("offline", lambda s: all(f["state"] == "error" for f in s["folders"]), timeout=90)
                print(json.dumps(s["folders"], indent=1))
                assert all(f.get("error") == "offline" for f in s["folders"]), s["folders"]
                machine.succeed("systemctl start nginx")
                user(f"{NC} sync")
                until("back", idle)

            with subtest("PHP down behind nginx (502)"):
                machine.succeed("systemctl stop phpfpm-nextcloud")
                user(f"{NC} sync")
                s = until("an error", lambda s: all(f["state"] == "error" for f in s["folders"]), timeout=90)
                print("502:", [(f["name"], f.get("error")) for f in s["folders"]])
                assert all(f.get("error") == "offline" for f in s["folders"]), s["folders"]
                machine.succeed("systemctl start phpfpm-nextcloud")
                machine.wait_until_succeeds("curl -sf http://nextcloud/status.php")
                user(f"{NC} sync")
                until("back", idle)

            with subtest("a revoked app password is signin, and nothing opens"):
                machine.succeed("nextcloud-occ user:auth-tokens:delete alice --last-used-before 2037-01-01")
                user(f"{NC} sync")
                s = until("signin", lambda s: s["state"] == "signin", timeout=90)
                print(json.dumps(s, indent=1))
                assert all(f["state"] == "signin" for f in s["folders"]), s["folders"]
                user(f"{NC} sync")
                time.sleep(5)
                s = status()
                assert s["state"] == "signin", s
                notes = machine.succeed("cat /tmp/notified").strip().splitlines()
                print(notes)
                assert len(notes) == 1, notes
                machine.fail("test -e /tmp/opened")
                machine.fail("pgrep -u alice -f 'xdg-open|/bin/qs'")

            print(service_log())
            print(f"the check took {time.time() - t_start:.0f} s")
        '';
    }

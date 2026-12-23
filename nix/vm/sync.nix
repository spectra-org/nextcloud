# The service against a real Nextcloud (with notify_push) and the real
# nextcloudcmd, in one NixOS VM: first sync, both directions, push and the
# poll, real conflicts and their three resolutions, selective sync, the
# journal, a name the server refuses, a big file (chunked), names that
# differ in case, progress during a long run, offline, and a revoked app
# password; one file the server can't deliver (named, skipped after two
# runs, un-skipped once repaired), the journal held by another program,
# and a folder skipped from the app (its copy in the trash, the server
# keeps it, later runs leave it out; un-skipped, it comes back).
{
    pkgs,
    spectra-nextcloud,
}: let
    # Nextcloud's password policy refuses simple ones.
    pass = "Vm-sync-Pass-8231!";
    # Stands in for qs and the window: anything that opens leaves a mark.
    opened = pkgs.writeShellScript "opened" ''
        echo "$0 $*" >> /tmp/opened
    '';
in
    pkgs.testers.runNixOSTest {
        name = "spectra-nextcloud-sync";
        nodes.machine = import ./server.nix {inherit pkgs spectra-nextcloud;};

        testScript =
            ''
                PASS = "${pass}"
                NC = "${spectra-nextcloud}/bin/spectra-nextcloud"
                BASE = "http://nextcloud"
                OPENED = "${opened}"
                SQLITE = "${pkgs.sqlite}/bin/sqlite3"
            ''
            + builtins.readFile ./common.py
            + ''
                boot()
                machine.wait_for_unit("nextcloud-notify_push.service")
                app_pw = app_password()

                # The server's side before the first sync.
                for d in ["/Documents", "/Photos", "/Photos/Raw", "/Photos/Raw/2026", "/Scratch"]:
                    dav("MKCOL", d)
                dav("PUT", "/Documents/existing.txt", "from the server")
                dav("PUT", "/Photos/a.jpg", "jpeg")
                dav("PUT", "/Photos/Raw/raw1.dng", "raw")
                dav("PUT", "/Photos/Raw/2026/raw2.dng", "raw2")

                user(f"printf %s {shlex.quote(app_pw)} > ~/.config/spectra/nc-pass")
                CONFIG = """enable = true
                [account]
                server = "http://nextcloud"
                user = "alice"
                password_file = "/home/alice/.config/spectra/nc-pass"
                [sync]
                poll_secs = 30
                debounce_secs = 1
                exclude = ["*.tmp", "Build/", "/cache/*.bin"]
                [[sync.folders]]
                local = "~/Documents"
                remote = "/Documents"
                [[sync.folders]]
                local = "~/Photos"
                remote = "/Photos"
                %s
                """
                def skip(line):
                    config(CONFIG % line)
                skip('skip = ["/Photos/Raw"]')
                start_service()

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

                with subtest("[sync] exclude keeps names, folders and rooted paths out, both ways"):
                    # *.tmp anywhere, any folder named Build, cache/*.bin at the root.
                    dav("MKCOL", "/Documents/Build")
                    dav("PUT", "/Documents/Build/out.o", "server build")
                    dav("PUT", "/Documents/srv.tmp", "server tmp")
                    dav("MKCOL", "/Documents/cache")
                    dav("PUT", "/Documents/cache/a.bin", "server bin")
                    dav("PUT", "/Documents/cache/keep.txt", "server keep")
                    dav("PUT", "/Documents/srv-ok.txt", "server ok")
                    user("mkdir -p ~/Documents/sub/Build ~/Documents/cache && printf x > ~/Documents/loc.tmp "
                         "&& printf x > ~/Documents/sub/Build/obj && printf keep > ~/Documents/sub/keep.txt && printf x > ~/Documents/cache/b.bin "
                         "&& printf 'local ok' > ~/Documents/loc-ok.txt")
                    file_until(f"{HOME}/Documents/srv-ok.txt", "server ok")
                    file_until(f"{HOME}/Documents/cache/keep.txt", "server keep")
                    server_until("/Documents/loc-ok.txt", "local ok")
                    s = until("idle with the excludes", idle)
                    print(json.dumps(folder("Documents", s), indent=1))
                    print("args:", user("cat ~/.local/state/spectra/nextcloud/exclude.lst"))
                    for p in ("srv.tmp", "Build/out.o", "cache/a.bin"):
                        user(f"test ! -e ~/Documents/{p}")
                    docs = server_files("/Documents")
                    print("server /Documents:", docs)
                    assert "loc.tmp" not in docs, docs
                    assert "Build" not in server_files("/Documents/sub"), server_files("/Documents/sub")
                    assert server_files("/Documents/cache") == ["a.bin", "keep.txt"], server_files("/Documents/cache")
                    f = folder("Documents", s)
                    assert not f.get("errors") and f["state"] == "idle", f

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

                    for path, keep in ((names["c1"], "mine"), ("c2.txt", "theirs"), (names["c3"], "both")):
                        r = call({"type": "resolve_conflict", "path": f"{HOME}/Documents/{path}", "keep": keep})
                        assert r == {"type": "done", "seq": 7}, r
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
                    skip("")
                    file_until(f"{HOME}/Photos/Raw/raw1.dng", "raw", timeout=120)
                    file_until(f"{HOME}/Photos/Raw/2026/raw2.dng", "raw2", timeout=60)
                    until("idle", idle)

                with subtest("a folder skipped from the app: its copy in the trash, the server keeps it; un-skipped, it comes back"):
                    # A file new here, not uploaded yet: it stays, not synced.
                    user(f"{NC} pause ~/Photos")
                    until("Photos paused", lambda s: folder("Photos", s)["state"] == "paused")
                    user("printf 'only here' > ~/Photos/Raw/new-here.txt")
                    p = call({"type": "skip_preview", "seq": 7, "folder": f"{HOME}/Photos", "path": "/Photos/Raw"})
                    assert (p["type"], p["path"], p["files"], p["only_here"]) == ("skip_preview", "Raw", 3, 1), p
                    user(f"{NC} skip ~/Photos Raw")
                    s = status()
                    assert {"path": "Raw", "source": "app"} in folder("Photos", s)["skipped_folders"], folder("Photos", s)
                    before = folder("Photos", s).get("last_sync", 0)
                    user(f"{NC} resume ~/Photos")
                    until("Photos synced with Raw skipped", lambda s: idle(s) and folder("Photos", s).get("last_sync", 0) > before, timeout=120)
                    print(run_log("home_alice_Photos")[-2000:])
                    print(user("find ~/Photos ~/.local/share/Trash | sort"))
                    assert "Raw/" in user("cat ~/.local/state/spectra/nextcloud/runs/home_alice_Photos/unsynced.lst")
                    assert user("cat ~/.local/share/Trash/files/Raw/raw1.dng") == "raw"
                    assert user("cat ~/.local/share/Trash/files/Raw/2026/raw2.dng") == "raw2"
                    user("test ! -e ~/.local/share/Trash/files/Raw/new-here.txt")
                    assert "Path=/home/alice/Photos/Raw\n" in user("cat ~/.local/share/Trash/info/Raw.trashinfo")
                    user("test ! -e ~/Photos/Raw/raw1.dng && test ! -e ~/Photos/Raw/2026")
                    assert user("cat ~/Photos/Raw/new-here.txt") == "only here"
                    assert user("cat ~/Photos/a.jpg") == "jpeg", "nothing else deleted"
                    assert dav("GET", "/Photos/Raw/raw1.dng") == "raw" and dav("GET", "/Photos/Raw/2026/raw2.dng") == "raw2"
                    assert "new-here.txt" not in server_files("/Photos/Raw")
                    state = json.loads(user("cat ~/.local/state/spectra/nextcloud/state.json"))
                    assert not state.get("to_trash"), state
                    # Later runs leave it out.
                    dav("PUT", "/Photos/Raw/later.dng", "later")
                    before = folder("Photos").get("last_sync", 0)
                    user(f"{NC} sync ~/Photos")
                    until("Photos synced again", lambda s: idle(s) and folder("Photos", s).get("last_sync", 0) > before, timeout=120)
                    user("test ! -e ~/Photos/Raw/later.dng")
                    user("test $(ls ~/.local/share/Trash/info | grep -c '^Raw') -eq 1")
                    # Un-skipped: downloaded again, nothing deleted on the server.
                    user(f"{NC} unskip ~/Photos Raw")
                    file_until(f"{HOME}/Photos/Raw/raw1.dng", "raw", timeout=120)
                    file_until(f"{HOME}/Photos/Raw/2026/raw2.dng", "raw2", timeout=60)
                    file_until(f"{HOME}/Photos/Raw/later.dng", "later", timeout=60)
                    server_until("/Photos/Raw/new-here.txt", "only here")
                    until("idle after un-skip", idle)
                    assert dav("GET", "/Photos/Raw/raw1.dng") == "raw"
                    assert not folder("Photos").get("skipped_folders"), folder("Photos")

                with subtest("a name the server refuses is a per-file error"):
                    user("printf x > ~/Documents/'bad\\name.txt'")
                    s = until("the run named the file", lambda s: folder("Documents", s).get("errors") or folder("Documents", s)["state"] == "error", timeout=90)
                    f = folder("Documents", s)
                    print(json.dumps(f, indent=1))
                    print(run_log("home_alice_Documents")[-3000:])
                    assert "bad\\name.txt" in f.get("errors", []), f
                    user("rm ~/Documents/'bad\\name.txt'")
                    until("idle again", idle)

                with subtest("a big file: a chunked upload, and a download"):
                    user("head -c 120M /dev/urandom > ~/Documents/big-up.bin")
                    up = user("sha256sum < ~/Documents/big-up.bin").split()[0]
                    t0 = time.time()
                    machine.wait_until_succeeds(f"curl -sS -f -u alice:{shlex.quote(PASS)} {shlex.quote(dav_url('/Documents/big-up.bin'))} | sha256sum | grep -q {up}", timeout=300)
                    print(f"120 MB up in {time.time() - t0:.1f} s")
                    until("idle after the upload", idle, timeout=120)
                    # Chunked: its parts went to the uploads collection, then a MOVE.
                    chunks = machine.succeed("grep -c 'PUT /remote.php/dav/uploads/alice/' /var/log/nginx/access.log || true").strip()
                    print(f"{chunks} chunk PUTs")
                    assert int(chunks) >= 2, "not a chunked upload"
                    machine.succeed("head -c 120M /dev/urandom > /tmp/big-down.bin")
                    down = machine.succeed("sha256sum < /tmp/big-down.bin").split()[0]
                    machine.succeed(f"curl -sS -f -u alice:{shlex.quote(PASS)} -T /tmp/big-down.bin {shlex.quote(dav_url('/Documents/big-down.bin'))}")
                    t0 = time.time()
                    machine.wait_until_succeeds(f"sha256sum < {HOME}/Documents/big-down.bin | grep -q {down}", timeout=300)
                    print(f"120 MB down in {time.time() - t0:.1f} s")
                    until("idle after the download", idle, timeout=120)
                    user("rm ~/Documents/big-up.bin ~/Documents/big-down.bin")
                    machine.succeed("rm /tmp/big-down.bin")
                    until("idle after removing them", idle)

                with subtest("names that differ only in case (a case-sensitive file system)"):
                    # Right after a run (its notify_push echo time): still by push.
                    t0 = time.time()
                    dav("PUT", "/Documents/Case.txt", "upper")
                    dav("PUT", "/Documents/case.txt", "lower")
                    file_until(f"{HOME}/Documents/Case.txt", "upper")
                    file_until(f"{HOME}/Documents/case.txt", "lower")
                    took = time.time() - t0
                    print(f"a change right after a run arrived after {took:.1f} s")
                    assert took < 20, f"{took:.1f} s: notify_push was dropped, the poll brought it"
                    s = until("idle", idle)
                    f = folder("Documents", s)
                    assert not f.get("conflicts") and not f.get("errors"), f
                    print(user("ls ~/Documents"))

                with subtest("one file the server can't deliver: named, skipped after two runs, the rest syncs"):
                    # What the owner's server had: the file cache lists the file,
                    # its data is gone from storage. This server drops the cache
                    # row on the failed GET (the owner's kept it): broken again
                    # before each run, while the pair is paused.
                    data = "/var/lib/nextcloud/data/alice/files/Documents/Broken"
                    dav("MKCOL", "/Documents/Broken")
                    dav("PUT", "/Documents/Broken/good.txt", "good")
                    def broken_run(what, ok):
                        user(f"{NC} pause ~/Documents")
                        until("Documents paused", lambda s: folder("Documents", s)["state"] == "paused")
                        dav("PUT", "/Documents/Broken/bad.bin", "will be lost")
                        machine.succeed(f"rm {data}/bad.bin")
                        user(f"{NC} resume ~/Documents")
                        return until(what, ok, timeout=120)
                    notes_before = len(notifications())
                    s = broken_run("the first failure", lambda s: folder("Documents", s).get("failures", 0) >= 1)
                    f = folder("Documents", s)
                    print(json.dumps(f, indent=1))
                    print("\n".join(l for l in run_log("home_alice_Documents").splitlines()
                                    if "bad.bin" in l or "HTTP status 5" in l or "FatalError" in l or "took" in l))
                    print("server /Documents/Broken after the failed GET:", server_files("/Documents/Broken"))
                    assert f["error"] == "server_file_broken", f
                    assert f["file"] == "Broken/bad.bin", f
                    assert "bad.bin" in f["reason"] and f["hint"].startswith("occ files:scan alice --path="), f
                    broken_run("skipped after the second run", lambda s: "Broken/bad.bin" in folder("Documents", s).get("skipped", []))
                    s = until("the rest synced", idle, timeout=120)
                    file_until(f"{HOME}/Documents/Broken/good.txt", "good")
                    user("test ! -e ~/Documents/Broken/bad.bin")
                    ex = user("cat ~/.local/state/spectra/nextcloud/runs/home_alice_Documents/unsynced.lst")
                    print("selective sync list:", ex)
                    assert "Broken/bad.bin/" in ex.splitlines(), ex
                    notes = notifications()[notes_before:]
                    print(notes)
                    assert len(notes) == 1 and "Skipping bad.bin" in notes[0], notes
                    # Broken a third time: skipped (by selective sync), the run
                    # never asks for it.
                    before = folder("Documents")["last_sync"]
                    s = broken_run("a run with it skipped", lambda s: folder("Documents", s).get("failures", 0) >= 1 or (folder("Documents", s)["state"] == "idle" and folder("Documents", s).get("last_sync", 0) > before))
                    f = folder("Documents", s)
                    l = run_log("home_alice_Documents")
                    print(json.dumps(f, indent=1))
                    print("\n".join(x for x in l.splitlines() if "bad.bin" in x))
                    assert f["state"] == "idle" and not f.get("failures"), f
                    assert 'propagation of "Broken/bad.bin"' not in l, "the skipped file was tried"
                    assert "bad.bin" in server_files("/Documents/Broken"), "the server lost the row: something fetched it"
                    # Repaired on the server: un-skip brings it.
                    machine.succeed(f"printf repaired > {data}/bad.bin && chown nextcloud:nextcloud {data}/bad.bin")
                    occ("files:scan --path=alice/files/Documents/Broken")
                    user(f"{NC} unskip ~/Documents Broken/bad.bin")
                    file_until(f"{HOME}/Documents/Broken/bad.bin", "repaired", timeout=120)
                    s = until("idle after un-skip", idle)
                    assert not folder("Documents", s).get("skipped"), folder("Documents", s)
                    assert "Broken/bad.bin/" not in user("cat ~/.local/state/spectra/nextcloud/runs/home_alice_Documents/unsynced.lst", check=False)[1]
                    assert len(notifications()) == notes_before + 1, notifications()

                with subtest("the journal held by another program (as the desktop client would)"):
                    # nextcloudcmd 35 waits on the lock (about 100 s), logs
                    # "database is locked", and goes on once it is free: a run that
                    # still fails is other_client (the log's words), one that
                    # finishes is fine.
                    db = user("ls ~/Documents/.sync_*.db").strip()
                    until("idle before holding the journal", idle)
                    before = folder("Documents")["last_sync"]
                    # Hold the lock for real before the run: BEGIN EXCLUSIVE fails while
                    # anything else still has the journal open, and the holder is gone then.
                    probe = shlex.quote(f"printf 'BEGIN IMMEDIATE;\\nROLLBACK;\\n' | {SQLITE} {db}")
                    for _ in range(20):
                        user("systemctl --user reset-failed holder", check=False)
                        user("systemd-run --user --unit=holder sh -c " + shlex.quote(f"(echo 'BEGIN EXCLUSIVE;'; sleep 300) | {SQLITE} -bail {db}"))
                        time.sleep(1)
                        if user("systemctl --user is-active holder", check=False)[0] == 0 and user("sh -c " + probe, check=False)[0] != 0:
                            break
                        user("systemctl --user stop holder", check=False)
                        time.sleep(2)
                    else:
                        raise AssertionError("could not hold the journal")
                    user(f"{NC} sync ~/Documents")
                    s = until("a warning while it waits", lambda s: (folder("Documents", s).get("warning") or {}).get("kind") == "other_client" or folder("Documents", s).get("last_sync", 0) > before, timeout=240)
                    w = folder("Documents", s).get("warning")
                    print("while waiting:", folder("Documents", s)["state"], w)
                    assert w and "Quit the Nextcloud desktop client" in w["reason"], folder("Documents", s)
                    s = until("the run ended", lambda s: folder("Documents", s)["state"] == "error" or folder("Documents", s).get("last_sync", 0) > before, timeout=240)
                    assert not folder("Documents", s).get("warning"), folder("Documents", s)
                    f = folder("Documents", s)
                    locked = [l for l in run_log("home_alice_Documents").splitlines() if re.search(r"(?i)lock|busy|journal|database|sql", l)]
                    print(json.dumps(f, indent=1))
                    print("journal lines:\n" + "\n".join(locked[-30:]))
                    user("systemctl --user stop holder", check=False)
                    assert any("database is locked" in l for l in locked), "nextcloudcmd's words for a held journal changed: update engine/log/fail.rs"
                    if f["state"] == "error":
                        assert f["error"] == "other_client", f
                    user(f"{NC} sync ~/Documents")
                    until("back", idle)

                with subtest("progress while a long run goes"):
                    many = "/var/lib/nextcloud/data/alice/files/Documents/Many"
                    user("systemd-run --user --unit=sampler sh -c " + shlex.quote(
                        f"for i in $(seq 1 400); do {NC} status --json; sleep 0.05; done > /tmp/samples 2>&1"))
                    machine.succeed(f"mkdir -p {many} && cd {many} && for i in $(seq 1 500); do echo $i > f$i.txt; done "
                                    "&& chown -R nextcloud:nextcloud /var/lib/nextcloud/data/alice/files/Documents")
                    occ("files:scan --path=alice/files/Documents/Many")
                    user(f"{NC} sync ~/Documents")
                    t0 = time.time()
                    machine.wait_until_succeeds(f"test $(ls {HOME}/Documents/Many | wc -l) -eq 500", timeout=300)
                    print(f"500 files down in {time.time() - t0:.1f} s")
                    until("idle", idle, timeout=120)
                    user("systemctl --user stop sampler || true")
                    samples = [json.loads(x) for x in machine.succeed("cat /tmp/samples").splitlines() if x.startswith("{")]
                    seen = [(f["state"], f.get("progress")) for s in samples for f in s["folders"] if f["name"] == "Documents" and f["state"] == "syncing"]
                    print(f"{len(samples)} samples, {len(seen)} while syncing; progress: {[p for _, p in seen][:40]}")
                    done = [p["files_done"] for _, p in seen if p and p.get("files_done")]
                    assert done, "no progress numbers while the run went"
                    assert done == sorted(done), done
                    totals = {p.get("files_total") for _, p in seen if p}
                    print("files_total seen:", totals)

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
                    machine.wait_until_succeeds(f"curl -sf {BASE}/status.php")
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
                    notes = [n for n in notifications() if "sign in" in n]
                    print(notes)
                    assert len(notes) == 1, notes
                    nothing_opened()

                print(service_log())
                print(f"the check took {time.time() - t_start:.0f} s")
            '';
    }

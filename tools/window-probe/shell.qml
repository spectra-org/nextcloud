//@ pragma UseQApplication
import Quickshell
import QtQuick
import "core"
import "designs/minimal"
import "designs/minimal/nextcloud"
import "modules/nextcloud"

// tools/window-probe: see run.sh. The window's content at its float size
// with fake states (no service); each phase prints PROBE lines and saves a
// picture when PROBE_OUT is set.
ShellRoot {
    id: root

    function log(s) {
        console.log("PROBE " + s);
    }
    function find(item, name) {
        if (!item)
            return null;
        if (item.objectName === name)
            return item;
        for (const c of item.children) {
            const f = find(c, name);
            if (f)
                return f;
        }
        return null;
    }
    // Presses "Open the page again" when it can be pressed.
    function findText(item, text) {
        if (!item)
            return null;
        if (item.text === text)
            return item;
        for (const c of item.children) {
            const f = findText(c, text);
            if (f)
                return f;
        }
        return null;
    }
    function pressAgain(when) {
        const b = findText(content, "Open the page again");
        const can = b !== null && b.visible && b.enabled;
        log("again " + when + " pressable=" + can);
        if (can)
            b.clicked();
    }
    function shot(name) {
        const out = Quickshell.env("PROBE_OUT");
        if (out)
            content.grabToImage(r => root.log(name + " saved=" + r.saveToFile(out + "/" + name + ".png")));
    }

    readonly property var account: ({
            name: "nextcloud",
            kind: "nextcloud",
            url: "https://cloud.example.org",
            host: "cloud.example.org",
            source: "app",
            login: "ok",
            status: "ok",
            auth: "device",
            user: "alice",
            display_name: "Alice Example",
            used_by: ["calendar", "files"],
            shared: true,
            push: true,
            activity: true,
            version: "32.0.1",
            quota_used: 38e9,
            quota_total: 100e9
        })
    readonly property real now: 1765360000
    readonly property var folders: [
        {
            id: "/home/alice/Documents",
            name: "Documents",
            local: "~/Documents",
            remote: "/Documents",
            source: "config",
            state: "idle",
            last_sync: now - 120
        },
        {
            id: "/home/alice/Music",
            name: "Music",
            local: "~/Music",
            remote: "/Music",
            source: "config",
            state: "syncing",
            progress: {
                files_done: 12,
                files_total: 40
            }
        },
        {
            id: "/home/alice/Pictures",
            name: "Pictures",
            local: "~/Pictures",
            remote: "/Photos",
            source: "config",
            state: "conflict",
            conflicts: ["IMG_2041 (conflicted copy 2026-12-10 101512).jpg", "a (conflicted copy 2026-12-10 101512).jpg"],
            skipped_folders: [
                {
                    path: "Raw",
                    source: "config"
                },
                {
                    path: "Wallpapers",
                    source: "app"
                }
            ]
        },
        {
            id: "/home/alice/Videos",
            name: "Videos",
            local: "~/Videos",
            remote: "/Videos",
            source: "config",
            state: "paused",
            paused: true
        },
        {
            id: "/home/alice/Nextcloud/Archive",
            name: "Archive",
            local: "~/Nextcloud/Archive",
            remote: "/Archive",
            source: "app",
            state: "error",
            error: "offline"
        },
        {
            id: "/home/alice/Notes",
            name: "Notes",
            local: "~/Notes",
            remote: "/Notes",
            source: "config",
            state: "pending",
            pending: 3
        }
    ]
    // The owner's laptop after the switch from the desktop client: one file
    // the server can't deliver (and conflicts), the client still running,
    // a refused sign-in, a run held up by the desktop client (a warning).
    readonly property var failed: [
        {
            id: "/home/alice/Documents",
            name: "Documents",
            local: "~/Documents",
            remote: "/Documents",
            source: "config",
            state: "error",
            error: "server_file_broken",
            reason: "The server can't deliver one file: Pertam-12345d60133.vx2 (it may be missing on the server)",
            file: "games/space-engineers/default/Saves/Star System/Backup/2026-05-04 184209/Pertam-12345d60133.vx2",
            hint: "occ files:scan alice --path=\"alice/files/Documents/games/space-engineers/default/Saves/Star System/Backup/2026-05-04 184209\"",
            failures: 1,
            conflicts: ["newconf (conflicted copy 2026-12-11 080210).cfg", "security/recovery-keys/github (conflicted copy 2026-12-11 080210).txt"],
            skipped: ["games/old/broken.vx2"]
        },
        {
            id: "/home/alice/Notes",
            name: "Notes",
            local: "~/Notes",
            remote: "/Notes",
            source: "config",
            state: "error",
            error: "other_client",
            reason: "Another sync client is using this folder. Quit the Nextcloud desktop client, then Try again",
            failures: 3
        },
        {
            id: "/home/alice/Music",
            name: "Music",
            local: "~/Music",
            remote: "/Music",
            source: "config",
            state: "error",
            error: "signin",
            reason: "The server refused the sign-in: sign in again",
            failures: 1
        },
        {
            id: "/home/alice/Videos",
            name: "Videos",
            local: "~/Videos",
            remote: "/Videos",
            source: "config",
            state: "syncing",
            warning: {
                kind: "other_client",
                reason: "Another sync client is using this folder. Quit the Nextcloud desktop client"
            }
        }
    ]
    readonly property var docsLog: ["12-11 08:02:10:101 [ info nextcloud.sync.engine ]:\t#### Discovery end ####", "12-11 08:02:11:512 [ warning nextcloud.sync.networkjob ]:\tServer replied \"503 Service Unavailable\" to \"GET https://cloud.example.org/remote.php/dav/files/alice/Documents/games/…/Pertam-12345d60133.vx2\"", "12-11 08:02:11:530 [ warning nextcloud.sync.propagator ]:\tCould not complete propagation of \"games/…/Pertam-12345d60133.vx2\" with status OCC::SyncFileItem::FatalError and error: \"Could not open file: … file doesn't seem to exist\""]

    function signedIn(signin) {
        return {
            state: "conflict",
            enabled: true,
            account: account,
            signin: signin,
            folders: folders
        };
    }

    property int phase: 0

    FloatingWindow {
        id: host
        // The window without a desktop title bar and with its own buttons.
        property bool ownControls: false
        property bool frameless: false
        implicitWidth: 900
        implicitHeight: 560
        visible: true
        color: Theme.surface

        NextcloudWindowContent {
            id: content
            anchors.fill: parent
        }
    }

    Timer {
        interval: 500
        running: true
        repeat: true
        onTriggered: {
            const add = root.find(content, "nextcloudAdd");
            switch (root.phase++) {
            case 0:
                Nextcloud.nowMs = root.now * 1000;
                Nextcloud.fake = root.signedIn(null);
                NextcloudApp.page = "";
                break;
            case 1:
                log("folders page=" + content.page + " rows=" + Nextcloud.folders.length + " summary=" + Nextcloud.summary());
                log("lines " + JSON.stringify(Nextcloud.folders.map(f => Nextcloud.folderLine(f).text)));
                shot("folders");
                break;
            case 2:
                Nextcloud.fake = {
                    state: "signin",
                    enabled: true,
                    account: Object.assign({}, root.account, {
                        login: "expired"
                    }),
                    folders: root.folders.map(f => Object.assign({}, f, {
                            state: f.paused ? "paused" : "signin"
                        }))
                };
                break;
            case 3:
                log("signin page=" + content.page + " (expired: the account first)");
                NextcloudApp.page = "folders";
                break;
            case 4:
                shot("folders-signin");
                break;
            case 5:
                Nextcloud.fake = {
                    state: "signin",
                    enabled: true,
                    folders: []
                };
                NextcloudApp.page = "";
                break;
            case 6:
                log("no account page=" + content.page + " add=" + (add !== null));
                if (add)
                    add.url = "https://cloud.example.org";
                break;
            case 7:
                shot("accounts-1-server");
                break;
            case 8:
                add.next();
                break;
            case 9:
                log("sent " + JSON.stringify(Nextcloud.sent));
                Nextcloud.fake = Object.assign({}, Nextcloud.fake, {
                    signin: {
                        account: "nextcloud",
                        step: "browser",
                        url: "https://cloud.example.org/login/v2/flow/abc"
                    }
                });
                break;
            case 10:
                log("waiting=" + add.waiting + " shownStep=" + add.shownStep + " opened=" + add.openedUrl);
                shot("accounts-2-waiting");
                // The same step pushed again: no second open.
                Nextcloud.fake = Object.assign({}, Nextcloud.fake, {
                    signin: Object.assign({}, Nextcloud.fake.signin)
                });
                // A second press where Continue was (a double click): the
                // button there must not open the page again yet.
                root.pressAgain("double");
                break;
            case 17:
                // A moment later "Open the page again" is there: a press on
                // it is the user's own ask, one more open (2 in all).
                root.pressAgain("later");
                break;
            case 20:
                Nextcloud.fake = root.signedIn({
                    account: "nextcloud",
                    step: "done",
                    server: "Nextcloud"
                });
                break;
            case 21:
                log("done page=" + content.page + " add=" + (root.find(content, "nextcloudAdd") !== null));
                shot("accounts-3-done");
                break;
            case 22:
                Nextcloud.fake = root.signedIn(null);
                Nextcloud.fakeTree = {
                    "/": ["Archive", "Documents", "Music", "Notes", "Photos", "Projects", "Videos"],
                    "/Projects": ["2026", "Old"],
                    "/Photos": ["2025", "2026", "Screenshots"],
                    "/Photos/2026": [],
                    "/Projects/2026": []
                };
                Nextcloud.sent = [];
                NextcloudApp.page = "folders";
                break;
            case 23:
                {
                    const page = root.find(content, "nextcloudFolders");
                    log("add button page=" + content.page + " folders=" + (page !== null));
                    shot("folders-foot");
                    break;
                }
            case 24:
                root.find(content, "nextcloudFolders").adding = true;
                break;
            case 25:
                {
                    const a = root.find(content, "nextcloudAddFolder");
                    log("add open=" + (a !== null) + " dir=" + a.dir + " shown=" + JSON.stringify(a.shown) + " local=" + a.local + " ready=" + a.ready);
                    shot("folders-add");
                    break;
                }
            case 26:
                root.find(content, "nextcloudAddFolder").path = "/Ph";
                break;
            case 27:
                {
                    const a = root.find(content, "nextcloudAddFolder");
                    log("filtered shown=" + JSON.stringify(a.shown) + " exists=" + a.exists + " ready=" + a.ready);
                    a.current = 0;
                    a.enter(a.shown[a.current]);
                    break;
                }
            case 28:
                {
                    const a = root.find(content, "nextcloudAddFolder");
                    log("entered dir=" + a.dir + " shown=" + JSON.stringify(a.shown) + " remote=" + a.remote + " ready=" + a.ready + " over=" + a.over?.how + " (/Photos syncs: not ready)");
                    shot("folders-add-synced");
                    break;
                }
            case 29:
                {
                    const a = root.find(content, "nextcloudAddFolder");
                    a.path = "/Projects/20";
                    a.current = 0;
                    log("typed /Projects/20 shown=" + JSON.stringify(a.shown) + " exists=" + a.exists + " ready=" + a.ready);
                    a.enter(a.shown[a.current]);
                    break;
                }
            case 30:
                {
                    const a = root.find(content, "nextcloudAddFolder");
                    log("pick remote=" + a.remote + " local=" + a.local + " ready=" + a.ready + " empty=" + a.shown.length);
                    shot("folders-add-2026");
                    break;
                }
            case 31:
                root.find(content, "nextcloudAddFolder").add();
                break;
            case 32:
                log("added sent=" + JSON.stringify(Nextcloud.sent.filter(m => m.type === "add_folder")) + " form=" + (root.find(content, "nextcloudAddFolder") !== null));
                break;
            case 34:
                // Failed folders: each says why and offers what fits.
                Nextcloud.sent = [];
                Nextcloud.fake = Object.assign(root.signedIn(null), {
                    state: "error",
                    folders: root.failed
                });
                Nextcloud.fakeLogs = {
                    "/home/alice/Documents": root.docsLog
                };
                break;
            case 35:
                {
                    log("failed lines " + JSON.stringify(root.failed.map(f => Nextcloud.folderLine(f).text)));
                    log("failed actions " + JSON.stringify(root.failed.map(f => Nextcloud.failActions(f).map(a => a.id))));
                    const docs = root.find(content, "nextcloudRow:Documents");
                    log("documents row actions=" + (root.find(docs, "nextcloudActions")?.visible ?? false) + " unskip=" + (root.find(docs, "nextcloudUnskip") !== null));
                    shot("folders-failed");
                    break;
                }
            case 36:
                {
                    const docs = root.find(content, "nextcloudRow:Documents");
                    root.find(docs, "nextcloudAction:retry").clicked();
                    root.find(docs, "nextcloudAction:skip").clicked();
                    root.find(docs, "nextcloudUnskip").clicked();
                    root.find(root.find(content, "nextcloudRow:Notes"), "nextcloudAction:pause").clicked();
                    log("pressed sent=" + JSON.stringify(Nextcloud.sent));
                    root.find(docs, "nextcloudAction:log").clicked();
                    break;
                }
            case 37:
                {
                    const v = root.find(content, "nextcloudLog");
                    log("log open=" + (v !== null) + " lines=" + (v?.lines.length ?? 0) + " focus=" + (v?.activeFocus ?? false) + " list=" + (root.find(content, "nextcloudRow:Documents")?.visible ?? false));
                    shot("folders-log");
                    v.closed();
                    break;
                }
            case 38:
                log("log closed=" + (root.find(content, "nextcloudLog") === null) + " sent=" + JSON.stringify(Nextcloud.sent.filter(m => m.type === "log")));
                break;
            case 40:
                // Choose what to sync (CF1) from the Pictures row's line (SR1).
                Nextcloud.sent = [];
                Nextcloud.fake = root.signedIn(null);
                Nextcloud.fakeTree = {
                    "/Photos": ["2025", "2026", "Raw", "Screenshots", "Wallpapers"],
                    "/Photos/2025": ["Family", "Trips"],
                    "/Photos/2025/Family": [],
                    "/Photos/2025/Trips": []
                };
                Nextcloud.fakeSizes = {
                    "/Photos/2025": 38.1e9,
                    "/Photos/2025/Family": 16.7e9,
                    "/Photos/2025/Trips": 21.4e9,
                    "/Photos/2026": 12.9e9,
                    "/Photos/Raw": 212e9,
                    "/Photos/Screenshots": 1.3e9,
                    "/Photos/Wallpapers": 4.2e9
                };
                Nextcloud.fakePreviews = {
                    "/home/alice/Pictures/2025/Family": {
                        files: 2140,
                        bytes: 16.6e9,
                        only_here: 3
                    }
                };
                break;
            case 41:
                {
                    const pics = root.find(content, "nextcloudRow:Pictures");
                    const line = root.find(pics, "nextcloudSkippedFolders");
                    log("skipped line visible=" + line?.visible + " text=" + line?.text);
                    shot("folders-skipped");
                    line.clicked();
                    break;
                }
            case 42:
                {
                    const c = root.find(content, "nextcloudChoose");
                    log("choose open=" + (c !== null) + " nodes=" + JSON.stringify(c?.nodes.map(n => n.path + ":" + c.stateOf(n.path))));
                    c.expand("2025");
                    break;
                }
            case 43:
                {
                    const c = root.find(content, "nextcloudChoose");
                    c.toggle("2025/Family");
                    c.toggle("Wallpapers");
                    c.toggle("Raw");
                    log("toggled added=" + JSON.stringify(c.added) + " removed=" + JSON.stringify(c.removed) + " 2025=" + c.stateOf("2025") + " raw=" + c.stateOf("Raw"));
                    break;
                }
            case 44:
                {
                    const c = root.find(content, "nextcloudChoose");
                    log("summary " + c.summary());
                    shot("folders-choose");
                    break;
                }
            case 45:
                root.find(content, "nextcloudChooseApply").clicked();
                break;
            case 46:
                log("applied sent=" + JSON.stringify(Nextcloud.sent.filter(m => m.type.indexOf("skip") >= 0)) + " open=" + (root.find(content, "nextcloudChoose") !== null));
                break;
            case 47:
                Nextcloud.fake = root.signedIn(null);
                NextcloudApp.page = "folders";
                host.ownControls = true;
                host.frameless = true;
                break;
            case 48:
                shot("folders-controls");
                break;
            case 49:
                host.ownControls = false;
                host.frameless = false;
                break;
            case 50:
                Qt.quit();
                break;
            }
        }
    }
}

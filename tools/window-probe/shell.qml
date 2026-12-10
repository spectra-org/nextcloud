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
            conflicts: ["IMG_2041 (conflicted copy 2026-12-10 101512).jpg", "a (conflicted copy 2026-12-10 101512).jpg"]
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
                break;
            case 12:
                Nextcloud.fake = root.signedIn({
                    account: "nextcloud",
                    step: "done",
                    server: "Nextcloud"
                });
                break;
            case 13:
                log("done page=" + content.page + " add=" + (root.find(content, "nextcloudAdd") !== null));
                shot("accounts-3-done");
                break;
            case 15:
                Qt.quit();
                break;
            }
        }
    }
}

pragma Singleton

import Quickshell
import QtQuick
import "."
import "../accounts/accounts.js" as Accounts

// The Nextcloud app's state for the window: the service's `state` (or a
// probe's `fake`), the folder pairs and their actions, and their words.
//   info:     the state (empty while none answers)
//   folders, account, overall ("idle", "syncing", … "signin"), signedIn
//   syncNow(id?), pause(id?), resume(id?), removeFolder(id)
//   addFolder(remote, local, cb(error)),
//   subfolders(remote, cb(names, error, sizes))
//   skipFolder(id, path), unskipFolder(id, path),
//   skipPreview(id, path, cb({files, bytes, only_here}, error)),
//   skippedLine(f) (SR1's line, "" with none), bytes(n) ("4.2 GB")
//   reason(f), failActions(f), skipFile(id, path), unskipFile(id, path),
//   log(id, cb(lines, error))
//   norm(remote), pairOf(remote): the pair syncing that server folder;
//   pairOver(remote): one it would overlap
//   folderLine(f) {text, tone}, stateGlyph(state) {icon, tone}
Singleton {
    id: root

    // A probe's state instead of the service's; commands go to `sent`.
    property var fake: null
    // A probe's server folders: path -> names (`subfolders` answers from it).
    property var fakeTree: ({})
    // A probe's folder sizes on the server (path -> bytes) and its local
    // previews ("<id>/<path>" -> {files, bytes, only_here}).
    property var fakeSizes: ({})
    property var fakePreviews: ({})
    // A probe's run logs: folder id -> lines (`log` answers from it).
    property var fakeLogs: ({})
    property var sent: []
    readonly property bool live: fake === null
    readonly property var info: fake ?? NextcloudLink.info ?? ({})
    readonly property bool connected: !live || NextcloudLink.connected
    readonly property var folders: info.folders ?? []
    readonly property var account: info.account ?? null
    readonly property string overall: info.state ?? "idle"
    readonly property bool signedIn: account?.login === "ok"
    readonly property bool enabled: info.enabled !== false
    readonly property bool anyActive: folders.some(f => !f.paused)
    // A probe sets it; else the clock, every 30 s.
    property real nowMs: Date.now()

    Timer {
        running: root.live
        interval: 30000
        repeat: true
        onTriggered: root.nowMs = Date.now()
    }

    function request(type: string, fields: var, cb: var): void {
        if (!live) {
            sent = sent.concat([Object.assign({
                    type: type
                }, fields ?? {})]);
            if (cb)
                cb({
                    ok: true,
                    error: ""
                });
            return;
        }
        NextcloudLink.request(type, fields, cb);
    }
    function folderArg(id: string): var {
        return id !== "" ? {
            folder: id
        } : {};
    }
    function syncNow(id: string): void {
        request("sync_now", folderArg(id), null);
    }
    function pause(id: string): void {
        request("pause", folderArg(id), null);
    }
    function resume(id: string): void {
        request("resume", folderArg(id), null);
    }
    function removeFolder(id: string): void {
        request("remove_folder", {
            folder: id
        }, null);
    }
    // "Add folder…": `local` "" takes the service's default
    // (~/Nextcloud/<name>); cb gets the error kind ("" when it worked).
    function addFolder(remote: string, local: string, cb: var): void {
        const f = {
            remote: remote
        };
        if (local !== "")
            f.local = local;
        request("add_folder", f, r => {
            if (cb)
                cb(r.error);
        });
    }
    // The folders in a server folder: cb(names, "", sizes) or cb([], error,
    // []); sizes[i] in bytes is names[i]'s (empty from an older service).
    function subfolders(remote: string, cb: var): void {
        const path = norm(remote);
        if (!live) {
            sent = sent.concat([
                {
                    type: "subfolders",
                    remote: path
                }
            ]);
            const names = fakeTree[path];
            const base = path === "/" ? "" : path;
            cb(names ?? [], names ? "" : "not_found", (names ?? []).map(n => fakeSizes[base + "/" + n] ?? 0));
            return;
        }
        NextcloudLink.request("subfolders", {
            remote: path
        }, r => cb(r.ok ? (r.msg?.names ?? []) : [], r.error, r.ok ? (r.msg?.sizes ?? []) : []));
    }
    // "Choose what to sync": `path` relative to the pair. Skipping moves
    // the local copy to the trash on the next run (files changed here
    // stay); un-skipping downloads it on the next run.
    function skipFolder(id: string, path: string): void {
        request("skip_folder", {
            folder: id,
            path: path
        }, null);
    }
    function unskipFolder(id: string, path: string): void {
        request("unskip_folder", {
            folder: id,
            path: path
        }, null);
    }
    // What skipping it does here: cb({files, bytes, only_here}, error).
    function skipPreview(id: string, path: string, cb: var): void {
        if (!live) {
            const p = fakePreviews[id + "/" + path];
            cb(p ?? {
                files: 0,
                bytes: 0,
                only_here: 0
            }, "");
            return;
        }
        NextcloudLink.request("skip_preview", {
            folder: id,
            path: path
        }, r => cb(r.ok ? r.msg : null, r.error));
    }
    // A size in bytes, as "4.2 GB" (decimal units, like the server's).
    function bytes(n: real): string {
        const u = ["B", "KB", "MB", "GB", "TB"];
        let i = 0;
        while (n >= 1000 && i < u.length - 1) {
            n /= 1000;
            i++;
        }
        return (i === 0 || n >= 100 ? Math.round(n) : n.toFixed(1)) + " " + u[i];
    }
    // SR1: "2 folders not synced · Raw (config), Wallpapers" (two names,
    // then "+N"); "" with none.
    function skippedLine(f: var): string {
        const s = f?.skipped_folders ?? [];
        if (s.length === 0)
            return "";
        const names = s.slice(0, 2).map(d => d.path + (d.source === "config" ? " (config)" : ""));
        const more = s.length > 2 ? " +" + (s.length - 2) : "";
        return plural(s.length, "folder", "folders") + " not synced · " + names.join(", ") + more;
    }
    // A server path from `/`, no trailing slash (the service's norm).
    function norm(remote: string): string {
        return "/" + remote.trim().replace(/^\/+|\/+$/g, "");
    }
    function pairOf(remote: string): var {
        const p = norm(remote);
        return folders.find(f => norm(f.remote ?? "") === p) ?? null;
    }
    // A pair the server folder would sync twice: {pair, how: "same" | "inside"
    // (it lies in the pair's) | "holds" (it holds the pair's)}, else null.
    function pairOver(remote: string): var {
        const p = norm(remote);
        for (const f of folders) {
            const r = norm(f.remote ?? "");
            const how = r === p ? "same" : (r === "/" || p.startsWith(r + "/")) ? "inside" : (p === "/" || r.startsWith(p + "/")) ? "holds" : "";
            if (how !== "")
                return {
                    pair: f,
                    how: how
                };
        }
        return null;
    }

    // --- Words ------------------------------------------------------------------

    function ago(sec: real): string {
        return Accounts.ago(nowMs, sec ? sec * 1000 : 0);
    }
    function plural(n: int, one: string, many: string): string {
        return n + " " + (n === 1 ? one : many);
    }
    // A state's glyph and tone (the mockup's ST): tone "ok" green, "primary",
    // "quiet" (onSurfaceVariant), "warn" yellow, "error", "off" (outline).
    function stateGlyph(state: string): var {
        return ({
                idle: {
                    icon: "check",
                    tone: "ok"
                },
                syncing: {
                    icon: "sync",
                    tone: "primary"
                },
                pending: {
                    icon: "schedule",
                    tone: "quiet"
                },
                conflict: {
                    icon: "priority_high",
                    tone: "warn"
                },
                error: {
                    icon: "close",
                    tone: "error"
                },
                paused: {
                    icon: "pause",
                    tone: "off"
                },
                signin: {
                    icon: "key",
                    tone: "error"
                }
            })[state] ?? {
            icon: "cloud",
            tone: "quiet"
        };
    }
    // A kind's words when the service sent no `reason` (an older one).
    function errorText(kind: string): string {
        return ({
                offline: "Can't reach the server; trying again by itself",
                signin: "The server refused the sign-in: sign in again",
                no_space: "Your Nextcloud storage is full",
                disk_full: "This computer's disk is full",
                other_client: "Another sync client is using this folder. Quit the Nextcloud desktop client, then Try again",
                server_file_broken: "The server can't deliver one file (it may be missing on the server)",
                local_access: "Can't write to the local folder (permission denied)",
                local_missing: "The local folder is missing",
                server: "The server had an error; it may be busy or updating",
                tls: "The server's certificate isn't trusted",
                no_client: "nextcloudcmd is missing (it comes with spectra-nextcloud)",
                trash: "A skipped folder could not be moved to the trash; nothing was deleted",
                failed: "The sync failed (Show log has the details)"
            })[kind] ?? (kind !== "" ? kind : "The sync failed");
    }
    // A failed folder's reason, in one line.
    function reason(f: var): string {
        return f?.reason ?? errorText(f?.error ?? "");
    }
    // A failed folder's actions, in order: {id, icon, text}. "retry" (a
    // sync now of it) and "log" always; "signin" for a refused sign-in;
    // "skip" for a file the server can't deliver; "pause" once it keeps
    // failing (3 runs in a row). The desktop client is never stopped from
    // here: its reason says to quit it.
    function failActions(f: var): var {
        if (!f || f.paused || f.state !== "error")
            return [];
        const a = [
            {
                id: "retry",
                icon: "sync",
                text: "Try again"
            },
            {
                id: "log",
                icon: "description",
                text: "Show log"
            }
        ];
        if (f.error === "signin")
            a.push({
                id: "signin",
                icon: "login",
                text: "Sign in"
            });
        if (f.error === "server_file_broken" && (f.file ?? "") !== "")
            a.push({
                id: "skip",
                icon: "block",
                text: "Skip this file"
            });
        if ((f.failures ?? 0) >= 3)
            a.push({
                id: "pause",
                icon: "pause",
                text: "Pause"
            });
        return a;
    }
    function skipFile(id: string, path: string): void {
        request("skip_file", {
            folder: id,
            path: path
        }, null);
    }
    function unskipFile(id: string, path: string): void {
        request("unskip_file", {
            folder: id,
            path: path
        }, null);
    }
    // The folder's last run log: cb(lines, error). Shown in the window
    // only; never sent anywhere.
    function log(id: string, cb: var): void {
        if (!live) {
            sent = sent.concat([
                {
                    type: "log",
                    folder: id
                }
            ]);
            cb(fakeLogs[id] ?? [], "");
            return;
        }
        NextcloudLink.request("log", {
            folder: id
        }, r => cb(r.ok ? (r.msg?.lines ?? []) : [], r.error));
    }
    // A pair's state line: {text, tone}.
    function folderLine(f: var): var {
        if (!f)
            return {
                text: "",
                tone: ""
            };
        if (f.paused)
            return {
                text: "Paused",
                tone: "off"
            };
        switch (f.state) {
        case "signin":
            return {
                text: "Not signed in: nothing syncs",
                tone: "error"
            };
        case "syncing":
            {
                // Slowed by something the user can fix (the desktop client
                // holding the journal): a warning, not a failure.
                if (f.warning)
                    return {
                        text: "Syncing · " + f.warning.reason,
                        tone: "warn"
                    };
                const p = f.progress;
                const n = p ? (p.files_total ? p.files_done + " of " + p.files_total + " files" : plural(p.files_done, "file", "files") + " done") : "";
                return {
                    text: n !== "" ? "Syncing · " + n : "Syncing…",
                    tone: "primary"
                };
            }
        case "conflict":
            return {
                text: plural((f.conflicts ?? []).length, "conflict", "conflicts"),
                tone: "warn"
            };
        case "error":
            {
                const n = (f.conflicts ?? []).length;
                return {
                    text: reason(f) + (n > 0 ? " · " + plural(n, "conflict", "conflicts") : ""),
                    tone: "error"
                };
            }
        case "pending":
            return {
                text: f.remote_changed && !f.pending ? "Changed on the server, not synced yet" : "Changed here, not synced yet" + (f.pending ? " (" + plural(f.pending, "file", "files") + ")" : ""),
                tone: "quiet"
            };
        }
        return {
            text: f.last_sync ? "Synced " + ago(f.last_sync) : "Not synced yet",
            tone: ""
        };
    }
    // The page's line under its title.
    function summary(): string {
        if (!connected)
            return "The Nextcloud service is not running; it starts by itself";
        if (!signedIn)
            return "Not signed in";
        if (!enabled)
            return "Sync is off ([sync] enable = false in nextcloud.toml)";
        const who = (account.user ?? "") + " · " + (account.host ?? "");
        const syncing = folders.filter(f => f.state === "syncing" && !f.paused);
        if (syncing.length > 0)
            return who + " · syncing " + syncing.map(f => f.name).join(", ");
        if (folders.length > 0 && !anyActive)
            return who + " · all paused";
        return who;
    }
}

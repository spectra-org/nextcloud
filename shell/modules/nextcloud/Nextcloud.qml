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
//   folderLine(f) {text, tone}, stateGlyph(state) {icon, tone}
Singleton {
    id: root

    // A probe's state instead of the service's; commands go to `sent`.
    property var fake: null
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
    function errorText(kind: string): string {
        return ({
                offline: "The server can't be reached; tried again by itself",
                failed: "The last sync failed",
                no_space: "No space left",
                no_client: "nextcloudcmd is missing (the package's PATH)",
                local_missing: "The local folder is missing"
            })[kind] ?? (kind !== "" ? kind : "Error");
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
            return {
                text: errorText(f.error ?? ""),
                tone: "error"
            };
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

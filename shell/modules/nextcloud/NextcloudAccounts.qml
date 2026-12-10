pragma Singleton

import Quickshell
import QtQuick
import "."
import "../accounts/accounts.js" as Accounts

// The Nextcloud account for the accounts kit's page (NA1): the one shared
// account (`state.account`, the kit's account view plus user, used_by,
// push, quota), the sign-in the service runs (`state.signin`) and the
// actions. The service never opens the login page: the add form opens it
// once on the user's press (AccountServiceAdd.opensBrowser) or on "Open
// the page again".
Singleton {
    id: root

    readonly property var account: Nextcloud.account
    readonly property var list: account ? [Object.assign({}, account, {
            enabled: true,
            sync: {
                status: Nextcloud.overall === "syncing" ? "syncing" : ""
            }
        })] : []
    readonly property var signin: Nextcloud.info.signin ?? null
    // The sign-in's account name, whatever the service calls it.
    readonly property string signinName: signin?.account || "nextcloud"
    readonly property var problems: list.filter(a => needsSignIn(a) || a.status === "error")
    // No connection test here: the server step goes on to the browser.
    readonly property var check: null

    function find(name: string): var {
        return list.find(a => a.name === name) ?? null;
    }
    function add(form: var, cb: var): void {
        Nextcloud.request("account_add", {
            form: {
                url: form.url ?? "",
                share: form.share !== false
            }
        }, cb);
    }
    function login(name: string, form: var, cb: var): void {
        Nextcloud.request("account_login", {
            account: name
        }, cb);
    }
    function cancel(): void {
        Nextcloud.request("account_cancel", {}, null);
    }
    function logout(name: string): void {
        Nextcloud.request("account_logout", {
            account: name
        }, null);
    }
    function test(form: var): void {
    }
    // The login link onto the clipboard ("Copy the link").
    function copy(url: string): void {
        if (url !== "")
            Quickshell.clipboardText = url;
    }
    function hostOf(url: string): string {
        return (url ?? "").replace(/^[a-z]+:\/\//, "").replace(/[/?#:].*$/, "");
    }

    function needsSignIn(a: var): bool {
        return Accounts.needsSignIn(a);
    }
    function kindIcon(kind: string): string {
        return "cloud";
    }
    function kindTertiary(kind: string): bool {
        return false;
    }
    function errorText(kind: string): string {
        return Accounts.errorText(kind, {
            bad_url: "That address is not valid (https://, or http:// to this computer only)",
            no_flow: "That server did not start a Nextcloud sign-in",
            other_origin: "The server named another address to sign in; refused",
            timed_out: "No sign-in within 20 minutes; try again",
            cancelled: "Cancelled",
            keyring: "The keyring did not take the app password",
            store: "The account could not be saved",
            auth: "The server refused the app password",
            offline: "The Nextcloud service is not running"
        });
    }
    // The row's line: {text, tone}.
    function stateOf(a: var): var {
        if (!a)
            return {
                text: "",
                tone: ""
            };
        if (a.login === "needed")
            return {
                text: "Sign in needed",
                tone: "warn"
            };
        if (a.login === "expired")
            return {
                text: "Sign in again",
                tone: "error"
            };
        if (a.status === "offline")
            return {
                text: "Offline",
                tone: ""
            };
        if (a.status === "error")
            return {
                text: errorText(a.error ?? ""),
                tone: "error"
            };
        return {
            text: (a.host ?? "") + " · signed in",
            tone: ""
        };
    }
    // "Used by": the other apps, then the sync itself.
    function usedBy(a: var): var {
        const names = {
            calendar: ["Calendar", "calendar_month"],
            files: ["Files", "folder"],
            contacts: ["Contacts", "contacts"],
            music: ["Music", "music_note"],
            notes: ["Notes", "description"]
        };
        const out = (a?.used_by ?? []).map(n => ({
                    text: (names[n] ?? [n.charAt(0).toUpperCase() + n.slice(1)])[0],
                    icon: (names[n] ?? [n, "apps"])[1]
                }));
        const n = Nextcloud.folders.length;
        if (n > 0)
            out.push({
                text: "Sync: " + Nextcloud.plural(n, "folder", "folders"),
                icon: "sync"
            });
        return out;
    }
    function bytes(n: real): string {
        if (n >= 1e9)
            return (n / 1e9).toFixed(n >= 1e10 ? 0 : 1) + " GB";
        if (n >= 1e6)
            return Math.round(n / 1e6) + " MB";
        return Math.round(n / 1e3) + " KB";
    }
    function storage(a: var): string {
        if (a?.quota_used === undefined || a?.quota_used === null)
            return "unknown";
        return bytes(a.quota_used) + (a.quota_total ? " of " + bytes(a.quota_total) : " used");
    }
    function passwordText(a: var): string {
        if (a?.auth === "file")
            return "a password file (" + (a.managed_by || "the config") + ")";
        return "an app password in the keyring (" + (a?.shared ? "spectra/" : "nextcloud/") + (a?.name ?? "") + ")";
    }
}

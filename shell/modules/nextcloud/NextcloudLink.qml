pragma Singleton

import Quickshell
import QtQuick
import "../../core"

// The window's connection to `spectra-nextcloud` (ServiceLink; the repo's
// docs/protocol.md): hello as `app`, the pushed `state`, and commands with
// a `seq` whose answer (`done`, `subfolders`) comes back to the asker's
// callback. Starts the service when none answers for a few seconds (the
// app is meant to work without the shell), unless it was quit on purpose
// (`bye`). Data only; file and folder names are never logged.
//   info:      the last `state.state` (null while not connected)
//   connected, send(obj), request(type, fields, cb(reply {ok, error, msg}))
Singleton {
    id: root

    readonly property bool connected: link.connected && link.versionOk
    property var info: null
    // The app sets it (NextcloudAppMain); a probe leaves it off.
    property bool autoStart: false
    property bool stopped: false
    property int misses: 0
    property int seq: 0
    // seq -> callback, until its `done`.
    property var waiting: ({})

    function send(obj: var): void {
        if (connected)
            link.send(obj);
    }
    // A command; `cb` (may be null) gets {ok, error}. Not connected: at once
    // {ok: false, error: "offline"}.
    function request(type: string, fields: var, cb: var): void {
        if (!connected) {
            if (cb)
                cb({
                    ok: false,
                    error: "offline"
                });
            return;
        }
        seq += 1;
        const m = Object.assign({
            type: type,
            seq: seq
        }, fields ?? {});
        if (cb)
            waiting[seq] = cb;
        link.send(m);
    }
    function answer(msg: var): void {
        const cb = waiting[msg.seq];
        if (!cb)
            return;
        delete waiting[msg.seq];
        const err = msg.error ?? "";
        cb({
            ok: err === "",
            error: err,
            msg: msg
        });
    }

    ServiceLink {
        id: link
        app: "nextcloud"
        client: "app"
        binEnv: "SPECTRA_NEXTCLOUD"
        onHello: ok => {
            root.stopped = false;
            root.misses = 0;
        }
        onLost: {
            root.info = null;
            for (const k in root.waiting)
                root.waiting[k]({
                    ok: false,
                    error: "offline"
                });
            root.waiting = {};
        }
        onRetried: {
            root.misses += 1;
            if (root.autoStart && !root.stopped && root.misses >= 2)
                link.start();
        }
        onMessage: msg => {
            if (msg.type === "bye")
                root.stopped = true;
            else if (msg.type === "state")
                root.info = msg.state ?? null;
            else if (msg.type === "done" || msg.type === "subfolders")
                root.answer(msg);
        }
    }
}

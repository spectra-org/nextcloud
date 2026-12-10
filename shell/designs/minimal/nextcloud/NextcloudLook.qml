pragma Singleton

import Quickshell
import QtQuick
import "../../../core"
import ".."

// The Nextcloud window's sizes (Look's scale) and the states' colours
// (Theme roles: the mockup's ST).
Singleton {
    readonly property var floatSize: ({
            w: 900,
            h: 560
        })
    readonly property real floatShare: 0.8
    readonly property var windowMin: ({
            w: 480,
            h: 400
        })
    readonly property int accountList: 240
    readonly property int accountKey: 96
    readonly property int accountsNarrow: 600

    // A tone's colour: ok green, primary, warn yellow, error, off outline,
    // quiet (and anything else) onSurfaceVariant.
    function tone(t: string): color {
        return ({
                ok: Theme.green,
                primary: Theme.primary,
                warn: Theme.yellow,
                error: Theme.error,
                off: Theme.outline
            })[t] ?? Theme.onSurfaceVariant;
    }
}

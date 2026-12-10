pragma Singleton
pragma ComponentBehavior: Bound

import Quickshell.Io
import QtQuick
import "."
import "../windows"

// The Nextcloud window: its own Quickshell process (`spectra-nextcloud
// app`, `qs -p shell/nextcloud-app.qml`); AppWindowState does open, close
// and toggle. IPC target `nextcloudapp`: toggle, open, close, quit, and
// accounts (opens on the accounts page). Data only.
//   page: "folders" | "accounts"; "" follows the state (accounts while
//         not signed in, else folders); a press on the switch sets it
AppWindowState {
    id: root

    name: "nextcloud"
    shortcut: "nextcloud"
    description: "Toggle the Nextcloud window"

    property string page: ""
    readonly property string shown: page !== "" ? page : (Nextcloud.connected && !Nextcloud.signedIn ? "accounts" : "folders")

    IpcHandler {
        target: root.ipcTarget

        function toggle(): void {
            root.toggle();
        }
        function open(): void {
            root.page = "";
            root.open();
        }
        function accounts(): void {
            root.page = "accounts";
            root.open();
        }
        function close(): void {
            root.close();
        }
        function quit(): void {
            root.quit();
        }
    }
}

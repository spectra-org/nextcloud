pragma Singleton
pragma ComponentBehavior: Bound

import Quickshell
import Quickshell.Io
import QtQuick
import "."
import "../windows"

// The Nextcloud window: its own Quickshell process (`spectra-nextcloud
// app`, `qs -p shell/nextcloud-app.qml`); AppWindowState does open, close
// and toggle. IPC target `nextcloudapp`: toggle, open, close, quit,
// accounts and folders (open on that page), page(name). Data only.
//   page: "folders" | "accounts"; "" follows the state (accounts while
//         not signed in, else folders); a press on the switch sets it;
//         `app --page` starts the window with SPECTRA_NEXTCLOUD_PAGE
AppWindowState {
    id: root

    name: "nextcloud"
    shortcut: "nextcloud"
    description: "Toggle the Nextcloud window"
    // The service's state carries `decorations` (the config's).
    conf: Nextcloud.info ?? ({})

    property string page: ["folders", "accounts"].includes(Quickshell.env("SPECTRA_NEXTCLOUD_PAGE")) ? Quickshell.env("SPECTRA_NEXTCLOUD_PAGE") : ""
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
        function folders(): void {
            root.page = "folders";
            root.open();
        }
        function page(name: string): void {
            if (name === "folders" || name === "accounts")
                root.page = name;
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

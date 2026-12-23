import Quickshell
import QtQuick
import "../../../modules/nextcloud"
import "../../../core"
import ".."
import "."

// The Nextcloud window: AppWindow titled "Spectra Nextcloud" (class
// spectra-nextcloud) with the folders and the account. It opens again the
// way it was left (nextcloud/window.json in the state dir); Esc never
// closes it.
//   screen: the screen it opens on (sizes it)
AppWindow {
    id: win

    title: "Spectra Nextcloud"
    mode: NextcloudApp.windowMode
    decorations: NextcloudApp.decorations
    memory: Paths.stateDir + "/nextcloud/window.json"
    escCloses: false
    preferred: Qt.size(Math.round(Math.min(NextcloudLook.floatSize.w, (screen?.width ?? NextcloudLook.floatSize.w) * NextcloudLook.floatShare)), Math.round(Math.min(NextcloudLook.floatSize.h, (screen?.height ?? NextcloudLook.floatSize.h) * NextcloudLook.floatShare)))
    minimum: Qt.size(NextcloudLook.windowMin.w, NextcloudLook.windowMin.h)
    onCloseRequested: NextcloudApp.close()

    Connections {
        target: NextcloudApp

        function onWindowRaise() {
            win.hypr.raise();
        }
        function onWindowToggle() {
            if (win.hypr.focused || !win.hypr.found)
                NextcloudApp.close();
            else
                win.hypr.raise();
        }
    }

    NextcloudWindowContent {
        anchors.fill: parent
        focus: true
    }
}

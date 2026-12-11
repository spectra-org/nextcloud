pragma ComponentBehavior: Bound

import QtQuick
import "../../../core"
import "../../../modules/nextcloud"
import "../blocks"
import "../accounts"
import ".."
import "."

// The folders page: the sync's line (who, what runs), Add folder…, Pause
// all or Resume all and Sync now; while not signed in a banner whose button
// goes to the account (the sign-in opens the browser only from there, on a
// press); then one row per folder pair, or the add form; at the foot where
// the config pairs come from.
// A failed folder's Show log puts its last run's log in the list's place
// (Esc or Close goes back).
//   adding: the add form is shown (a probe sets it)
//   logOf:  the folder id whose log is shown ("" none; a probe sets it)
//   choosing: the folder id whose "Choose what to sync" is shown
FocusScope {
    id: root

    readonly property var folders: Nextcloud.folders
    property bool adding: false
    property string logOf: ""
    readonly property var logFolder: folders.find(f => f.id === logOf) ?? null
    property string choosing: ""
    readonly property var chooseFolder: folders.find(f => f.id === choosing) ?? null
    readonly property bool busy: adding || logOf !== "" || choosing !== ""

    objectName: "nextcloudFolders"

    function closeLog(): void {
        logOf = "";
        list.forceActiveFocus();
    }

    function closeChoose(): void {
        choosing = "";
        list.forceActiveFocus();
    }

    function closeAdd(): void {
        adding = false;
        addButton.forceActiveFocus();
    }

    Surface {
        anchors.fill: parent
        anchors.bottomMargin: Look.space.md
        level: "high"
        radius: Look.radiusNormal
        bordered: false

        Item {
            id: head
            x: Look.space.lg
            y: Look.space.md
            width: parent.width - 2 * Look.space.lg
            height: Look.control.lg

            Column {
                anchors.left: parent.left
                anchors.right: buttons.left
                anchors.rightMargin: Look.space.md
                anchors.verticalCenter: parent.verticalCenter

                Label {
                    role: "title"
                    text: "Folders"
                }
                Label {
                    width: parent.width
                    role: "caption"
                    elide: Text.ElideRight
                    color: Theme.onSurfaceVariant
                    text: Nextcloud.summary()
                }
            }
            Row {
                id: buttons
                anchors.right: parent.right
                anchors.verticalCenter: parent.verticalCenter
                spacing: Look.space.sm

                Button {
                    id: addButton
                    visible: !root.busy
                    kind: "tonal"
                    size: "sm"
                    icon: "add"
                    text: "Add folder…"
                    onClicked: root.adding = true
                }
                Button {
                    visible: root.folders.length > 0 && !root.busy
                    kind: "tonal"
                    size: "sm"
                    icon: Nextcloud.anyActive ? "pause" : "play_arrow"
                    text: Nextcloud.anyActive ? "Pause all" : "Resume all"
                    onClicked: Nextcloud.anyActive ? Nextcloud.pause("") : Nextcloud.resume("")
                }
                Button {
                    visible: root.folders.length > 0 && !root.busy
                    enabled: Nextcloud.signedIn && Nextcloud.anyActive
                    size: "sm"
                    icon: "sync"
                    text: "Sync now"
                    onClicked: Nextcloud.syncNow("")
                }
            }
        }

        AccountBanner {
            id: banner
            visible: Nextcloud.connected && !Nextcloud.signedIn
            anchors.top: head.bottom
            anchors.topMargin: Look.space.md
            x: Look.space.lg
            width: parent.width - 2 * Look.space.lg
            text: Nextcloud.account?.login === "expired" ? "Sign in again: the server refused the app password. Nothing syncs until you sign in; your files stay as they are." : "Not signed in: nothing syncs until you sign in to your Nextcloud."
            fixIcon: "login"
            fixText: "Sign in"
            onFix: NextcloudApp.page = "accounts"
        }

        StyledListView {
            id: list
            visible: !root.busy
            anchors.top: banner.visible ? banner.bottom : head.bottom
            anchors.topMargin: Look.space.md
            anchors.bottom: foot.top
            anchors.bottomMargin: Look.space.sm
            x: Look.space.sm
            width: parent.width - 2 * Look.space.sm
            clip: true
            spacing: Look.space.xs / 2
            model: root.folders

            delegate: NextcloudFolderRow {
                required property var modelData
                width: list.width
                folder: modelData
                onShowLog: root.logOf = modelData.id ?? ""
                onSignIn: NextcloudApp.page = "accounts"
                onChoose: root.choosing = modelData.id ?? ""
            }
        }

        Label {
            visible: root.folders.length === 0 && !root.busy
            anchors.top: list.top
            x: Look.space.lg
            width: parent.width - 2 * Look.space.lg
            role: "body"
            wrapMode: Text.Wrap
            color: Theme.onSurfaceVariant
            text: !Nextcloud.enabled ? "Sync is off: [sync] enable = false in nextcloud.toml." : "No folders sync yet. Add [[sync.folders]] (local, remote) to nextcloud.toml, or use Sync this folder… on a server folder in Files."
        }

        Loader {
            id: addLoader
            active: root.adding
            visible: active
            anchors.top: list.top
            anchors.bottom: parent.bottom
            anchors.bottomMargin: Look.space.lg
            x: Look.space.lg
            width: parent.width - 2 * Look.space.lg
            focus: true
            sourceComponent: NextcloudAddFolder {
                onFinished: root.closeAdd()
                onCancelled: root.closeAdd()
            }
        }

        Loader {
            active: root.logFolder !== null
            visible: active
            anchors.top: list.top
            anchors.bottom: parent.bottom
            anchors.bottomMargin: Look.space.lg
            x: Look.space.lg
            width: parent.width - 2 * Look.space.lg
            focus: active
            sourceComponent: NextcloudLogView {
                folder: root.logFolder
                onClosed: root.closeLog()
            }
        }

        Loader {
            active: root.chooseFolder !== null
            visible: active
            anchors.top: list.top
            anchors.bottom: parent.bottom
            anchors.bottomMargin: Look.space.lg
            x: Look.space.lg
            width: parent.width - 2 * Look.space.lg
            focus: active
            onLoaded: item.focusFirst()
            sourceComponent: NextcloudChooseFolders {
                folder: root.chooseFolder
                onFinished: root.closeChoose()
                onCancelled: root.closeChoose()
            }
        }

        // Config pairs can't be removed here (by design): say where they live.
        Label {
            id: foot
            visible: !root.busy
            anchors.bottom: parent.bottom
            anchors.bottomMargin: Look.space.md
            x: Look.space.lg
            width: parent.width - 2 * Look.space.lg
            role: "caption"
            elide: Text.ElideRight
            color: Theme.outline
            text: "Pairs from settings.sync.folders (nextcloud.toml) change only there; Stop syncing is for folders added here."
        }
    }
}

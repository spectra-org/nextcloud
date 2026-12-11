import QtQuick
import "../../../core"
import "../../../modules/nextcloud"
import "../blocks"
import ".."
import "."

// One folder pair: the folder in its state's colour, its name, where it
// syncs (local ↔ remote, "added here" for one added in Files), its state
// line, the state's glyph, and Pause or Resume, Sync now, Remove (added
// here only; the files stay). A failed folder's line is its reason, and
// under it its actions (Nextcloud.failActions: Try again, Show log, Sign
// in, Skip this file, Pause; Tab reaches them, Enter presses) and, for a
// file the server can't deliver, the admin's repair. Files skipped here
// are listed with Un-skip. Skipped subfolders show as one line ("2 folders
// not synced · Raw (config), Wallpapers ›") that opens "Choose what to
// sync", as its button beside Sync now does.
//   folder: a state.folders entry
//   showLog(): Show log was pressed
//   signIn(): Sign in was pressed
//   choose(): Choose what to sync was pressed
Rectangle {
    id: root

    property var folder: null
    readonly property var f: folder ?? ({})
    readonly property string state_: f.paused ? "paused" : (f.state ?? "idle")
    readonly property var glyph: Nextcloud.stateGlyph(state_)
    readonly property var line: Nextcloud.folderLine(f)
    readonly property var actions: Nextcloud.failActions(f)
    readonly property var skipped: f.skipped ?? []
    readonly property bool hovered: hover.hovered

    signal showLog
    signal signIn
    signal choose

    function act(id: string): void {
        if (id === "retry")
            Nextcloud.syncNow(f.id);
        else if (id === "log")
            showLog();
        else if (id === "signin")
            signIn();
        else if (id === "skip")
            Nextcloud.skipFile(f.id, f.file);
        else if (id === "pause")
            Nextcloud.pause(f.id);
    }

    objectName: "nextcloudRow:" + (f.name ?? "")
    height: Math.max(Look.control.lg + Look.space.md, body.implicitHeight + 2 * Look.space.sm)
    radius: Look.radiusSmall
    color: hovered ? Theme.surfaceContainerHigh : "transparent"
    Accessible.role: Accessible.ListItem
    Accessible.name: (f.name ?? "") + ", " + line.text

    HoverHandler {
        id: hover
    }

    Icon {
        id: folderIcon
        x: Look.space.md
        y: Look.space.sm + (Look.control.lg - Look.icon.lg) / 2
        name: "folder"
        size: Look.icon.lg
        color: root.state_ === "idle" ? Theme.green : NextcloudLook.tone(root.glyph.tone)
    }
    Column {
        id: body
        anchors.left: folderIcon.right
        anchors.leftMargin: Look.space.md
        anchors.right: tools.left
        anchors.rightMargin: Look.space.md
        y: Look.space.sm
        spacing: Look.space.xs / 2

        Label {
            width: parent.width
            role: "bodyStrong"
            elide: Text.ElideRight
            text: root.f.name ?? ""
        }
        Label {
            width: parent.width
            role: "caption"
            elide: Text.ElideMiddle
            color: Theme.onSurfaceVariant
            text: (root.f.local ?? "") + " ↔ " + (root.f.remote ?? "") + (root.f.source === "app" ? " · added here" : "")
        }
        Label {
            objectName: "nextcloudReason"
            width: parent.width
            role: "caption"
            elide: Text.ElideRight
            color: root.line.tone === "" ? Theme.onSurfaceVariant : NextcloudLook.tone(root.line.tone)
            text: root.line.text
        }
        ListRow {
            id: skippedLine
            objectName: "nextcloudSkippedFolders"
            readonly property string text: Nextcloud.skippedLine(root.f)
            visible: text !== ""
            width: Math.min(parent.width, skippedText.implicitWidth + skippedGo.width + Look.space.xs)
            height: visible ? Look.control.sm - Look.space.md : 0
            radius: Look.radiusSmall
            Accessible.name: text + ": choose what to sync"
            onClicked: root.choose()

            Label {
                id: skippedText
                width: Math.min(implicitWidth, body.width - skippedGo.width - Look.space.xs)
                anchors.verticalCenter: parent.verticalCenter
                role: "caption"
                elide: Text.ElideRight
                color: Theme.onSurfaceVariant
                text: skippedLine.text
            }
            Icon {
                id: skippedGo
                anchors.left: skippedText.right
                anchors.verticalCenter: parent.verticalCenter
                name: "chevron_right"
                size: Look.icon.sm
                color: Theme.onSurfaceVariant
            }
        }
        Label {
            visible: text !== "" && root.actions.length > 0
            width: parent.width
            role: "caption"
            wrapMode: Text.WrapAnywhere
            maximumLineCount: 3
            color: Theme.onSurfaceVariant
            text: root.f.hint ? "The server's admin can repair it: " + root.f.hint : ""
        }
        Item {
            visible: root.actions.length > 0
            width: parent.width
            height: visible ? Look.space.xs : 0
        }
        Flow {
            objectName: "nextcloudActions"
            visible: root.actions.length > 0
            width: parent.width
            spacing: Look.space.sm

            Repeater {
                model: root.actions

                Button {
                    required property var modelData
                    required property int index
                    objectName: "nextcloudAction:" + modelData.id
                    kind: index === 0 ? "filled" : "tonal"
                    size: "sm"
                    icon: modelData.icon
                    text: modelData.text
                    Accessible.name: modelData.text + " (" + (root.f.name ?? "") + ")"
                    onClicked: root.act(modelData.id)
                }
            }
        }
        Repeater {
            model: root.skipped

            Item {
                id: skippedRow
                required property string modelData
                width: body.width
                height: Look.control.sm

                Icon {
                    id: skippedIcon
                    anchors.verticalCenter: parent.verticalCenter
                    name: "block"
                    size: Look.icon.sm
                    color: Theme.outline
                }
                Label {
                    anchors.left: skippedIcon.right
                    anchors.leftMargin: Look.space.sm
                    anchors.right: unskip.left
                    anchors.rightMargin: Look.space.sm
                    anchors.verticalCenter: parent.verticalCenter
                    role: "caption"
                    elide: Text.ElideMiddle
                    color: Theme.onSurfaceVariant
                    text: "Skipped here: " + skippedRow.modelData
                }
                Button {
                    id: unskip
                    objectName: "nextcloudUnskip"
                    anchors.right: parent.right
                    anchors.verticalCenter: parent.verticalCenter
                    kind: "tonal"
                    size: "sm"
                    icon: "undo"
                    text: "Un-skip"
                    Accessible.name: "Un-skip " + skippedRow.modelData
                    onClicked: Nextcloud.unskipFile(root.f.id, skippedRow.modelData)
                }
            }
        }
    }
    Row {
        id: tools
        anchors.right: parent.right
        anchors.rightMargin: Look.space.sm
        y: Look.space.sm + (Look.control.lg - height) / 2
        spacing: Look.space.xs

        Icon {
            anchors.verticalCenter: parent.verticalCenter
            name: root.glyph.icon
            size: Look.icon.md
            color: NextcloudLook.tone(root.glyph.tone)
        }
        Item {
            width: Look.space.sm
            height: 1
        }
        IconButton {
            size: "sm"
            kind: "plain"
            icon: root.f.paused ? "play_arrow" : "pause"
            accessibleName: root.f.paused ? "Resume " + (root.f.name ?? "") : "Pause " + (root.f.name ?? "")
            onClicked: root.f.paused ? Nextcloud.resume(root.f.id) : Nextcloud.pause(root.f.id)
        }
        IconButton {
            size: "sm"
            kind: "plain"
            icon: "sync"
            enabled: !root.f.paused && root.state_ !== "syncing" && Nextcloud.signedIn
            accessibleName: "Sync " + (root.f.name ?? "") + " now"
            onClicked: Nextcloud.syncNow(root.f.id)
        }
        IconButton {
            objectName: "nextcloudChooseButton"
            size: "sm"
            kind: "plain"
            icon: "checklist"
            enabled: Nextcloud.signedIn
            accessibleName: "Choose what to sync in " + (root.f.name ?? "")
            onClicked: root.choose()
        }
        IconButton {
            // Its place is kept on every row: the glyphs stay in one column.
            opacity: root.f.source === "app" ? 1 : 0
            enabled: root.f.source === "app"
            size: "sm"
            kind: "plain"
            icon: "remove_circle_outline"
            accessibleName: "Stop syncing " + (root.f.name ?? "") + " (the files stay)"
            onClicked: Nextcloud.removeFolder(root.f.id)
        }
    }
}

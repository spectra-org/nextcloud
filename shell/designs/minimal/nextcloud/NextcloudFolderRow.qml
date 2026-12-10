import QtQuick
import "../../../core"
import "../../../modules/nextcloud"
import "../blocks"
import ".."
import "."

// One folder pair: the folder in its state's colour, its name, where it
// syncs (local ↔ remote, "added here" for one added in Files), its state
// line, the state's glyph, and Pause or Resume, Sync now, Remove (added
// here only; the files stay).
//   folder: a state.folders entry
Rectangle {
    id: root

    property var folder: null
    readonly property var f: folder ?? ({})
    readonly property string state_: f.paused ? "paused" : (f.state ?? "idle")
    readonly property var glyph: Nextcloud.stateGlyph(state_)
    readonly property var line: Nextcloud.folderLine(f)
    readonly property bool hovered: hover.hovered

    height: Look.control.lg + Look.space.md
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
        anchors.verticalCenter: parent.verticalCenter
        name: "folder"
        size: Look.icon.lg
        color: root.state_ === "idle" ? Theme.green : NextcloudLook.tone(root.glyph.tone)
    }
    Column {
        anchors.left: folderIcon.right
        anchors.leftMargin: Look.space.md
        anchors.right: tools.left
        anchors.rightMargin: Look.space.md
        anchors.verticalCenter: parent.verticalCenter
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
            width: parent.width
            role: "caption"
            elide: Text.ElideRight
            color: root.line.tone === "" ? Theme.onSurfaceVariant : NextcloudLook.tone(root.line.tone)
            text: root.line.text
        }
    }
    Row {
        id: tools
        anchors.right: parent.right
        anchors.rightMargin: Look.space.sm
        anchors.verticalCenter: parent.verticalCenter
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

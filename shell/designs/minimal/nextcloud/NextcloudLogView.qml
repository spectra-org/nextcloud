pragma ComponentBehavior: Bound

import QtQuick
import "../../../core"
import "../../../modules/nextcloud"
import "../blocks"
import ".."
import "."

// A folder's last run log, read only, in the window (never sent
// anywhere): its reason over the log's last lines (newest at the
// bottom, scrolled there), Try again and Close. Keys: Esc closes,
// Up/Down/PageUp/PageDown/Home/End scroll.
//   folder: the state.folders entry
//   closed(): Close or Esc
FocusScope {
    id: root

    property var folder: null
    readonly property var f: folder ?? ({})
    property var lines: []
    property string error: ""
    property bool loading: true

    signal closed

    objectName: "nextcloudLog"

    function load(): void {
        loading = true;
        Nextcloud.log(f.id ?? "", (l, e) => {
            root.lines = l;
            root.error = e ?? "";
            root.loading = false;
            list.positionViewAtEnd();
        });
    }

    Component.onCompleted: {
        load();
        list.forceActiveFocus();
    }

    Keys.onPressed: e => {
        const step = Look.control.md;
        if (e.key === Qt.Key_Escape)
            root.closed();
        else if (e.key === Qt.Key_Up)
            list.contentY = Math.max(0, list.contentY - step);
        else if (e.key === Qt.Key_Down)
            list.contentY = Math.min(Math.max(0, list.contentHeight - list.height), list.contentY + step);
        else if (e.key === Qt.Key_PageUp)
            list.contentY = Math.max(0, list.contentY - list.height);
        else if (e.key === Qt.Key_PageDown)
            list.contentY = Math.min(Math.max(0, list.contentHeight - list.height), list.contentY + list.height);
        else if (e.key === Qt.Key_Home)
            list.positionViewAtBeginning();
        else if (e.key === Qt.Key_End)
            list.positionViewAtEnd();
        else
            return;
        e.accepted = true;
    }

    Item {
        id: head
        width: parent.width
        height: Look.control.lg

        Column {
            anchors.left: parent.left
            anchors.right: buttons.left
            anchors.rightMargin: Look.space.md
            anchors.verticalCenter: parent.verticalCenter

            Label {
                width: parent.width
                role: "bodyStrong"
                elide: Text.ElideRight
                text: "Last run · " + (root.f.name ?? "")
            }
            Label {
                visible: text !== ""
                width: parent.width
                role: "caption"
                elide: Text.ElideRight
                color: Theme.error
                text: root.f.state === "error" ? Nextcloud.reason(root.f) : ""
            }
        }
        Row {
            id: buttons
            anchors.right: parent.right
            anchors.verticalCenter: parent.verticalCenter
            spacing: Look.space.sm

            Button {
                visible: root.f.state === "error"
                kind: "tonal"
                size: "sm"
                icon: "sync"
                text: "Try again"
                onClicked: {
                    Nextcloud.syncNow(root.f.id);
                    root.closed();
                }
            }
            Button {
                size: "sm"
                icon: "close"
                text: "Close"
                onClicked: root.closed()
            }
        }
    }

    Rectangle {
        anchors.top: head.bottom
        anchors.topMargin: Look.space.md
        anchors.bottom: parent.bottom
        width: parent.width
        radius: Look.radiusSmall
        color: Theme.surfaceContainer

        StyledListView {
            id: list
            anchors.fill: parent
            anchors.margins: Look.space.sm
            clip: true
            activeFocusOnTab: false
            model: root.lines

            delegate: Label {
                required property string modelData
                width: list.width
                role: "caption"
                wrapMode: Text.WrapAnywhere
                color: /warning|critical|fatal|error/i.test(modelData) ? Theme.onSurface : Theme.onSurfaceVariant
                text: modelData
            }
        }
        Label {
            visible: !root.loading && root.lines.length === 0
            anchors.centerIn: parent
            role: "body"
            color: Theme.onSurfaceVariant
            text: root.error !== "" ? "The log could not be read (" + root.error + ")" : "No run yet"
        }
    }
}

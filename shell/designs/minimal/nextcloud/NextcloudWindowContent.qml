pragma ComponentBehavior: Bound

import QtQuick
import "../../../core"
import "../../../modules/nextcloud"
import "../blocks"
import ".."
import "."

// The window's content: a switch between the folders and the account at
// the top, the page under it. It opens on the account while not signed in
// (NextcloudApp.shown), else on the folders.
//   page: "folders" | "accounts" (read; a press on the switch sets it)
FocusScope {
    id: root

    readonly property string page: NextcloudApp.shown

    Rectangle {
        anchors.fill: parent
        color: Look.surfaceColor("normal")
    }

    // The header row moves the window when the desktop draws no title bar
    // (under the switch, so its presses still reach it).
    WindowDragArea {
        width: root.width
        height: pages.y + pages.height + Look.space.md
    }

    Segmented {
        id: pages
        x: Look.space.md
        y: Look.space.md
        interactive: true
        options: [
            {
                icon: "folder",
                text: "Folders"
            },
            {
                icon: "account_circle",
                text: "Account"
            }
        ]
        current: root.page === "accounts" ? 1 : 0
        onPicked: i => NextcloudApp.page = i === 1 ? "accounts" : "folders"
    }

    // The window's own minimize, maximize and close.
    WindowControls {
        x: root.width - Look.space.md - width
        y: pages.y + (pages.height - height) / 2
    }

    Loader {
        id: pageLoader
        anchors.top: pages.bottom
        anchors.topMargin: Look.space.md
        anchors.left: parent.left
        anchors.leftMargin: Look.space.md
        anchors.right: parent.right
        anchors.rightMargin: Look.space.md
        anchors.bottom: parent.bottom
        focus: true
        sourceComponent: root.page === "accounts" ? accountsPage : foldersPage
    }

    Component {
        id: foldersPage
        NextcloudFoldersPage {}
    }
    Component {
        id: accountsPage
        NextcloudAccountsPage {}
    }
}

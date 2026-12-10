pragma ComponentBehavior: Bound

import QtQuick
import "../../../core"
import "../../../modules/nextcloud"
import "../blocks"
import "../accounts"
import ".."
import "."

// The signed-in account (NA1's "Done"): who and where, storage, push, where
// the password is, which apps use it, then Sign in again and Sign out
// everywhere (a second press confirms: every app that uses it is signed
// out). A config account's server and user are locked (nextcloud.toml).
//   account: state.account (NextcloudAccounts.list)
//   signInAgain(): the sign-in steps for it
Item {
    id: root

    property var account: null
    readonly property var a: account ?? ({})
    readonly property bool managed: a.source === "config"
    readonly property bool file: a.auth === "file"
    readonly property bool signIn: NextcloudAccounts.needsSignIn(a)
    readonly property var uses: NextcloudAccounts.usedBy(a)
    property bool confirming: false

    signal signInAgain

    onAccountChanged: confirming = false

    StyledFlickable {
        id: flick
        anchors.fill: parent
        contentHeight: col.height + Look.space.xl
        clip: true

        Column {
            id: col
            width: flick.width
            spacing: Look.space.lg

            AccountSteps {
                visible: !root.signIn
                labels: ["Server", "Sign in", "Done"]
                step: 3
            }
            AccountDetailHeader {
                width: parent.width
                account: root.a
                icon: "cloud"
                subtitle: (root.a.display_name || root.a.user || "") + " on " + (root.a.host ?? "")

                IconButton {
                    visible: (root.a.url ?? "") !== ""
                    kind: "plain"
                    icon: "open_in_new"
                    accessibleName: "Open Nextcloud in the browser"
                    onClicked: AppScope.openUrl(root.a.url)
                }
            }
            AccountBanner {
                visible: root.signIn
                width: parent.width
                text: root.a.login === "needed" ? "Sign in needed: nothing syncs until you sign in; your files stay as they are." : "The server refused the app password (it was removed in the web UI?). Nothing syncs until you sign in again; your files stay as they are."
                fixIcon: "login"
                fixText: root.a.login === "needed" ? "Sign in" : "Sign in again"
                onFix: root.signInAgain()
            }
            AccountFacts {
                width: parent.width
                keyWidth: NextcloudLook.accountKey
                facts: [["Server", (root.a.url ?? "") + (root.a.version ? " · Nextcloud " + root.a.version : ""), root.managed], ["User", (root.a.user ?? "") + (root.a.display_name ? " (" + root.a.display_name + ")" : ""), root.managed], ["Storage", NextcloudAccounts.storage(root.a)], ["Push", root.a.push ? "notify_push: yes (changes arrive at once)" : "no (the server is asked on a timer)"], ["Password", NextcloudAccounts.passwordText(root.a), root.managed && root.file], ["Shared", root.a.shared ? "your other apps may use it" : "only this app uses it"]]
            }
            Column {
                width: parent.width
                spacing: Look.space.sm

                Label {
                    role: "caption"
                    color: Theme.outline
                    text: "USED BY"
                }
                Flow {
                    width: parent.width
                    spacing: Look.space.sm

                    Repeater {
                        model: root.uses
                        Chip {
                            required property var modelData
                            icon: modelData.icon
                            text: modelData.text
                        }
                    }
                }
                Label {
                    visible: root.uses.length === 0
                    role: "body"
                    color: Theme.onSurfaceVariant
                    text: "No app uses it yet."
                }
            }

            Rectangle {
                width: parent.width
                height: Look.stroke.hairline
                color: Theme.outlineVariant
            }

            Label {
                visible: root.confirming
                width: parent.width
                role: "body"
                wrapMode: Text.Wrap
                color: Theme.error
                text: "Signs out " + (root.uses.length > 0 ? root.uses.map(u => u.text).join(", ") : "the sync") + ": the app password is removed from the server and the keyring." + (root.managed ? " The account stays in nextcloud.toml." : "")
            }
            Row {
                spacing: Look.space.sm

                Button {
                    visible: !root.file && !root.signIn && !root.confirming
                    kind: "tonal"
                    size: "sm"
                    icon: "login"
                    text: "Sign in again"
                    onClicked: root.signInAgain()
                }
                Button {
                    visible: !root.file && root.a.login !== "needed"
                    kind: root.confirming ? "filled" : "tonal"
                    size: "sm"
                    icon: "logout"
                    text: "Sign out everywhere"
                    onClicked: {
                        if (!root.confirming) {
                            root.confirming = true;
                            return;
                        }
                        root.confirming = false;
                        NextcloudAccounts.logout(root.a.name);
                    }
                }
                Button {
                    visible: root.confirming
                    kind: "tonal"
                    size: "sm"
                    text: "Cancel"
                    onClicked: root.confirming = false
                }
            }
        }
    }
}

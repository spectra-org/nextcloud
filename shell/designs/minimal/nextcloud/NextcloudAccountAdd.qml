pragma ComponentBehavior: Bound

import QtQuick
import "../../../core"
import "../../../modules/nextcloud"
import "../blocks"
import "../accounts"
import ".."

// Signing in to Nextcloud (NA1), or again (`again`): 1 the server's
// address and "Let my other apps use this account", 2 waiting for the
// approval in the browser (Login Flow v2: the service polls, 20 min), 3
// done (the account's detail). The browser opens only on the press on
// "Continue in the browser" or "Open the page again", never by itself.
//   again: the account to sign in again (null: a new one)
//   finished(name), cancelled()
AccountServiceAdd {
    id: root

    // The address field (a probe fills it).
    property alias url: urlField.text
    readonly property bool waiting: busy && signin?.step === "browser"

    objectName: "nextcloudAdd"

    service: NextcloudAccounts
    name: NextcloudAccounts.signinName
    opensBrowser: true
    // No connection test: the browser step checks the server.
    testStep: -1
    step: 1
    lastStep: 1
    shownStep: waiting ? 2 : 1
    stepReady: again !== null || urlField.text.trim() !== ""
    formValues: ({
            url: again ? (again.url ?? "") : urlField.text.trim(),
            share: shareBox.checked
        })
    formKey: JSON.stringify([urlField.text, shareBox.checked])
    labels: ["Server", "Sign in", "Done"]
    stepsAgain: false
    title: waiting ? "Approve in your browser" : again ? "Sign in to " + (again.host || "Nextcloud") + " again" : "Sign in to Nextcloud"
    browserAgain: waiting && browserUrl !== "" && againArmed
    primaryShown: !waiting
    primaryText: "Continue in the browser"
    busyText: "Starting the sign-in…"

    // 1 · The server.
    Column {
        visible: !root.waiting
        width: parent.width
        spacing: Look.space.lg

        Label {
            width: parent.width
            role: "body"
            wrapMode: Text.Wrap
            color: Theme.onSurfaceVariant
            text: "Your server's address. The sign-in happens on your server's own page in your browser; Spectra gets an app password you can remove there any time."
        }
        AccountFormField {
            visible: !root.again
            width: Math.min(parent.width, Look.fieldWidth * 1.5)
            label: "Nextcloud address"
            Field {
                id: urlField
                width: parent.width
                fill: Theme.surfaceContainerHighest
                placeholder: "https://cloud.example.org"
            }
        }
        AccountShareBox {
            id: shareBox
            visible: !root.again
            width: parent.width
            apps: "Calendar, Files"
        }
    }

    // 2 · Waiting for the approval.
    Column {
        visible: root.waiting
        width: parent.width
        spacing: Look.space.lg

        Label {
            width: parent.width
            role: "body"
            wrapMode: Text.Wrap
            color: Theme.onSurfaceVariant
            text: "Your browser opened the server's sign-in page (because you pressed Continue). Log in there and press Grant access; this page goes on by itself."
        }
        AccountWait {
            width: parent.width
            text: "Waiting for " + (NextcloudAccounts.hostOf(root.browserUrl) || "the server") + " · the link works for 20 minutes"
        }
        Button {
            kind: "tonal"
            size: "sm"
            icon: "content_copy"
            text: root.copied ? "Copied" : "Copy the link"
            onClicked: {
                NextcloudAccounts.copy(root.browserUrl);
                root.copied = true;
            }
        }
    }

    property bool copied: false
    // "Open the page again" takes Continue's place: a second press there
    // (a double click, or a browser slow to show) would open the page a
    // second time, so it comes only after a moment.
    property bool againArmed: false
    Timer {
        id: arm
        interval: 3000
        onTriggered: root.againArmed = true
    }
    onWaitingChanged: {
        copied = false;
        againArmed = false;
        if (waiting)
            arm.restart();
        else
            arm.stop();
    }
    // A sign-in under way keeps the window on the account (its end must
    // not flip it to the folders).
    onBusyChanged: if (busy)
        NextcloudApp.page = "accounts"
}

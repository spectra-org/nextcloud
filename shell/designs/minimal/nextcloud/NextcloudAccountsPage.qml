pragma ComponentBehavior: Bound

import QtQuick
import "../../../core"
import "../../../modules/nextcloud"
import "../accounts"
import ".."
import "."

// The account page (NA1): the kit's accounts page with the one Nextcloud
// account; its detail (server, user, storage, push, password, used by,
// Sign out everywhere) or the sign-in steps (Server, Sign in, Done).
AccountsPage {
    id: root

    provider: NextcloudAccounts
    addHint: "Sign in with the browser"
    backSize: "md"
    listWidth: NextcloudLook.accountList
    narrowAt: NextcloudLook.accountsNarrow

    detail: Component {
        NextcloudAccountDetail {
            account: root.account
            onSignInAgain: root.again = root.account?.name ?? ""
        }
    }
    add: Component {
        NextcloudAccountAdd {
            again: root.again !== "" ? NextcloudAccounts.find(root.again) : null
            onFinished: name => root.finished(name)
            onCancelled: root.cancelled()
        }
    }
}

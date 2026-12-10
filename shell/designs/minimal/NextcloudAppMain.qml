import Quickshell
import QtQuick
import "../../modules/nextcloud"
import "nextcloud"

// The Nextcloud app process's design root: the window. First makes sure it
// is the only app (NextcloudApp.link.claim(): an older one is raised and
// this one quits). Closing hides it (the state stays, reopening is
// instant); `quit` over IPC ends the process.
Scope {
    id: root

    property bool mine: false
    readonly property bool open: NextcloudApp.openOn !== ""
    // Made on the first open, then kept (hidden while closed).
    property bool made: false
    property string lastOn: ""

    Connections {
        target: NextcloudApp.link
        function onClaimed() {
            root.mine = true;
        }
    }

    LazyLoader {
        active: root.mine && root.made
        NextcloudWindow {
            open: root.open
            screen: Quickshell.screens.find(s => s.name === root.lastOn) ?? Quickshell.screens[0]
        }
    }

    onOpenChanged: {
        if (open) {
            lastOn = NextcloudApp.openOn;
            made = true;
        }
    }
    Component.onCompleted: {
        made = open;
        lastOn = NextcloudApp.openOn;
        NextcloudLink.autoStart = true;
        NextcloudApp.link.claim();
    }
}

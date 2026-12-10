pragma ComponentBehavior: Bound

import QtQuick
import "../../../core"
import "../../../modules/nextcloud"
import "../blocks"
import "../accounts"
import ".."
import "."

// "Add folder…" on the folders page: a server folder (a path field over
// the server's folders: typing filters them, Down and Up pick one, Enter
// opens it, the arrow goes up), then the folder here (~/Nextcloud/<name>
// until typed in), then add_folder. Keys as the account steps (AccountFlow):
// Enter moves to the next field and adds from the last, Esc cancels.
//   finished(), cancelled()
FocusScope {
    id: root

    // The path as typed; the folder listed is the part up to its last "/".
    property alias path: pathField.text
    property alias local: localField.text
    property var names: []
    property string loadError: ""
    property bool loading: false
    // The picked row in the list (-1: none; Enter then moves on).
    property int current: -1
    property bool localEdited: false
    property bool busy: false
    property string error: ""

    readonly property string dir: {
        const t = pathField.text.trim();
        const i = t.lastIndexOf("/");
        return Nextcloud.norm(i < 0 ? "" : t.slice(0, i));
    }
    readonly property string typed: {
        const t = pathField.text.trim();
        return t.slice(t.lastIndexOf("/") + 1);
    }
    readonly property var shown: names.filter(n => n.toLowerCase().startsWith(typed.toLowerCase()))
    readonly property string remote: Nextcloud.norm(pathField.text)
    readonly property string leaf: remote === "/" ? "" : remote.slice(remote.lastIndexOf("/") + 1)
    readonly property string defaultLocal: "~/Nextcloud" + (leaf !== "" ? "/" + leaf : "")
    // The typed folder is listed (or is the listed folder itself).
    readonly property bool exists: typed === "" || names.includes(typed)
    readonly property var over: Nextcloud.pairOver(remote)
    readonly property bool ready: !busy && exists && over === null && Nextcloud.signedIn

    objectName: "nextcloudAddFolder"

    signal finished
    signal cancelled

    function focusFirst(): void {
        pathField.forceActiveFocus();
    }
    function child(name: string): string {
        return (dir === "/" ? "" : dir) + "/" + name;
    }
    // Opens a listed folder: the path becomes it, its folders are listed.
    function enter(name: string): void {
        pathField.text = child(name) + "/";
        pathField.input.cursorPosition = pathField.text.length;
        current = -1;
    }
    function up(): void {
        if (dir === "/")
            pathField.text = "/";
        else
            pathField.text = dir.slice(0, dir.lastIndexOf("/") + 1);
        current = -1;
        pathField.forceActiveFocus();
    }
    function load(): void {
        loading = true;
        const asked = dir;
        Nextcloud.subfolders(asked, (list, err) => {
            if (asked !== root.dir)
                return;
            root.loading = false;
            root.names = list;
            root.loadError = err;
        });
    }
    function add(): void {
        if (!ready)
            return;
        busy = true;
        error = "";
        const typedLocal = localField.text.trim();
        Nextcloud.addFolder(remote, typedLocal === defaultLocal ? "" : typedLocal, err => {
            root.busy = false;
            if (err === "")
                root.finished();
            else
                root.error = root.addText(err);
        });
    }
    function overText(): string {
        if (!root.exists)
            return "Pick a folder that is on the server.";
        const o = root.over;
        if (!o)
            return "Created when it does not exist; its files sync both ways.";
        const where = o.pair.remote + " → " + o.pair.local;
        return o.how === "same" ? "Already syncs to " + o.pair.local : o.how === "inside" ? "It lies in a folder that already syncs (" + where + ")." : "It holds a folder that already syncs (" + where + ").";
    }
    function addText(kind: string): string {
        return ({
                overlap: "That folder here already syncs, or sits inside or holds one that does.",
                bad_path: "The sync can't use that path.",
                signin: "Sign in first: nothing syncs until you do.",
                offline: "The Nextcloud service is not running.",
                store: "It could not be saved (the app's state dir)."
            })[kind] ?? kind;
    }
    function loadText(kind: string): string {
        return ({
                not_found: "No such folder on the server",
                signin: "Sign in to see the server's folders",
                offline: "The Nextcloud service is not running"
            })[kind] ?? "The server's folders could not be read (" + kind + ")";
    }

    onDirChanged: {
        names = [];
        load();
    }
    onShownChanged: if (current >= shown.length)
        current = shown.length - 1
    onDefaultLocalChanged: if (!localEdited)
        localField.text = defaultLocal
    Component.onCompleted: {
        localField.text = defaultLocal;
        load();
    }

    Keys.onPressed: e => flow.handle(e)
    AccountFlow {
        id: flow
        form: form
        stage: "1"
        ready: root.ready
        onNext: root.add()
        onBack: root.cancelled()
    }

    Column {
        id: form
        anchors.top: parent.top
        anchors.bottom: buttons.top
        anchors.bottomMargin: Look.space.md
        width: parent.width
        spacing: Look.space.md

        AccountFormField {
            id: pathForm
            width: parent.width
            label: "Server folder"
            Item {
                width: parent.width
                height: pathField.height

                Field {
                    id: pathField
                    anchors.left: parent.left
                    anchors.right: upButton.left
                    anchors.rightMargin: Look.space.sm
                    icon: "cloud"
                    fill: Theme.surfaceContainerHighest
                    placeholder: "/Photos"
                    hint: root.loading ? "…" : ""
                    text: "/"
                    onTextChanged: root.error = ""
                    onKeyPressed: e => {
                        if (e.key === Qt.Key_Down) {
                            root.current = Math.min(root.current + 1, root.shown.length - 1);
                            e.accepted = true;
                        } else if (e.key === Qt.Key_Up) {
                            root.current = Math.max(root.current - 1, -1);
                            e.accepted = true;
                        } else if ((e.key === Qt.Key_Return || e.key === Qt.Key_Enter) && root.current >= 0) {
                            root.enter(root.shown[root.current]);
                            e.accepted = true;
                        }
                    }
                }
                IconButton {
                    id: upButton
                    anchors.right: parent.right
                    anchors.verticalCenter: parent.verticalCenter
                    size: "sm"
                    kind: "plain"
                    icon: "arrow_upward"
                    enabled: root.dir !== "/" || pathField.text.trim() !== "/"
                    accessibleName: "Up one folder"
                    onClicked: root.up()
                }
            }
        }

        // The folders of `dir`, filtered by what is typed after its "/".
        Rectangle {
            width: parent.width
            height: Math.max(Look.control.lg, form.height - pathForm.height - localForm.height - errorLabel.height - 3 * form.spacing)
            radius: Look.radiusSmall
            color: Theme.surfaceContainer

            StyledListView {
                id: list
                anchors.fill: parent
                anchors.margins: Look.space.xs
                clip: true
                spacing: Look.space.xs / 2
                model: root.shown
                currentIndex: root.current
                activeFocusOnTab: false

                delegate: ListRow {
                    id: row
                    required property string modelData
                    required property int index
                    readonly property var pair: Nextcloud.pairOf(root.child(modelData))
                    width: list.width
                    height: Look.control.md
                    radius: Look.radiusSmall
                    selected: index === root.current
                    Accessible.name: "Open " + modelData
                    onClicked: {
                        root.enter(modelData);
                        pathField.forceActiveFocus();
                    }

                    Icon {
                        id: rowIcon
                        x: Look.space.md
                        anchors.verticalCenter: parent.verticalCenter
                        name: "folder"
                        size: Look.icon.md
                        color: row.pair ? Theme.green : Theme.primary
                    }
                    Label {
                        anchors.left: rowIcon.right
                        anchors.leftMargin: Look.space.md
                        anchors.right: rowNote.left
                        anchors.rightMargin: Look.space.md
                        anchors.verticalCenter: parent.verticalCenter
                        role: "body"
                        elide: Text.ElideRight
                        color: row.fg
                        text: row.modelData
                    }
                    Label {
                        id: rowNote
                        anchors.right: rowGo.left
                        anchors.rightMargin: Look.space.sm
                        anchors.verticalCenter: parent.verticalCenter
                        role: "caption"
                        color: row.fgVariant
                        text: row.pair ? "syncs to " + row.pair.local : ""
                    }
                    Icon {
                        id: rowGo
                        anchors.right: parent.right
                        anchors.rightMargin: Look.space.sm
                        anchors.verticalCenter: parent.verticalCenter
                        name: "chevron_right"
                        size: Look.icon.md
                        color: row.fgVariant
                    }
                }
            }
            Label {
                visible: !root.loading && root.shown.length === 0
                anchors.centerIn: parent
                width: parent.width - 2 * Look.space.lg
                horizontalAlignment: Text.AlignHCenter
                role: "caption"
                wrapMode: Text.Wrap
                color: root.loadError !== "" ? Theme.error : Theme.onSurfaceVariant
                text: root.loadError !== "" ? root.loadText(root.loadError) : root.typed !== "" ? "No folder starts with " + root.typed : "No folders in " + root.dir
            }
        }

        AccountFormField {
            id: localForm
            width: parent.width
            label: "On this computer"
            hint: root.overText()
            Field {
                id: localField
                width: parent.width
                icon: "folder"
                fill: Theme.surfaceContainerHighest
                placeholder: root.defaultLocal
            }
        }
        Label {
            id: errorLabel
            visible: root.error !== ""
            width: parent.width
            role: "body"
            wrapMode: Text.Wrap
            color: Theme.error
            text: root.error
        }
    }
    Connections {
        target: localField.input
        function onTextEdited() {
            root.localEdited = true;
            root.error = "";
        }
    }

    Row {
        id: buttons
        anchors.right: parent.right
        anchors.bottom: parent.bottom
        spacing: Look.space.sm

        Button {
            kind: "tonal"
            text: "Cancel"
            onClicked: root.cancelled()
        }
        Button {
            enabled: root.ready
            icon: "sync"
            text: root.busy ? "Adding…" : "Sync this folder"
            onClicked: root.add()
        }
    }
}

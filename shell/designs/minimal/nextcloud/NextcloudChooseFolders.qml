pragma ComponentBehavior: Bound

import QtQuick
import "../../../core"
import "../../../modules/nextcloud"
import "../blocks"
import ".."
import "."

// "Choose what to sync" for one folder pair (CF1): its server tree, one
// level per expand (`subfolders`; the levels holding a skipped folder open
// by themselves), each folder's size on the server and a checkbox. Config
// skips are locked ("Set in nextcloud.toml"); folders inside an unticked
// one follow it. Nothing changes until Apply; the line beside it sums what
// Apply does: what goes to the trash here (and the files changed here that
// stay), what downloads. Esc or Cancel closes.
//   folder: a state.folders entry
//   finished(): applied; cancelled()
FocusScope {
    id: root

    property var folder: null
    readonly property var f: folder ?? ({})
    readonly property string base: Nextcloud.norm(f.remote ?? "/")
    readonly property var cfgSkips: (f.skipped_folders ?? []).filter(d => d.source === "config").map(d => d.path)
    readonly property var appSkips: (f.skipped_folders ?? []).filter(d => d.source === "app").map(d => d.path)
    // The folders skipped here as they would be after Apply.
    property var skips: []
    // The tree in display order: {path, name, depth, size, open, leaf}.
    property var nodes: []
    property int loading: 0
    property string loadError: ""
    // Folders newly unticked: path -> {files, bytes, only_here}.
    property var previews: ({})
    readonly property var added: skips.filter(p => !appSkips.includes(p))
    readonly property var removed: appSkips.filter(p => !skips.includes(p))

    signal finished
    signal cancelled

    objectName: "nextcloudChoose"

    function remoteOf(path: string): string {
        return (base === "/" ? "" : base) + (path === "" ? "" : "/" + path);
    }
    function inside(p: string, anc: string): bool {
        return p.startsWith(anc + "/");
    }
    // "cfg" (locked), "off" (unticked), "inherited" (inside an unticked
    // one), "mix" (something inside unticked), "on".
    function stateOf(path: string): string {
        if (cfgSkips.includes(path))
            return "cfg";
        if (skips.includes(path))
            return "off";
        const all = cfgSkips.concat(skips);
        if (all.some(s => inside(path, s)))
            return "inherited";
        if (all.some(s => inside(s, path)))
            return "mix";
        return "on";
    }
    function changed(path: string): bool {
        return added.includes(path) || removed.includes(path);
    }
    function toggle(path: string): void {
        const s = stateOf(path);
        if (s === "cfg" || s === "inherited")
            return;
        if (s === "off") {
            skips = skips.filter(p => p !== path);
            return;
        }
        skips = skips.concat([path]);
        if (appSkips.includes(path) || previews[path] !== undefined)
            return;
        Nextcloud.skipPreview(f.id, path, (p, err) => {
            const n = Object.assign({}, root.previews);
            n[path] = p ?? {
                files: 0,
                bytes: 0,
                only_here: 0
            };
            root.previews = n;
        });
    }
    // Lists `path`'s folders under it (`path` "" the pair's top).
    function load(path: string): void {
        loading++;
        Nextcloud.subfolders(remoteOf(path), (names, err, sizes) => {
            root.loading--;
            const at = path === "" ? -1 : root.nodes.findIndex(n => n.path === path);
            if (path !== "" && at < 0)
                return;
            if (err !== "") {
                root.loadError = err;
                return;
            }
            const depth = path === "" ? 0 : root.nodes[at].depth + 1;
            const kids = names.map((name, i) => ({
                        path: path === "" ? name : path + "/" + name,
                        name: name,
                        depth: depth,
                        size: sizes[i] ?? -1,
                        open: false,
                        leaf: false
                    }));
            const n = root.nodes.slice();
            if (at >= 0)
                n[at] = Object.assign({}, n[at], {
                    open: true,
                    leaf: kids.length === 0
                });
            n.splice(at + 1, 0, ...kids);
            root.nodes = n;
            // A skipped folder further down is shown: its parents open.
            const all = root.cfgSkips.concat(root.appSkips);
            for (const k of kids)
                if (all.some(s => root.inside(s, k.path)))
                    root.load(k.path);
        });
    }
    function expand(path: string): void {
        const i = nodes.findIndex(n => n.path === path);
        if (i < 0 || nodes[i].leaf)
            return;
        if (!nodes[i].open) {
            load(path);
            return;
        }
        const n = nodes.filter(x => !inside(x.path, path));
        n[i] = Object.assign({}, n[i], {
            open: false
        });
        nodes = n;
    }
    function sizeOf(path: string): real {
        return nodes.find(n => n.path === path)?.size ?? 0;
    }
    function summary(): string {
        if (added.length === 0 && removed.length === 0)
            return "No changes";
        const parts = [];
        if (added.length > 0) {
            const ps = added.map(p => previews[p]);
            const ready = ps.every(p => p !== undefined);
            const bytes = ps.reduce((a, p) => a + (p?.bytes ?? 0), 0);
            const here = ps.reduce((a, p) => a + (p?.only_here ?? 0), 0);
            let t = "Skips " + Nextcloud.plural(added.length, "folder", "folders") + (ready ? " (moves " + Nextcloud.bytes(bytes) + " here to the trash)" : " (…)");
            if (here > 0)
                t += "; " + Nextcloud.plural(here, "file", "files") + " changed here stay, not synced";
            parts.push(t);
        }
        if (removed.length > 0)
            parts.push("downloads " + Nextcloud.bytes(removed.reduce((a, p) => a + Math.max(0, sizeOf(p)), 0)));
        return parts.join(" · ");
    }
    function apply(): void {
        for (const p of added)
            Nextcloud.skipFolder(f.id, p);
        for (const p of removed)
            Nextcloud.unskipFolder(f.id, p);
        finished();
    }
    function focusFirst(): void {
        list.forceActiveFocus();
    }

    Component.onCompleted: {
        skips = appSkips.slice();
        load("");
    }
    Keys.onEscapePressed: root.cancelled()

    Column {
        id: head
        width: parent.width
        spacing: Look.space.xs / 2

        Label {
            width: parent.width
            role: "title"
            elide: Text.ElideRight
            text: "Choose what to sync · " + (root.f.name ?? "")
        }
        Label {
            width: parent.width
            role: "caption"
            elide: Text.ElideMiddle
            color: Theme.onSurfaceVariant
            text: (root.f.remote ?? "") + " → " + (root.f.local ?? "") + ". Unticked folders stay on the server only; their copy here goes to the trash."
        }
    }

    Rectangle {
        anchors.top: head.bottom
        anchors.topMargin: Look.space.md
        anchors.bottom: bar.top
        anchors.bottomMargin: Look.space.md
        width: parent.width
        radius: Look.radiusSmall
        color: Theme.surfaceContainer

        StyledListView {
            id: list
            anchors.fill: parent
            anchors.margins: Look.space.xs
            clip: true
            spacing: Look.space.xs / 2
            model: root.nodes

            delegate: ListRow {
                id: row
                required property var modelData
                readonly property string st: root.stateOf(modelData.path)
                readonly property bool dim: st === "off" || st === "cfg" || st === "inherited"
                objectName: "nextcloudChooseRow:" + modelData.path
                width: list.width
                height: Look.control.md
                radius: Look.radiusSmall
                selected: root.changed(modelData.path)
                Accessible.name: (dim ? "Sync " : "Stop syncing ") + modelData.path
                onClicked: root.toggle(modelData.path)

                IconButton {
                    id: chevron
                    x: Look.space.xs + row.modelData.depth * Look.space.xl
                    anchors.verticalCenter: parent.verticalCenter
                    opacity: row.modelData.leaf ? 0 : 1
                    enabled: !row.modelData.leaf
                    size: "sm"
                    kind: "plain"
                    icon: row.modelData.open ? "expand_more" : "chevron_right"
                    accessibleName: (row.modelData.open ? "Close " : "Open ") + row.modelData.path
                    onClicked: root.expand(row.modelData.path)
                }
                Rectangle {
                    id: box
                    anchors.left: chevron.right
                    anchors.leftMargin: Look.space.xs
                    anchors.verticalCenter: parent.verticalCenter
                    width: Look.icon.md
                    height: Look.icon.md
                    radius: Look.space.xs
                    color: row.st === "on" || row.st === "mix" ? Theme.primary : row.st === "cfg" ? Theme.surfaceContainerHighest : "transparent"
                    border.width: row.st === "off" || row.st === "inherited" ? Look.stroke.ring : 0
                    border.color: Theme.outline

                    Icon {
                        anchors.centerIn: parent
                        visible: name !== ""
                        name: row.st === "on" ? "check" : row.st === "mix" ? "remove" : row.st === "cfg" ? "lock" : ""
                        size: Look.icon.sm
                        color: row.st === "cfg" ? Theme.onSurfaceVariant : Theme.onPrimary
                    }
                }
                Icon {
                    id: folderIcon
                    anchors.left: box.right
                    anchors.leftMargin: Look.space.md
                    anchors.verticalCenter: parent.verticalCenter
                    name: "folder"
                    size: Look.icon.md
                    color: row.dim ? Theme.outline : Theme.primary
                }
                Label {
                    anchors.left: folderIcon.right
                    anchors.leftMargin: Look.space.sm
                    anchors.right: note.left
                    anchors.rightMargin: Look.space.md
                    anchors.verticalCenter: parent.verticalCenter
                    role: "body"
                    elide: Text.ElideRight
                    color: row.dim ? row.fgVariant : row.fg
                    text: row.modelData.name
                }
                Label {
                    id: note
                    anchors.right: size.left
                    anchors.rightMargin: Look.space.md
                    anchors.verticalCenter: parent.verticalCenter
                    role: "caption"
                    color: row.fgVariant
                    text: row.st === "cfg" ? "Set in nextcloud.toml" : row.selected ? (row.st === "off" ? "stops syncing on Apply" : "downloads on Apply") : row.st === "off" ? "not synced" : ""
                }
                Label {
                    id: size
                    anchors.right: parent.right
                    anchors.rightMargin: Look.space.md
                    anchors.verticalCenter: parent.verticalCenter
                    role: "caption"
                    color: row.fgVariant
                    text: row.modelData.size >= 0 ? Nextcloud.bytes(row.modelData.size) : "…"
                }
            }
        }
        Label {
            visible: root.nodes.length === 0
            anchors.centerIn: parent
            width: parent.width - 2 * Look.space.lg
            horizontalAlignment: Text.AlignHCenter
            role: "caption"
            wrapMode: Text.Wrap
            color: root.loadError !== "" ? Theme.error : Theme.onSurfaceVariant
            text: root.loading > 0 ? "…" : root.loadError === "signin" ? "Sign in to see the server's folders" : root.loadError === "offline" ? "The Nextcloud service is not running" : root.loadError !== "" ? "The server's folders could not be read (" + root.loadError + ")" : "No folders in " + root.base
        }
    }

    Item {
        id: bar
        anchors.bottom: parent.bottom
        width: parent.width
        height: Look.control.md

        Label {
            objectName: "nextcloudChooseSummary"
            anchors.left: parent.left
            anchors.right: buttons.left
            anchors.rightMargin: Look.space.md
            anchors.verticalCenter: parent.verticalCenter
            role: "caption"
            wrapMode: Text.Wrap
            maximumLineCount: 2
            elide: Text.ElideRight
            color: Theme.onSurfaceVariant
            text: root.summary()
        }
        Row {
            id: buttons
            anchors.right: parent.right
            anchors.verticalCenter: parent.verticalCenter
            spacing: Look.space.sm

            Button {
                kind: "tonal"
                text: "Cancel"
                onClicked: root.cancelled()
            }
            Button {
                objectName: "nextcloudChooseApply"
                enabled: root.added.length > 0 || root.removed.length > 0
                icon: "check"
                text: "Apply"
                onClicked: root.apply()
            }
        }
    }
}

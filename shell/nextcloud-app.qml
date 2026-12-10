//@ pragma UseQApplication
// The Nextcloud app: `qs -p shell/nextcloud-app.qml` (`spectra-nextcloud
// app`). Its own Quickshell process: it needs no Spectra, talks to the
// Nextcloud service and starts it when none answers. The kit comes through
// the links in this directory (links.txt). The app id is the Hyprland class
// (matches spectra-nextcloud.desktop).
//@ pragma Env QT_QPA_PLATFORMTHEME=gtk3
//@ pragma Env SPECTRA_NEXTCLOUD_APP=1
//@ pragma AppId spectra-nextcloud
//@ pragma ShellId spectra-nextcloud
import Quickshell
import QtQuick

ShellRoot {
    LazyLoader {
        active: true
        source: "designs/" + (Quickshell.env("SPECTRA_DESIGN") || "minimal") + "/NextcloudAppMain.qml"
    }
}

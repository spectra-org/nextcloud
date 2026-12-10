# spectra-nextcloud: the sync service, its CLI and its window. nextcloudcmd
# (Nextcloud's own sync engine, no UI) comes from nixpkgs' nextcloud-client
# on the service's PATH; the client's GUI is never started.
{
    lib,
    stdenvNoCC,
    makeWrapper,
    makeDesktopItem,
    copyDesktopItems,
    quickshell,
    nextcloud-client,
    xdg-utils,
    callPackage,
    spectra-workspace ? callPackage ./workspace.nix {},
    spectra-qml-kit ? callPackage ((import ./sources.nix).kit + "/qml/nix/package.nix") {},
}:
stdenvNoCC.mkDerivation {
    pname = "spectra-nextcloud";
    version = (lib.importTOML ../crates/nextcloud-service/Cargo.toml).package.version;

    src = lib.fileset.toSource {
        root = ./..;
        fileset = lib.fileset.unions [../shell ../links.txt];
    };

    nativeBuildInputs = [makeWrapper copyDesktopItems];
    dontWrapQtApps = true;

    desktopItems = [
        (makeDesktopItem {
            name = "spectra-nextcloud";
            desktopName = "Spectra Nextcloud";
            genericName = "Nextcloud sync";
            comment = "Your Nextcloud account and synced folders";
            exec = "spectra-nextcloud app";
            icon = "spectra-nextcloud";
            categories = ["Network" "FileTransfer"];
            startupWMClass = "spectra-nextcloud"; # the app's app id
        })
    ];

    dontConfigure = true;
    dontBuild = true;
    installPhase = ''
        runHook preInstall
        install -Dm755 ${spectra-workspace}/bin/spectra-nextcloud $out/bin/spectra-nextcloud
        mkdir -p $out/share/spectra-nextcloud
        # The window and the kit it links to (core, blocks, accounts, Look, fonts) as files.
        ${spectra-qml-kit.linkIn} shell
        cp -rL shell $out/share/spectra-nextcloud/shell
        chmod -R u+w $out/share/spectra-nextcloud/shell
        wrapProgram $out/bin/spectra-nextcloud \
          --set-default SPECTRA_QS ${quickshell}/bin/qs \
          --set-default SPECTRA_NEXTCLOUD $out/bin/spectra-nextcloud \
          --set-default SPECTRA_NEXTCLOUD_SHELL_DIR $out/share/spectra-nextcloud/shell \
          --set-default SPECTRA_NEXTCLOUDCMD ${nextcloud-client}/bin/nextcloudcmd \
          --prefix PATH : ${lib.makeBinPath [xdg-utils]}
        runHook postInstall
    '';

    passthru = {inherit spectra-workspace;};

    meta = {
        description = "Spectra Nextcloud: folder sync with nextcloudcmd, the shared Nextcloud account and its window (with or without the Spectra shell)";
        license = lib.licenses.gpl3Only;
        mainProgram = "spectra-nextcloud";
    };
}

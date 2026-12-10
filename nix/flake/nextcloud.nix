{
    # The Nextcloud app: service, CLI, window; its home-manager module (with
    # or without the shell's); the window's probe in qs.
    # The docs site's page of this app (spectra-org.github.io, 147).
    flake.lib.docs.fragments.nextcloud = ../../docs;
    flake.homeManagerModules = rec {
        default = {imports = [../home];};
        spectra-nextcloud = default;
    };
    perSystem = {
        config,
        inputs',
        lib,
        pkgs,
        ...
    }: let
        kit = inputs'.kit.packages.spectra-qml-kit;
        tree = pkgs.callPackage ../linked.nix {spectra-qml-kit = kit;} (lib.fileset.toSource {
            root = ../..;
            fileset = lib.fileset.unions [../../shell ../../tools/window-probe ../../tools/lib ../../links.txt];
        });
    in {
        packages.spectra-nextcloud = pkgs.callPackage ../package.nix {
            inherit (config.packages) spectra-workspace;
            spectra-qml-kit = kit;
        };
        checks.window-probe =
            pkgs.runCommand "nextcloud-window-probe" {
                nativeBuildInputs = with pkgs; [bash coreutils gnugrep gnused findutils quickshell xvfb];
                LANG = "C.UTF-8";
                FONTCONFIG_FILE = pkgs.makeFontsConf {fontDirectories = [];};
            } ''
                export HOME=$TMPDIR
                KIT=${kit} bash ${tree}/tools/window-probe/run.sh
                touch $out
            '';
    };
}

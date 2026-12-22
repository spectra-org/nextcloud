# The dev shell: the Rust toolchain, the formatters and hooks, Quickshell, and
# this repo's own tools (_dev-packages.nix).
{
    perSystem = {
        config,
        inputs',
        pkgs,
        ...
    }: let
        hooks = config.pre-commit.settings;
        rustEnv = import ../rust-env.nix {inherit pkgs;};
        fonts = config.packages.fonts or inputs'.kit.packages.fonts;
        # The editor's qmlls runs outside this shell: .qmlls.ini (git-ignored) gives it Qt's and Quickshell's QML.
        qmlImports = "${pkgs.qt6.qtdeclarative}/lib/qt-6/qml:${pkgs.quickshell}/lib/qt-6/qml";
    in {
        devShells.default = pkgs.mkShell (rustEnv.env
            // {
                packages = with pkgs;
                    rustEnv.tools
                    ++ [
                        rust-analyzer
                        quickshell
                        qt6.qtdeclarative
                        just
                        git-cliff
                        hooks.package
                        config.treefmt.build.wrapper
                    ]
                    ++ import ./_dev-packages.nix pkgs
                    ++ builtins.attrValues config.treefmt.build.programs;
                QS_QML_DIR = "${pkgs.quickshell}/lib/qt-6/qml";
                # Fonts at the path the packages use; the QML from other repos: tools/kit-link.
                shellHook = ''
                    if [ -f flake.nix ] && [ -d qml ]; then mkdir -p qml/assets && ln -sfn ${fonts} qml/assets/fonts; fi
                    if [ -f flake.nix ] && [ -d shell ] && [ ! -e shell/assets/fonts ]; then mkdir -p shell/assets && ln -sfn ${fonts} shell/assets/fonts; fi
                    if [ -f links.txt ] && ! tools/kit-link 2>/dev/null; then
                      echo "QML from the other Spectra repos is not linked: tools/workspace clone, then tools/kit-link" >&2
                    fi
                    (cd "$(git rev-parse --show-toplevel 2>/dev/null || pwd)" &&
                      printf '[General]\nimportPaths=%s\nno-cmake-calls=true\n' "${qmlImports}" >.qmlls.ini)
                    ${hooks.installationScript}
                '';
            });
    };
}

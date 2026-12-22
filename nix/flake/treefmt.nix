{inputs, ...}: {
    imports = [inputs.treefmt-nix.flakeModule];
    # Every formatter setting lives here, none in per-tool files; an editor
    # formats through `nix fmt` / treefmt.
    perSystem = {
        treefmt = {
            flakeCheck = true;
            settings.global.on-unmatched = "info";
            settings.global.excludes = [
                # Generated (tools/nix-options/gen in the shell).
                "nix/options/generated/*"
                "docs/options.md"
                # The design canvas' own files, copied verbatim.
                "docs/designs/mockups/*"
                "*.lock"
                "*.qsb"
                "*.frag"
                "*.md"
                "*.html"
                "*.svg"
                "*.png"
                "*.sql"
                "*.log"
                "*.conf"
                "*.py"
                "*.txt"
                "LICENSE"
                "**/qmldir"
                ".envrc"
                ".gitignore"
                ".git-blame-ignore-revs"
                # Test fixtures are captured output; keep them byte for byte.
                "crates/*/tests/fixtures/*"
                "browser/crates/*/tests/fixtures/*"
                # Vendored (fzf-for-js, BSD-3); qmlformat also can't parse it.
                "shell/modules/launcher/fzf.js"
                # qmlformat prints hex object keys as rounded floats (0x01000000: -> 1.67772e+07:).
                "qml/modules/windows/keymap.js"
            ];
            programs = {
                rustfmt = {
                    enable = true;
                    edition = "2024";
                };
                alejandra = {
                    enable = true;
                    settings.indentation = "FourSpaces";
                };
                # Also the `.pragma library` JS, which prettier and biome can't parse.
                qmlformat = {
                    enable = true;
                    includes = ["*.qml" "*.js"];
                    # The browser extension, the Electron loader, the Marionette drivers, the probe extensions and the async Zen audit are web/Node JS: prettier.
                    excludes = ["browser/**" "electron/**" "tools/electron-theming-test/**" "tools/zen-theming-test/vimium.js" "tools/zen-theming-test/audit.js" "tools/zen-theming-test/marionette.js" "tools/zen-theming-test/scheme-ext/**" "tools/zen-theming-test/site-scheme.js" "tools/zen-theming-test/mm-probe/**"];
                };
                shfmt = {
                    enable = true;
                    indent_size = 4;
                    simplify = true;
                    includes = [
                        "*.sh"
                        "tools/dev"
                        "tools/kit-link"
                        "tools/workspace"
                        "tools/dev-apps"
                        "tools/hooks/*"
                        "tools/mangohud/spectra-mangohud"
                        "tools/nix-options/gen"
                    ];
                };
                taplo.enable = true;
                prettier = {
                    enable = true;
                    settings.tabWidth = 4;
                    includes = ["*.json" "*.yml" "*.yaml" "browser/**/*.js" "browser/**/*.mjs" "electron/*.js" "tools/electron-theming-test/*.cjs" "tools/zen-theming-test/vimium.js" "tools/zen-theming-test/audit.js" "tools/zen-theming-test/marionette.js" "tools/zen-theming-test/scheme-ext/**" "tools/zen-theming-test/site-scheme.js" "tools/zen-theming-test/mm-probe/**"];
                };
            };
        };
    };
}

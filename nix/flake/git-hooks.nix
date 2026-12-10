{inputs, ...}: {
    imports = [inputs.git-hooks.flakeModule];
    perSystem = {
        config,
        pkgs,
        ...
    }: let
        inherit (pkgs) lib;
        rustEnv = import ../rust-env.nix {inherit pkgs;};
        # The Rust hooks get the dev shell's toolchain and build env also when git
        # runs them outside it (a push from a plain terminal or an editor).
        withRust = pkgs.writeShellScript "with-rust" ''
            if [ -z "''${IN_NIX_SHELL-}" ]; then
                export PATH=${lib.makeBinPath rustEnv.tools}:$PATH
                export ${lib.concatStringsSep " " (lib.mapAttrsToList (k: v: "${k}=${lib.escapeShellArg v}") rustEnv.env)}
            fi
            exec "$@"
        '';
    in {
        # The text hooks on the whole tree, in the sandbox. The Rust hooks need
        # the network (cargo) and are covered by workspace-clippy and
        # workspace-tests; treefmt is its own check.
        checks.hooks = config.pre-commit.settings.run.overrideAttrs {
            SKIP = "clippy-changed,nix-options-sync,treefmt";
        };
        # The dev shell links the generated .pre-commit-config.yaml and installs the hook.
        pre-commit = {
            check.enable = false;
            settings = {
                # prek, but its hook skips a worktree without the generated
                # config instead of failing every commit there.
                package =
                    pkgs.writeShellScriptBin "prek" ''
                        if [ "''${1-}" = install ]; then
                            shift
                            exec ${pkgs.prek}/bin/prek install --allow-missing-config "$@"
                        fi
                        exec ${pkgs.prek}/bin/prek "$@"
                    ''
                    // {inherit (pkgs.prek) pname version;};
                excludes = [
                    "^docs/designs/mockups/"
                    "^nix/options/generated/"
                    "^docs/options\\.md$"
                    "\\.qsb$"
                    "^crates/[^/]+/tests/fixtures/"
                    "^tools/gallery/icons/"
                ];
                hooks = {
                    treefmt = {
                        enable = true;
                        settings.fail-on-change = true;
                    };
                    trim-trailing-whitespace = {
                        enable = true;
                        # Two trailing spaces are a line break in Markdown.
                        args = ["--markdown-linebreak-ext=md"];
                        stages = ["pre-commit"];
                        excludes = ["\\.lock$" "\\.patch$"]; # a patch's blank context lines are one space
                    };
                    end-of-file-fixer = {
                        enable = true;
                        excludes = ["\\.lock$"];
                    };
                    check-added-large-files = {
                        enable = true;
                        args = ["--maxkb=1024"];
                        stages = ["pre-commit"];
                    };
                    check-merge-conflicts.enable = true;
                    no-agent-files = {
                        enable = true;
                        name = "no .claude/ or target/";
                        language = "fail";
                        entry = "never commit .claude/ (agent worktrees, settings) or target/ (build output); unstage it";
                        files = "^(\\.claude/|target/|.*/target/)";
                    };
                    clippy-changed = {
                        enable = true;
                        name = "clippy -D warnings (changed crates)";
                        entry = "${withRust} tools/hooks/clippy-changed";
                        files = "(\\.rs|Cargo\\.toml|Cargo\\.lock)$";
                        pass_filenames = true;
                        require_serial = true;
                    };
                    # The shell writes every generated options file (tools/nix-options/gen).
                    nix-options-sync = {
                        enable = builtins.pathExists ../../tools/hooks/nix-options-sync;
                        name = "generated Nix options in sync (tools/nix-options/gen)";
                        entry = "${withRust} tools/hooks/nix-options-sync";
                        files = "(\\.rs$|^nix/options/generated/)";
                        pass_filenames = true;
                        require_serial = true;
                    };
                    clippy-workspace = {
                        enable = true;
                        name = "clippy -D warnings (workspace)";
                        entry = "${withRust} cargo clippy -q --workspace --all-targets -- -D warnings";
                        stages = ["pre-push"];
                        always_run = true;
                        pass_filenames = false;
                        require_serial = true;
                    };
                    cargo-test = {
                        enable = true;
                        name = "cargo test --workspace";
                        entry = "${withRust} cargo test -q --workspace";
                        stages = ["pre-push"];
                        always_run = true;
                        pass_filenames = false;
                        require_serial = true;
                    };
                    flake-eval = {
                        enable = true;
                        name = "nix flake check --no-build";
                        entry = "nix flake check --no-build";
                        stages = ["pre-push"];
                        always_run = true;
                        pass_filenames = false;
                    };
                };
            };
        };
    };
}

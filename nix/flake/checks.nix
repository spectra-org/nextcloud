{inputs, ...}: {
    # clippy and the tests in the sandbox, every package builds (`nix flake
    # check` alone only evaluates them), and the kit's tree checks on this repo
    # (qmldir, scroll views, sizes, imports, cross-repo pins; tools/arch-allow.txt).
    # This repo's own checks: the other files here.
    perSystem = {
        config,
        inputs',
        lib,
        pkgs,
        ...
    }: let
        lint =
            if inputs ? kit
            then inputs'.kit.packages.spectra-lint
            else config.packages.spectra-lint;
    in {
        checks =
            {
                workspace-clippy = config.packages.spectra-workspace.clippy;
                # The engine against a fake nextcloudcmd (/bin/sh), the server calls
                # against a fake Nextcloud on the sandbox's loopback.
                workspace-tests = config.packages.spectra-workspace.tests;
                # The service against a real Nextcloud (notify_push) and the real
                # nextcloudcmd, in a NixOS VM (needs KVM).
                vm-sync = import ../vm/sync.nix {
                    inherit pkgs;
                    inherit (config.packages) spectra-nextcloud;
                };
                # The account (Login Flow v2, a real keyring, sign out everywhere)
                # and Files' menu calls against a real Nextcloud over HTTPS.
                vm-ocs = import ../vm/ocs.nix {
                    inherit pkgs;
                    inherit (config.packages) spectra-nextcloud;
                };
                lint = pkgs.runCommand "spectra-lint-check" {} ''
                    ${lint}/bin/spectra-lint ${../..}
                    touch $out
                '';
            }
            // lib.mapAttrs' (n: lib.nameValuePair "package-${n}") config.packages;
    };
}

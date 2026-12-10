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
                # The kdeconnectd tests run against a fake on a dbus-daemon of their own.
                workspace-tests = config.packages.spectra-workspace.tests.overrideAttrs (o: {
                    nativeBuildInputs = (o.nativeBuildInputs or []) ++ [pkgs.dbus];
                });
                lint = pkgs.runCommand "spectra-lint-check" {} ''
                    ${lint}/bin/spectra-lint ${../..}
                    touch $out
                '';
            }
            // lib.mapAttrs' (n: lib.nameValuePair "package-${n}") config.packages;
    };
}

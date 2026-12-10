{
    inputs,
    lib,
    ...
}: {
    # Every binary from one cargo build, the other Spectra repos from the flake's
    # inputs; the packages copy theirs. _workspace-args.nix: this repo's extras.
    perSystem = {
        pkgs,
        inputs',
        ...
    }: let
        extra = lib.optionalAttrs (builtins.pathExists ./_workspace-args.nix) (import ./_workspace-args.nix {inherit pkgs inputs inputs';});
    in {
        packages.spectra-workspace = pkgs.callPackage ../workspace.nix ({
                craneLib = pkgs.callPackage ../crane.nix {craneSrc = inputs.crane;};
                spectraDeps = lib.genAttrs (import ../deps.nix) (n: inputs.${n});
            }
            // extra);
    };
}

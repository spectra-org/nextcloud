{
    description = "Spectra Nextcloud: folder sync (nextcloudcmd), the shared Nextcloud account and the calls Files uses, as a service, CLI and window (with or without the Spectra shell)";

    inputs = {
        nixpkgs.url = "github:NixOS/nixpkgs/nixos-unstable";
        flake-parts = {
            url = "github:hercules-ci/flake-parts";
            inputs.nixpkgs-lib.follows = "nixpkgs";
        };
        import-tree.url = "github:vic/import-tree";
        # Dependencies build once per Cargo.lock; a Rust edit rebuilds only our crates.
        crane.url = "github:ipetkov/crane";
        git-hooks = {
            url = "github:cachix/git-hooks.nix";
            inputs = {
                flake-compat.follows = "";
                nixpkgs.follows = "nixpkgs";
            };
        };
        treefmt-nix = {
            url = "github:numtide/treefmt-nix";
            inputs.nixpkgs.follows = "nixpkgs";
        };
        # The other Spectra repos, at their tags (tools/workspace overrides them).
        kit = {
            # Unreleased (174): the kit branch `nextcloud` until it is tagged; then
            # git+https://github.com/spectra-org/kit?ref=refs/tags/v<x.y.z>.
            url = "git+file:///home/jesse/Projects/Private/spectra-org/kit?ref=nextcloud";
            inputs = {
                nixpkgs.follows = "nixpkgs";
                flake-parts.follows = "flake-parts";
                import-tree.follows = "import-tree";
                crane.follows = "crane";
                git-hooks.follows = "git-hooks";
                treefmt-nix.follows = "treefmt-nix";
            };
        };
    };

    # One flake-parts module per concern under nix/flake/.
    outputs = inputs: inputs.flake-parts.lib.mkFlake {inherit inputs;} (inputs.import-tree ./nix/flake);
}

# The flake's inputs as flake.lock pins them, for what runs without the flake's
# `inputs`: the home-manager and NixOS modules build their packages with the
# consumer's pkgs (callPackage), and reach the kit's and the apps' files here.
# Through the flake the same revisions come from `inputs`, so both agree.
let
    lock = builtins.fromJSON (builtins.readFile ../flake.lock);
    node = name: lock.nodes.${lock.nodes.root.inputs.${name}};
in
    builtins.mapAttrs (name: _: (builtins.fetchTree (node name).locked).outPath) lock.nodes.root.inputs

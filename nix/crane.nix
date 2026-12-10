# crane's lib for these pkgs, with nixpkgs' own Rust toolchain.
# Named craneSrc, not `crane`: callPackage would fill that with pkgs.crane.
# Without it (the modules have no flake inputs) the same revision comes from flake.lock.
{
    pkgs,
    craneSrc ? (import ./sources.nix).crane,
}:
import craneSrc {inherit pkgs;}

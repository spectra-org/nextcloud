# Dev tasks: run `just` to list, `just <recipe>` to run.
# Inside the dev shell (direnv), or prefix with `nix develop -c`.
set shell := ["bash", "-uc"]

_default:
    @just --list

# Every Rust test.
test:
    cargo test --workspace

# clippy as CI runs it.
clippy:
    cargo clippy --workspace --all-targets -- -D warnings

# Format the tree (treefmt: rustfmt, alejandra, qmlformat, shfmt, taplo, prettier).
fmt:
    nix fmt

# The commit hooks on what this branch changed against master (before handing over).
check:
    prek run --from-ref master --to-ref HEAD

# Every flake check (builds the packages the checks need).
flake-check:
    nix flake check -L

# The other Spectra repos side by side and linked (clone, then link): tools/workspace.
workspace *args:
    tools/workspace {{args}}

# This repo's release: preview, apply [level], tag, bump <repo> <tag> (tools/release).
release *args:
    tools/release {{args}}

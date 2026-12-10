# Contributing

Spectra's contributing guide is the organization's: https://github.com/spectra-org/.github/blob/master/CONTRIBUTING.md (set up, how changes are decided, commits and pull requests).

For this repo:
- `nix develop` (or direnv) gives the toolchain and installs the git hooks; `nix develop -c cargo test --workspace`, `nix fmt`, `nix flake check` (what CI runs); `just` lists the common tasks.
- A change that spans repos (this one and the kit, or an app and the shell): `tools/workspace clone`, `tools/workspace link`, then build here against the other checkouts (`tools/workspace nix flake check`). Release the dependency first, then bump its tag here.
- Decisions live in the shell repo ([`docs/decisions/`](https://github.com/spectra-org/shell/tree/master/docs/decisions)); open one there for a behaviour or look change.
- Coding agents: `AGENTS.md` is your brief.

By contributing you agree that your contribution is licensed under GPL-3.0-only, like the project.

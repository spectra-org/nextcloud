# this repo: notes for agents
The brief for this repo; the project-wide rules follow at the end. Tier: experimental.

## Rules
- Its own optional app (shell decision 174): `crates/nextcloud-core` (`spectra-nextcloud-core`: model, config, protocol, conflict names, paths, launch; no runtime, no HTTP, no keyring), `crates/nextcloud-service` (`spectra-nextcloud`: the engine, the server calls, the account, the service, the CLI), `shell/` (the window), `nix/`. Spectra reaches it only through `spectra-nextcloud-core` and its socket; Files talks to it over the socket (117) and never holds the password.
- Kit only: Rust `spectra-rt`, `spectra-servicekit`, `spectra-accounts`, `spectra-secret`, `spectra-qsapp`; the QML kit by `links.txt`.
- **Never a browser or a window by itself (174, you):** the service only hands the login page to a client (`state.signin.url`); the window opens it on the user's press, `spectra-nextcloud login` because the user ran it. No account or a refused app password: state `signin` and at most one notification per session (its "Sign in" action opens the window, a click). Never from a timer, a run or a state change.
- **Never the client's journal** (`.sync_*.db`): its schema changes with updates. Per-file state comes from our watcher, the run's exit and log, conflict names and the server.
- **Never a password in argv or a log:** nextcloudcmd gets `NC_USER`/`NC_PASSWORD` in its environment (`engine/cmd.rs`, tested); `Job`, `Creds`, `Auth`, `ShareAction` keep it out of `Debug`.
- nextcloudcmd's log lines and exit codes are internal: only `engine/log.rs` (and its `fail`, `broken`: why a run failed) reads them, and anything it can't read degrades ("Syncing…", `failed`), never breaks a run. After a nextcloud-client update, check its `src/cmd/cmd.cpp` (exit codes), `src/common/utility.cpp` (conflict names) and the "Completed propagation" / "Could not complete propagation" lines, then run the `vm-sync` check.
- Every HTTP call goes through `http::Transport` (tests: the fake server in `src/tests/fake.rs`, real HTTP on 127.0.0.1).
- Config types derive `schemars::JsonSchema`; `nix/options/generated/nextcloud.nix` is written by the shell's generator once the shell knows `nextcloud`; until then keep it in step by hand with `crates/nextcloud-core/src/config.rs`.

## Gotchas
- The kit is pinned to its local branch `try` until it is tagged: `[patch]` in `Cargo.toml` (a git dependency on the local kit checkout; Nix swaps it for the input, `nix/workspace.nix`) and the flake input `kit`. Replace both with the tag (`tools/release bump kit <tag>`) and drop `local` in `nix/workspace.nix`.
- `tools/kit-link` (run by the dev shell) links `../kit`, which may be on another branch than the pin: for the window, link a checkout of the kit's `try` branch (`tools/kit-link <dir holding it as kit>`); the probe takes `KIT=<checkout>`.
- Our own runs write into the folders: changes seen during a run count only when the file is newer than the run's start (the run keeps the server's times).
- notify_push sends `notify_file` for our own uploads too: during a run and 5 s after it, it only moves one more run to the end of that time (never dropped: it may be a real change).
- `serve` waits on SIGTERM/SIGINT (not `Send`): tests run it on a thread of its own.
- The editor's qmlls runs outside the dev shell and takes its import paths (Qt, Quickshell) from `.qmlls.ini` (git-ignored), which the dev shell writes on entry: enter it (or `direnv reload`) after a `flake.lock` change, then restart qmlls.

## Live test
1. `nix develop -c cargo test --workspace` (the engine against a fake nextcloudcmd, the calls and notify_push against a fake Nextcloud, the service end to end).
   `nix build .#checks.x86_64-linux.vm-sync -L` (KVM, about 6 min) and `.#checks.x86_64-linux.vm-ocs` (about 2 min, HTTPS, Login Flow v2, the keyring, Files' calls): the service against a real Nextcloud with notify_push and the real nextcloudcmd in a VM (`docs/details.md`, "Checked against a real server").
2. `KIT=<kit checkout on try> nix develop -c tools/window-probe/run.sh <outdir>`: look at the PNGs.
3. Only with a throwaway Nextcloud (never the owner's server or folders), inside `tools/sandbox --net`: `SPECTRA_NEXTCLOUD_CONFIG=<test toml> spectra-nextcloud serve`, a folder pair in a temp dir, `login <throwaway server>` with a `password_file` account instead of the keyring.

## Project-wide rules
How the project works (decisions, looks, tooling, releases): https://github.com/spectra-org/shell/blob/master/AGENTS.md. The safety rules apply in every Spectra repo and are repeated there; above all: never contact the user's Nextcloud or any real server, never read or write their keyring, never touch their synced folders or their running Nextcloud client, live checks only inside `tools/sandbox`.

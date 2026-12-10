# Spectra Nextcloud: details

For contributors and for setups beyond the README: where the code is, the CLI, and what is not done yet. The decision is the shell's 174 ([shell: docs/decisions](https://github.com/spectra-org/shell/tree/master/docs/decisions)).

- `crates/nextcloud-core` (`spectra-nextcloud-core`): the model (folder pairs, per-path states, the account view), the config (`nextcloud.toml`), the protocol (`docs/protocol.md`), conflict names, paths and how to start the service. No runtime: what the shell's bar entry and Files build on.
- `crates/nextcloud-service` (`spectra-nextcloud`):
  - `src/engine/`: the actor (`mod.rs`), one run (`run.rs`), the nextcloudcmd port (`cmd.rs`), the log's best-effort reading (`log.rs`), the watcher (`watch.rs`, inotify via rustix), conflicts by name (`scan.rs`), per-path states (`files.rs`), a pair (`pair.rs`).
  - `src/nc/`: OCS (user, capabilities, shares, revoking the app password), WebDAV (file ids, share types, versions), activity; `src/http.rs` the HTTP port (ureq).
  - `src/push.rs`: notify_push's WebSocket. `src/account/`: the shared account, Login Flow v2, sign out everywhere. `src/store.rs`: folders added here and pauses. `src/trash.rs`: the home trash for a conflict's "keep".
  - `src/service/`: the socket service (state, `paths`, the menu's calls, the notification); `src/cli/`: the CLI and `app`.
  - Tests: `src/tests/fake.rs` (a fake Nextcloud on 127.0.0.1), a fake nextcloudcmd script in `src/engine/tests.rs`, the service end to end in `src/tests/service.rs`.
- `shell/`: the window (`nextcloud-app.qml`, `designs/minimal/nextcloud/`, `modules/nextcloud/`); `tools/window-probe/`: it off-screen.
- `nix/`: the package (nextcloudcmd from nixpkgs' `nextcloud-client`), the home-manager module (`programs.spectra.nextcloud`, a user unit started at login).

## CLI

`spectra-nextcloud help`: `serve`, `status [--json]`, `folders`, `watch`, `sync [folder]`, `pause [folder]`, `resume [folder]`, `add <remote> [local]`, `remove <folder>`, `login [server] [--this-app-only]`, `logout`, `app`, `quit`. A folder is its local path or name; none or `-`: all.

## Files

- `<state>/spectra/nextcloud/state.json`: folders added here, pauses set here.
- `<state>/spectra/nextcloud/runs/<pair>/`: nextcloudcmd's confdir per pair (and `unsynced.lst`); `exclude.lst`; `logs/<pair>.log`: the last run's log tail.
- `<state>/spectra/accounts.json`: the shared account (the kit's shared file); `<state>/spectra/nextcloud/accounts.json`: a sign-in kept to this app.
- `$XDG_CACHE_HOME/spectra/nextcloud/versions/`: copies of versions opened.

## Not yet

- The shell's bar entry (NB1), Files' emblems, menu, conflict view and Places (NF1, NC, NP1): other repos, on this protocol.
- Proven only against fakes: a real nextcloudcmd against a real server (exit codes, the "Completed propagation" line, reusing the GUI client's journal) and a real notify_push.

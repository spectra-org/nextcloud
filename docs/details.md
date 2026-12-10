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
- Not run for real: Login Flow v2 in a browser, the server calls behind Files' menu (shares, versions, activity) and "sign out everywhere" (only against the fake server); a full disk or quota (`no_space`); a case clash; huge files and chunked uploads; HTTPS (the VM's server is plain HTTP).

## Checked against a real server

`nix build .#checks.x86_64-linux.vm-sync` (`nix/vm/sync.nix`, about 2 minutes with KVM): one NixOS VM with Nextcloud 35 (Postgres, Redis, notify_push) and the service as a user with a `password_file` account and two folder pairs, nextcloud-client 35.0.4's nextcloudcmd. What it showed:

- First sync, uploads, server changes: by notify_push within about 2 s; without it by the poll (`poll_secs`).
- nextcloudcmd's log: under systemd Qt writes it to the journal unless `QT_FORCE_STDERR_LOGGING=1` (now set). A done file is `Completed propagation of "<path>" by … with status OCC::SyncFileItem::<Status>`, a failed one `Could not complete propagation of "<path>" … with status … and error: "…"` (qDebug quoting: `\\` and `\"` escaped).
- A conflict: `c1 (conflicted copy 2026-12-10 113843).txt` (no user in the name: the server does not ask for conflict uploads; the time is the local file's mtime), the server's version in place, exit code 0, the copy not uploaded (`… local copy renamed and not uploaded`). Keep mine uploads mine, keep theirs leaves the server's, keep both uploads `c3 (alice, 2026-12-10).txt`; no conflict copy reaches the server.
- A name the server refuses (`bad\name.txt`): status `FileNameInvalidOnServer`, the run exits 0, the file is in the folder's `errors`.
- Selective sync: `--unsyncedfolders` with `Raw/` keeps `/Photos/Raw` (and below) away. nextcloudcmd keeps the journal's old list when it gets none or an empty one, so the list always holds an entry no server folder can match.
- The journal: `.sync_` + the first 12 hex digits of MD5(`user@server:/remote`) + `.db`, the GUI client's rule (its `FolderDefinition::defaultJournalPath`); a folder another engine synced is taken over ("Sync with existing sync journal"), nothing downloaded again.
- Offline: nginx stopped gives `error` `offline`; PHP stopped behind nginx (502) too.
- A revoked app password (`occ user:auth-tokens:delete`): state `signin`, exactly one notification, no window, no browser, no more runs.

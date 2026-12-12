# Spectra Nextcloud: details

For contributors and for setups beyond the README: where the code is, the CLI, and what is not done yet. The decision is the shell's 174 ([shell: docs/decisions](https://github.com/spectra-org/shell/tree/master/docs/decisions)).

- `crates/nextcloud-core` (`spectra-nextcloud-core`): the model (folder pairs, per-path states, the account view), the config (`nextcloud.toml`), the protocol (`docs/protocol.md`), conflict names, paths and how to start the service. No runtime: what the shell's bar entry and Files build on.
- `crates/nextcloud-service` (`spectra-nextcloud`):
  - `src/engine/`: the actor (`mod.rs`), one run (`run.rs`), the nextcloudcmd port (`cmd.rs`), the log's best-effort reading (`log.rs`), the watcher (`watch.rs`, inotify via rustix), conflicts by name (`scan.rs`), per-path states (`files.rs`), a pair (`pair.rs`).
  - `src/nc/`: OCS (user, capabilities, shares, revoking the app password), WebDAV (file ids, share types, versions), activity; `src/http.rs` the HTTP port (ureq).
  - `src/push.rs`: notify_push's WebSocket. `src/account/`: the shared account, Login Flow v2, sign out everywhere. `src/store.rs`: folders added here, pauses, files and folders skipped here. `src/trash.rs`: the home trash for a conflict's "keep" and a skipped folder (hard links, `engine/skip.rs`); `src/service/skip.rs`: skip_folder, unskip_folder, skip_preview.
  - `src/service/`: the socket service (state, `paths`, the menu's calls, the notification); `src/cli/`: the CLI and `app`.
  - Tests: `src/tests/fake.rs` (a fake Nextcloud on 127.0.0.1), a fake nextcloudcmd script in `src/engine/tests.rs`, the service end to end in `src/tests/service.rs`.
- `shell/`: the window (`nextcloud-app.qml`, `designs/minimal/nextcloud/`, `modules/nextcloud/`); `tools/window-probe/`: it off-screen.
- `nix/`: the package (nextcloudcmd from nixpkgs' `nextcloud-client`), the home-manager module (`programs.spectra.nextcloud`, a user unit started at login).

## CLI

`spectra-nextcloud help`: `serve`, `status [--json]`, `folders`, `watch`, `sync [folder]`, `pause [folder]`, `resume [folder]`, `add <remote> [local]`, `remove <folder>`, `log <folder>`, `skip|unskip <folder> <path>` (a folder: one skipped already, a folder here or one the server lists; else a file the server can't deliver), `login [server] [--this-app-only]`, `logout`, `app`, `quit`. A folder is its local path or name; none or `-`: all.

## Files

- `<state>/spectra/nextcloud/state.json`: folders added here, pauses set here, files skipped here (`skipped`), subfolders skipped here (`skipped_folders`) and those whose copy still goes to the trash before the next run (`to_trash`, cleared by a good run).
- `<state>/spectra/nextcloud/runs/<pair>/`: nextcloudcmd's confdir per pair (and `unsynced.lst`); `exclude.lst` (`[sync] exclude`, given as `--exclude-anchored`: a plain `--exclude` list is keyed to its own folder, outside the pair, and never applies); `logs/<pair>.log`: the last run's log tail.
- `<state>/spectra/accounts.json`: the shared account (the kit's shared file); `<state>/spectra/nextcloud/accounts.json`: a sign-in kept to this app.
- `$XDG_CACHE_HOME/spectra/nextcloud/versions/`: copies of versions opened.

## Not yet

- The shell's bar entry (NB1), Files' emblems, menu, conflict view and Places (NF1, NC, NP1): other repos, on this protocol.
- Not run for real: a full disk or quota (`no_space`); a case clash on a case-insensitive file system (Linux file systems keep both names); Login Flow v2 in a real browser's JavaScript (the VM posts the same forms); `spectra-nextcloud login` (it opens a browser); the window against a real server.

## Checked against a real server

Two VM checks (KVM; `nix/vm/`: `server.nix` the machine, `common.py` the helpers, `nc-client.py` the socket and a scripted browser), each one NixOS VM with Nextcloud 35 (Postgres, Redis, notify_push), nextcloud-client 35.0.4's nextcloudcmd and the service as a user:

- `nix build .#checks.x86_64-linux.vm-sync` (`sync.nix`, about 4 minutes): plain HTTP, a `password_file` account, two folder pairs.
- `nix build .#checks.x86_64-linux.vm-ocs` (`ocs.nix`, about 2 minutes): HTTPS with a certificate of the VM's own CA (trusted by the system, as with a self-hosted CA), no account in the config, gnome-keyring unlocked.

What vm-sync showed:

- First sync, uploads, server changes: by notify_push within about 2 s; without it by the poll (`poll_secs`).
- nextcloudcmd's log: under systemd Qt writes it to the journal unless `QT_FORCE_STDERR_LOGGING=1` (now set). A done file is `Completed propagation of "<path>" by … with status OCC::SyncFileItem::<Status>`, a failed one `Could not complete propagation of "<path>" … with status … and error: "…"` (qDebug quoting: `\\` and `\"` escaped).
- A conflict: `c1 (conflicted copy 2026-12-10 113843).txt` (no user in the name: the server does not ask for conflict uploads; the time is the local file's mtime), the server's version in place, exit code 0, the copy not uploaded (`… local copy renamed and not uploaded`). Keep mine uploads mine, keep theirs leaves the server's, keep both uploads `c3 (alice, 2026-12-10).txt`; no conflict copy reaches the server.
- A name the server refuses (`bad\name.txt`): status `FileNameInvalidOnServer`, the run exits 0, the file is in the folder's `errors`.
- Selective sync: `--unsyncedfolders` with `Raw/` keeps `/Photos/Raw` (and below) away. nextcloudcmd keeps the journal's old list when it gets none or an empty one, so the list always holds an entry no server folder can match.
- A folder skipped from the app (`spectra-nextcloud skip ~/Photos Raw` while a file new here waits): `skip_preview` counts 3 files, 1 only here; the next run leaves the synced files in the home trash (`Trash/files/Raw/…`, `info/Raw.trashinfo`), deleted here by nextcloudcmd itself, the new file stays in the folder and is not uploaded, the server keeps everything; a later server file stays out; `unskip` downloads it all again and uploads the new file, nothing is deleted on the server.
- The journal: `.sync_` + the first 12 hex digits of MD5(`user@server:/remote`) + `.db`, the GUI client's rule (its `FolderDefinition::defaultJournalPath`); a folder another engine synced is taken over ("Sync with existing sync journal"), nothing downloaded again.
- Offline: nginx stopped gives `error` `offline`; PHP stopped behind nginx (502) too.
- A revoked app password (`occ user:auth-tokens:delete`): state `signin`, exactly one notification, no window, no browser, no more runs.
- 120 MB: uploaded chunked (`PropagateUploadFileNG`), downloaded whole; both checksums match.
- `A.txt` and `a.txt` on the server: both synced as they are (no case clash on a case-sensitive file system).
- Progress: 500 small files downloaded one by one; `progress.files_done` counts up while the run goes (from the "Completed propagation" lines); `files_total` stays empty (nextcloudcmd logs no total).
- notify_push during a run or within 5 s after it (our own uploads' echo time) moves one run to the end of that time; it used to be dropped, so a server change right after a run waited for the poll.

What vm-ocs showed:

- Login Flow v2 through the server's own pages (log in, Grant access): the app password lands in the keyring at `spectra/nextcloud` (never in `accounts.json`); the token is named "Spectra nextcloud" on the server. Before it: state `signin`, one notification, nothing opened.
- HTTPS with the system's CA: the service's calls and notify_push (wss) used to trust only Mozilla's roots and failed; they now take the system bundle (`SSL_CERT_FILE`, else the distributions' paths), as nextcloudcmd does.
- The internal link `https://nextcloud/f/<fileid>` opens the file in Files (`/apps/files/files/<id>?…openfile=true`).
- Share link: made once, the same on the next call, downloadable. Share options: a link with a password (public WebDAV refuses it without) and an expiry, the expiry changed, a share with bob (read only, he sees it), each removed.
- Versions: two older versions listed with the current one; a copy of the first opened from the cache; restoring it brings it back on the server and, by the next run, here.
- Activity: the file's changes and shares; with the app disabled the call says `available: false` and the account stops offering it (it used to keep `activity: true` until a restart).
- A folder added here (`~/Nextcloud/Projects`) syncs; removed, its files stay; a config pair can't be removed (`in_config`).
- The WebDAV address `davs://alice@nextcloud/remote.php/dav/files/alice/`.
- Sign out everywhere: the app password revoked on the server (WebDAV refuses it), gone from the keyring and from `accounts.json`, state `signin`, no notification, nothing opened.

# Spectra Nextcloud: details

For contributors and for setups beyond the README: where the code is, what it supports, switching from the desktop client, how it works now, the CLI, and what is not done yet. The decision is the shell's 174 ([shell: docs/decisions](https://github.com/spectra-org/shell/tree/master/docs/decisions)).

- `crates/nextcloud-core` (`spectra-nextcloud-core`): the model (folder pairs, per-path states, the account view), the config (`nextcloud.toml`), the protocol (`docs/protocol.md`), conflict names, paths and how to start the service. No runtime: what the shell's bar entry and Files build on.
- `crates/nextcloud-service` (`spectra-nextcloud`):
  - `src/engine/`: the actor (`mod.rs`), one run (`run.rs`), the nextcloudcmd port (`cmd.rs`), the log's best-effort reading (`log.rs`), the watcher (`watch.rs`, inotify via rustix), conflicts by name (`scan.rs`), per-path states (`files.rs`), a pair (`pair.rs`).
  - `src/nc/`: OCS (user, capabilities, shares, revoking the app password), WebDAV (file ids, share types, versions), activity; `src/http.rs` the HTTP port (ureq).
  - `src/push.rs`: notify_push's WebSocket. `src/account/`: the shared account, Login Flow v2, sign out everywhere. `src/store.rs`: folders added here, pauses, files and folders skipped here. `src/trash.rs`: the home trash for a conflict's "keep" and a skipped folder (hard links, `engine/skip.rs`); `src/service/skip.rs`: skip_folder, unskip_folder, skip_preview.
  - `src/service/`: the socket service (state, `paths`, the menu's calls, the notification); `src/cli/`: the CLI and `app`.
  - Tests: `src/tests/fake.rs` (a fake Nextcloud on 127.0.0.1), a fake nextcloudcmd script in `src/engine/tests.rs`, the service end to end in `src/tests/service.rs`.
- `shell/`: the window (`nextcloud-app.qml`, `designs/minimal/nextcloud/`, `modules/nextcloud/`); `tools/window-probe/`: it off-screen.
- `nix/`: the package (nextcloudcmd from nixpkgs' `nextcloud-client`), the home-manager module (`programs.spectra.nextcloud`, a user unit started at login).

## What it supports

| What | Supported |
| --- | --- |
| Sync | folder pairs from the config or added here, selective sync (`skip` in the config, or "Choose what to sync" in the window), excludes, hidden files, pause and resume, sync now |
| When | local changes (inotify, debounced), a timer, the server's notify_push when it has it |
| State | per folder and per file: synced, pending, syncing, conflict, error, shared |
| Account | Login Flow v2 (your server's page, an app password in the keyring) or a config's `password_file`; shared with the other apps or kept to this one; sign out everywhere |
| Server calls | share link and options (password, expiry, people), internal link, versions (list, restore, open a copy), activity, the WebDAV address for Places |
| Conflicts | found by the client's names; keep mine, theirs or both |

## A config example

```toml
[sync]
poll_secs = 300         # a run per folder this often even without changes
debounce_secs = 3       # local changes settle before a run
hidden = true           # sync dotfiles (nextcloudcmd -h)
exclude = ["*.tmp", ".~lock.*"]

[[sync.folders]]
local = "~/Documents"
remote = "/Documents"

[[sync.folders]]
local = "~/Videos"
remote = "/Videos"
paused = true

# Optional: the account from the config (sops-nix, agenix), locked in the app.
[account]
server = "https://cloud.example.org"
user = "alice"
password_file = "/run/secrets/nextcloud-app-password"
```

The login is never in the config otherwise: it lives in `<state>/spectra/accounts.json` (no secret) and the keyring.

## Switching from the Nextcloud client

1. Quit the Nextcloud desktop client and keep it from starting again (its autostart is `~/.config/autostart/Nextcloud.desktop`, written by the client itself). Never run two sync engines on the same folders.
2. Put the client's folder pairs into `[[sync.folders]]` (its "ignore hidden files" off is `hidden = true`).
3. Sign in once (`spectra-nextcloud login <server>`).

nextcloudcmd names its journal `.sync_<hash>.db` in the local folder from the same rule as the GUI client (an MD5 of `user@server:/remote folder`), so it takes over the client's journal and downloads nothing again (checked against a real server: `nix flake check`'s `vm-sync`). Write the server and remote folder exactly as the client has them (`https://cloud.example.org`, `/Documents`): another spelling is another journal. Without the journal, unchanged files are matched by size and time.

## How it works now

- `spectra-nextcloud serve` (the user unit `spectra-nextcloud`, started at login) runs one `nextcloudcmd --non-interactive --confdir <its own> [--unsyncedfolders f] [--exclude-anchored f] [-h] --path <remote> <local> <server>` per folder pair at a time, the login in `NC_USER`/`NC_PASSWORD` (never on the command line). Its own confdir: it never reads the GUI client's settings.
- A run starts at start, when a local change settled (inotify on every folder of the pair, `debounce_secs`), on the timer (`poll_secs`), when notify_push says a file changed (when the server has it), and on Sync now. A failed run retries after 30 s, doubling up to `poll_secs`.
- Per-file state is our own, never the client's journal: pending = changed here since the last good run (the watcher); syncing = those while a run goes; conflict = the client's conflict names after each run; error = files the run's log named in an error (a name the server refuses, say); shared = the server's shares after each good run. A change on the server shows only as the folder's pending (`remote_changed`) until the next run. Progress and per-file errors come from nextcloudcmd's log (on stderr, `QT_FORCE_STDERR_LOGGING`) as a best effort ("Syncing…" when it says nothing usable).
- Conflicts: a file changed on both sides becomes the server's version plus `name (conflicted copy yyyy-MM-dd hhmmss).ext` here (the time is the local file's); the run exits 0 and the folder shows `conflict`. The copy is not uploaded. Keep mine, theirs or both: the other side goes to the home trash, or the copy becomes `name (user, yyyy-MM-dd).ext`, which uploads.
- Selective sync (`skip`): the folders go to nextcloudcmd's `--unsyncedfolders`; a change runs the pair, and an un-skipped folder downloads.
- Choose what to sync (shell decision 180): subfolders skipped from the window, Files or `spectra-nextcloud skip <folder> <path>` sit in the app's state (`state.json`, never the config) and join the config's `skip` in the same list; a config skip shows locked ("Set in nextcloud.toml") and can't be synced from here (`in_config`). nextcloudcmd deletes a newly skipped folder's unchanged files itself, so before the run that applies the skip the service hard-links the folder's files into the home trash (one entry with its `.trashinfo`) and after it keeps there only what the run deleted: the copy is in the trash, files changed or new here stay in the folder, not synced (moving the folder away first would leave its records in nextcloudcmd's journal, and un-skipping would then delete it on the server). A trash on another file system fails the run with `trash` and deletes nothing. Un-skipping downloads it on the next run. vm-sync proves both on a real server.
- HTTPS: the system's CAs (a server with its own CA works once the system trusts it), as nextcloudcmd.
- A failed run asks the server who we are (OCS user): 401 is a refused app password (state `signin`, "Sign in again"); no answer or a 502-504 (PHP stopped behind the proxy, maintenance) is `offline` (a whole-run state, never from one file's 5xx); anything else is the run's error.
- A failed folder says why: its log is read into a kind and a reason in plain words (`engine/log/fail.rs`): the desktop client holding the journal (`other_client`: "Quit the Nextcloud desktop client, then Try again"; we never stop it), one file the server can't deliver (`server_file_broken`), permission, a full disk or quota, the sign-in, the certificate, the server; anything else is `failed` with the log's last error line. The window shows the reason with Try again, Show log (the last run's 200 lines, read only, `logs/<pair>.log`), Sign in, Skip this file, and Pause after 3 failures in a row; `spectra-nextcloud status` prints the same, `log <folder>` the log.
- One file the server can't deliver (its file cache lists it, its storage lacks the data: a 503, then "file doesn't seem to exist") aborts the run, even with exit 0. The same file twice in a row is skipped here for that pair (one notification, "Skipping <name>: the server can't deliver it"); skipped files sit in the app's state, go into the pair's selective-sync list as `<path>/` (an exact path; vm-sync breaks a file on a real server and skips and un-skips it), and are listed with Un-skip. A held journal makes nextcloudcmd wait (about 100 s) and log "database is locked": the running folder then shows the `other_client` reason as a warning (yellow, "Syncing · …"), also while the desktop client runs (its process name only); a run that still fails is the error `other_client`, also when that line has left the end of the run's log (nextcloudcmd logs on while it waits). `[sync] exclude` goes to nextcloudcmd as `--exclude-anchored` (a plain `--exclude` list is keyed to its own folder, outside the pair, and never applies): names and globs anywhere, paths with a `/` from the folder's root; vm-sync proves `*.tmp`, `Build/` and `/cache/*.bin` both ways. The reason carries the admin's repair, `occ files:scan <user> --path=…`.
- No account, or a refused app password: the state is `signin`, and one notification per session with a "Sign in" action (it opens the window). The browser opens only on the user's press in the window, or from `spectra-nextcloud login`, which the user ran.
- The account: the config's `[account]` is declared into the shared file at start (locked). A sign-in in the window keeps the app password in the keyring at `spectra/<name>` and the account in the shared file ("Let my other apps use this account", on by default), or this app's own (`nextcloud/<name>`). "Sign out everywhere" revokes the app password on the server and removes it; the apps using it ("Used by") are signed out too.
- Clients talk to it over `$XDG_RUNTIME_DIR/spectra-nextcloud.sock` (`docs/protocol.md`). The CLI starts it when none runs. Files follows the folders it lists (`paths`) and asks for the menu's calls; it never holds the password.
- The window (`spectra-nextcloud app`, `--page folders|accounts` to open it on one): Folders (each pair's state, pause, sync now, Choose what to sync (the pair's server tree, one level per expand, sizes from the server, checkboxes, config skips locked; Apply after one line on what it does: "Skips 1 folder (moves 16.6 GB here to the trash); 3 files changed here stay, not synced · downloads 4.2 GB"; a pair with skipped folders shows "2 folders not synced · Raw (config), Wallpapers ›", which opens it), Stop syncing for one added here; "Add folder…": a server folder picked from the server's folders, a path field that filters them, Down/Up and Enter to open one, then the folder here, `~/Nextcloud/<name>` by default; a folder that would sync twice is refused; the foot says the config pairs change only in `settings.sync.folders`) and Account (Server with the share box, waiting with "Open the page again", Done with the facts and "Used by"). `[window] decorations` (`auto`, `app`, `system`, `none`) sets the title bar: `auto` gives the window its own minimize, maximize and close at the end of the switch row on a floating desktop (KDE, GNOME) and nothing on a tiling one; the row moves the window.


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

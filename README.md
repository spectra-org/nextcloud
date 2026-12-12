# Spectra Nextcloud

Your Nextcloud folders synced without the desktop client's windows, and one Nextcloud account the other Spectra apps can use. The sync engine is Nextcloud's own (`nextcloudcmd`, the desktop client's libnextcloudsync with no UI); this app runs it when something changed and keeps the state, the account and the calls Files' Nextcloud menu needs. It never opens a browser or a window by itself. It works on its own or with the [Spectra shell](https://github.com/spectra-org/shell).

| What | Supported |
| --- | --- |
| Sync | folder pairs from the config or added here, selective sync (`skip` in the config, or "Choose what to sync" in the window), excludes, hidden files, pause and resume, sync now |
| When | local changes (inotify, debounced), a timer, the server's notify_push when it has it |
| State | per folder and per file: synced, pending, syncing, conflict, error, shared |
| Account | Login Flow v2 (your server's page, an app password in the keyring) or a config's `password_file`; shared with the other apps or kept to this one; sign out everywhere |
| Server calls | share link and options (password, expiry, people), internal link, versions (list, restore, open a copy), activity, the WebDAV address for Places |
| Conflicts | found by the client's names; keep mine, theirs or both |

## Install

```nix
# flake.nix
inputs.spectra-nextcloud.url = "github:spectra-org/nextcloud";

# home-manager
imports = [ inputs.spectra-nextcloud.homeManagerModules.default ];
programs.spectra.nextcloud = {
  enable = true;
  settings.sync.folders = [
    { local = "~/Documents"; remote = "/Documents"; }
    { local = "~/Pictures"; remote = "/Photos"; skip = [ "/Photos/Raw" ]; }
  ];
};
```

Then `spectra-nextcloud login https://cloud.example.org` (or the window's Account page), `spectra-nextcloud status`.

Settings go under `programs.spectra.nextcloud.settings` or in `~/.config/spectra/nextcloud.toml`:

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
- One file the server can't deliver (its file cache lists it, its storage lacks the data: a 503, then "file doesn't seem to exist") aborts the run, even with exit 0. The same file twice in a row is skipped here for that pair (one notification, "Skipping <name>: the server can't deliver it"); skipped files sit in the app's state, go into the pair's selective-sync list as `<path>/` (an exact path; vm-sync breaks a file on a real server and skips and un-skips it), and are listed with Un-skip. A held journal makes nextcloudcmd wait (about 100 s) and log "database is locked": the running folder then shows the `other_client` reason as a warning (yellow, "Syncing · …"), also while the desktop client runs (its process name only); a run that still fails is the error `other_client`. `[sync] exclude` goes to nextcloudcmd as `--exclude-anchored` (a plain `--exclude` list is keyed to its own folder, outside the pair, and never applies): names and globs anywhere, paths with a `/` from the folder's root; vm-sync proves `*.tmp`, `Build/` and `/cache/*.bin` both ways. The reason carries the admin's repair, `occ files:scan <user> --path=…`.
- No account, or a refused app password: the state is `signin`, and one notification per session with a "Sign in" action (it opens the window). The browser opens only on the user's press in the window, or from `spectra-nextcloud login`, which the user ran.
- The account: the config's `[account]` is declared into the shared file at start (locked). A sign-in in the window keeps the app password in the keyring at `spectra/<name>` and the account in the shared file ("Let my other apps use this account", on by default), or this app's own (`nextcloud/<name>`). "Sign out everywhere" revokes the app password on the server and removes it; the apps using it ("Used by") are signed out too.
- Clients talk to it over `$XDG_RUNTIME_DIR/spectra-nextcloud.sock` (`docs/protocol.md`). The CLI starts it when none runs. Files follows the folders it lists (`paths`) and asks for the menu's calls; it never holds the password.
- The window (`spectra-nextcloud app`, `--page folders|accounts` to open it on one): Folders (each pair's state, pause, sync now, Choose what to sync (the pair's server tree, one level per expand, sizes from the server, checkboxes, config skips locked; Apply after one line on what it does: "Skips 1 folder (moves 16.6 GB here to the trash); 3 files changed here stay, not synced · downloads 4.2 GB"; a pair with skipped folders shows "2 folders not synced · Raw (config), Wallpapers ›", which opens it), Stop syncing for one added here; "Add folder…": a server folder picked from the server's folders, a path field that filters them, Down/Up and Enter to open one, then the folder here, `~/Nextcloud/<name>` by default; a folder that would sync twice is refused; the foot says the config pairs change only in `settings.sync.folders`) and Account (Server with the share box, waiting with "Open the page again", Done with the facts and "Used by").

## Licence

GPL-3.0-only (`LICENSE`). Shared code comes from the [kit](https://github.com/spectra-org/kit). nextcloudcmd is Nextcloud's (GPL-2.0-or-later), run as a separate program; no Nextcloud code is in this repo.

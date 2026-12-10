# Nextcloud service protocol (v1)

Line JSON over `$XDG_RUNTIME_DIR/spectra-nextcloud.sock` (or `<SPECTRA_SOCKET>-nextcloud`); every message an object with a `type`. Types: `crates/nextcloud-core/src/protocol.rs` and `model.rs`. Clients: the window (`app`), the CLI, the shell's bar entry, Files. No client ever gets the app password.

## On connect

The service sends `hello` (`version` 1, `pid`, `build`), then `state`. A client may answer `hello` with `client` (its name, for the log).

## `state`, pushed whole after `hello` and on every change

```json
{"type": "state", "state": {
  "state": "syncing",
  "enabled": true,
  "account": {"name": "nextcloud", "kind": "nextcloud", "url": "https://cloud.example.org", "host": "cloud.example.org",
              "source": "app", "locked": [], "managed_by": "", "login": "ok", "status": "ok", "error": null, "auth": "device",
              "user": "alice", "display_name": "Alice Example", "used_by": ["calendar"], "shared": true,
              "push": true, "activity": true, "version": "32.0.1", "quota_used": 40802189312, "quota_total": 107374182400},
  "signin": {"account": "nextcloud", "step": "browser", "url": "https://cloud.example.org/login/v2/flow/…"},
  "folders": [{"id": "/home/alice/Documents", "name": "Documents", "local": "~/Documents", "remote": "/Documents",
               "source": "config", "state": "syncing", "paused": false, "last_sync": 1796895600,
               "progress": {"files_done": 12}, "pending": 0, "remote_changed": false,
               "conflicts": ["budget (conflicted copy 2026-12-10 101512).ods"], "errors": ["scan:aux.pdf"]}]
}}
```

- `state` (the whole sync, for the bar) and each folder's `state`: `idle`, `paused`, `pending`, `syncing`, `conflict`, `error`, `signin` (worst last). The top one is the worst unpaused folder's, `signin` while no login works.
- `account` (absent: none): the accounts kit's account view (`login`: `ok`, `needed`, `expired`; `status`: `connecting`, `ok`, `keyring` while the keyring is locked; `auth`: `device` for a sign-in kept in the keyring, `file` for a config's `password_file`) plus what the server told. `shared`: the shared account (`<state>/spectra/accounts.json`), else this app's own sign-in.
- `signin` (absent: none running): the kit's sign-in steps (`checking`, `browser` with `url`, `done`, `error` with `error`). The client opens `url` only when the user pressed Continue or "Open the page again"; the service never opens anything.
- A folder: `id` (the local folder, absolute: the folder's name in every command), `source` (`config` or `app`: "added here"), `last_sync` (the end of the last good run, Unix seconds), `error` (`offline`, `failed`, `no_space`, `no_client`, `local_missing`), `progress` (only while a run goes; from nextcloudcmd's log as a best effort, absent when unknown: show "Syncing…"), `pending` (files changed here since the last good run), `remote_changed` (the server said something changed: the whole folder is pending until the next run), `conflicts` and `errors` (paths relative to the folder).

## Commands

Each carries a `seq`; the answer brings it back. `done` has `error` (a kind) when it failed.

| Command | Fields | Answer |
| --- | --- | --- |
| `status` | | `state` |
| `sync_now`, `pause`, `resume` | `folder` (an id; absent: all) | `done` |
| `paths` | `dirs`: local folders to follow (replaces the ones before; `[]` stops) | a `paths` per folder, then `done`; later a `paths` whenever one changes |
| `share_link` | `path` or `remote` | `link` (the existing public link, else a new read-only one) |
| `share_options` | `path` or `remote`, `action` | `shares` (after the action) |
| `internal_link` | `path` or `remote` | `link` (`<server>/f/<fileid>`) |
| `versions` | `path` or `remote`, `action` | `versions` (list), `done` (restore), `file` (open) |
| `activity` | `path` or `remote` | `activity` |
| `resolve_conflict` | `path` (the copy or the file), `keep`: `mine`, `theirs`, `both` | `done` |
| `add_folder` | `remote`, `local` (default `~/Nextcloud/<name>`) | `done` |
| `remove_folder` | `folder` (added here only; else `in_config`) | `done` |
| `subfolders` | `remote` (a server folder; empty: the root) | `subfolders`: `remote`, `names` (its folders, sorted without case) |
| `browse_url` | | `link` (`davs://user@host/remote.php/dav/files/user/`) |
| `account_add` | `form`: `url`, `share` (default true) | `done`; the sign-in shows in `state.signin` |
| `account_login` | | `done` (signs the account in again) |
| `account_cancel` | | `done` |
| `account_logout` | | `done` (sign out everywhere: revoked on the server, out of the keyring and the file) |
| `quit` | | every client gets `bye` |

- `path`: a local path inside a folder pair (`not_synced` otherwise); `remote`: a path on the server from the user's root (`/Archive`), for Places (NP1).
- `share_options` `action` (`do`): `list`; `create_link` (`password`, `expires` `YYYY-MM-DD`); `update` (`id`, `password` and/or `expires`; `""` removes); `add_user` (`user`, `edit`); `remove` (`id`).
- `versions` `action` (`do`): `list`; `restore` (`id`; the next run brings it here); `open` (`id`; the copy is written to `$XDG_CACHE_HOME/spectra/nextcloud/versions/`, answered `file` with its `path`; the client opens it).
- Errors: `signin` (no working login), `not_synced`, `no_folder`, `offline`, `auth`, `not_found`, `server`, `no_conflict`, `trash`, `rename`, `overlap`, `bad_path`, `in_config`, `not_keyring`, `no_account`, `bad_url`, `store`, `keyring`.

## Answers

```json
{"type": "paths", "dir": "/home/alice/Documents", "folder": "/home/alice/Documents",
 "entries": [{"name": "Notes", "state": "syncing", "shared": false}, {"name": "report-2026.odt", "state": "synced", "shared": true}]}
{"type": "link", "seq": 3, "url": "https://cloud.example.org/s/Xk3…"}
{"type": "subfolders", "seq": 4, "remote": "/Photos", "names": ["2025", "2026", "Screenshots"]}
{"type": "shares", "seq": 5, "shares": [{"id": "12", "kind": "link", "url": "…", "permissions": 1, "expires": "2027-01-10", "password": false},
                                        {"id": "13", "kind": "user", "with": "bob", "with_name": "Bob Example", "permissions": 31, "password": false}]}
{"type": "versions", "seq": 7, "versions": [{"id": "", "mtime": 1796895600, "size": 88, "current": true},
                                            {"id": "1796890320", "mtime": 1796890320, "size": 86, "author": "bob", "current": false}]}
{"type": "activity", "seq": 8, "available": true, "items": [{"id": 7, "kind": "file_changed", "subject": "Bob changed report.odt", "user": "bob", "time": "2026-12-10T08:12:00+00:00"}]}
{"type": "file", "seq": 9, "path": "/home/alice/.cache/spectra/nextcloud/versions/report (1796890320).odt"}
```

- `paths`: only the entries that are not plainly synced (the rest: `synced`). `state` per entry: `synced`, `pending`, `syncing`, `error`, `conflict`; a folder takes the worst inside it. `shared` sits beside the state (a file can be shared and pending). `folder` is empty for a folder in no pair (then no entries).
- `activity` `available: false`: the server has no activity app (hide the item; `state.account.activity` says so before asking).

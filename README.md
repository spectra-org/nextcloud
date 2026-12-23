# Spectra Nextcloud

Your Nextcloud folders synced on Linux, without the desktop client's windows.

## Features

- Nextcloud's own sync engine (`nextcloudcmd`), run when something changed: local edits, a timer, or the server's notify_push.
- Selective sync, excludes, pause and resume, conflicts resolved with keep mine, theirs or both.
- Per-file states, share links, versions and activity for [Spectra Files](https://github.com/spectra-org/files).
- One Nextcloud account the other Spectra apps can share. The password stays in the keyring.
- Never opens a browser or a window by itself.

Works on its own or with the [Spectra shell](https://github.com/spectra-org/shell).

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
  ];
};
```

## Usage

```sh
spectra-nextcloud login https://cloud.example.org   # or the window's Account page
spectra-nextcloud status
spectra-nextcloud app
```

Coming from the desktop client: quit it and remove its autostart, copy its folder pairs exactly as the client has them, and sign in. The existing sync journal is reused, so nothing downloads again. Steps: [`docs/details.md`](docs/details.md#switching-from-the-nextcloud-client).

## Configuration

Settings go in `programs.spectra.nextcloud.settings` or `~/.config/spectra/nextcloud.toml`. An example, the CLI and how it works: [`docs/details.md`](docs/details.md).

## Development

```sh
nix develop -c cargo test --workspace
nix flake check   # includes a VM check against a real Nextcloud
```

## License

GPL-3.0-only. Shared code comes from the [kit](https://github.com/spectra-org/kit). nextcloudcmd is Nextcloud's (GPL-2.0-or-later) and runs as a separate program.

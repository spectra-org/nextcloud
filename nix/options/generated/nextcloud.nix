# Generated from Spectra's Rust config types (107). Do not edit by hand:
# run spectra-org/shell/tools/nix-options/gen (the test spectra-org/shell/crates/spectra/tests/nix_options.rs
# fails while this file and the Rust types differ).
{ lib, o }:
let
  t = lib.types;
  d.Account = t.submodule { options = {
    name = o.opt { type = t.str; description = "The shared account's name (other apps refer to it by it)."; rust = "nextcloud"; };
    password_file = o.opt { type = t.str; description = "A file holding the app password (sops-nix, agenix); without it the\npassword is signed in once in the app and kept in the keyring."; };
    server = o.req { type = t.str; description = "The server's address, `https://cloud.example.org`."; };
    user = o.req { type = t.str; description = "The login name."; };
  }; };
  d.Decorations = t.enum [ "auto" "app" "system" "none" ];
  d.Folder = t.submodule { options = {
    local = o.opt { type = t.str; description = "The local folder (`~/Documents`)."; rust = ""; };
    paused = o.opt { type = t.bool; description = "Not synced until resumed (`spectra-nextcloud resume`)."; rust = false; };
    remote = o.opt { type = t.str; description = "The folder on the server (`/Documents`)."; rust = ""; };
    skip = o.opt { type = (t.listOf t.str); description = "Server folders not synced (selective sync), as server paths\n(`/Photos/Raw`) or relative to `remote` (`Raw`)."; rust = [ ]; };
  }; };
  d.Window = t.submodule { options = {
    decorations = o.opt { type = d.Decorations; description = "The window's title bar and buttons (`auto`: its own buttons on a\nfloating desktop, none on a tiling one)."; rust = "auto"; };
  }; };
  d.Sync = t.submodule { options = {
    debounce_secs = o.opt { type = (t.ints.between 0 600); description = "Local changes settle this long before a run."; rust = 3; };
    enable = o.opt { type = t.bool; description = "Sync the folders (off: only the account and the calls Files uses)."; rust = true; };
    exclude = o.opt { type = (t.listOf t.str); description = "Never synced, either way (Nextcloud's exclude syntax): a name or glob\nanywhere (`*.tmp`, `.~lock.*`); with a `/`, a path from the folder's\nroot (`Build/`, `cache/*.bin`); a trailing `/` matches folders only."; rust = [ ]; };
    folders = o.opt { type = (t.listOf d.Folder); rust = [ ]; };
    hidden = o.opt { type = t.bool; description = "Sync hidden files (dotfiles; nextcloudcmd `-h`)."; rust = false; };
    poll_secs = o.opt { type = (t.ints.between 30 86400); description = "A run per folder this often even without changes (server changes when\nthe server has no notify_push)."; rust = 300; };
  }; };
in
{
  account = o.opt { type = d.Account; description = "`[account]`: the shared Nextcloud account, declared by the config (106's\nmanaged accounts: locked in the app). Without it the account is signed in\nfrom the app's window (Login Flow v2)."; };
  enable = o.opt { type = t.bool; description = "Use the Nextcloud app (on where it is installed unless set)."; rust = true; };
  sync = o.opt { type = d.Sync; description = "`[sync]`: folder sync with nextcloudcmd."; rust = { debounce_secs = 3; enable = true; exclude = [ ]; folders = [ ]; hidden = false; poll_secs = 300; }; };
  window = o.opt { type = d.Window; description = "`[window]`: the Nextcloud window."; rust = { decorations = "auto"; }; };
}

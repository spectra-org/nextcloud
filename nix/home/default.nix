# programs.spectra.nextcloud: Nextcloud folder sync and the shared account,
# with or without the shell. The service runs from login on (a sync must
# not wait for the window); it never opens a browser or a window itself.
{
    config,
    lib,
    ...
}: let
    app = import ((import ../sources.nix).kit + "/nix/modules/lib/app.nix") {
        name = "nextcloud";
        file = "nextcloud.toml";
        package = ../package.nix;
        options = ../options/generated/nextcloud.nix;
        example = ''
            {
              sync.folders = [
                { local = "~/Documents"; remote = "/Documents"; }
                { local = "~/Pictures"; remote = "/Photos"; skip = [ "/Photos/Raw" ]; }
              ];
            }'';
        what = ''
            the Nextcloud app: spectra-nextcloud, folder sync with nextcloudcmd
            and the shared Nextcloud account (with or without the shell)'';
        unit = cfg: {
            description = "Spectra Nextcloud (folder sync)";
            exec = "${cfg.package}/bin/spectra-nextcloud serve";
            atLogin = true;
        };
    };
    cfg = config.programs.spectra.nextcloud;
in {
    imports = [app];
    config = lib.mkIf cfg.enable {
        # Two engines on one folder corrupt nothing but race: say so.
        warnings =
            lib.optional (config.services.nextcloud-client.enable or false)
            "programs.spectra.nextcloud: services.nextcloud-client is on too; stop the Nextcloud client before syncing the same folders with both.";
    };
}

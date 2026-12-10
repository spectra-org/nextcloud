# The VM checks' machine: Nextcloud 35 (Postgres, Redis, notify_push) at
# `nextcloud` on itself, and the user alice who runs the service. `https`:
# behind nginx with a certificate of a CA made here, trusted by the system
# (as a self-hosted server with its own CA).
{
    pkgs,
    spectra-nextcloud,
    https ? false,
    extraPackages ? [],
}: let
    client = pkgs.writeScriptBin "nc-client" ''
        #!${pkgs.python3}/bin/python3
        ${builtins.readFile ./nc-client.py}
    '';
    notifyd = pkgs.writeScriptBin "fake-notifyd" ''
        #!${pkgs.python3.withPackages (ps: [ps.dbus-next])}/bin/python3
        ${builtins.readFile ./fake-notifyd.py}
    '';
    certs = pkgs.runCommand "vm-certs" {nativeBuildInputs = [pkgs.openssl];} ''
        mkdir $out && cd $out
        openssl req -x509 -newkey ec -pkeyopt ec_paramgen_curve:P-256 -nodes -days 3650 \
          -keyout ca.key -out ca.crt -subj /CN=spectra-vm-ca \
          -addext basicConstraints=critical,CA:TRUE -addext keyUsage=critical,keyCertSign,cRLSign
        openssl req -newkey ec -pkeyopt ec_paramgen_curve:P-256 -nodes \
          -keyout server.key -out server.csr -subj /CN=nextcloud
        printf 'subjectAltName=DNS:nextcloud\nbasicConstraints=CA:FALSE\nextendedKeyUsage=serverAuth\n' > ext
        openssl x509 -req -in server.csr -CA ca.crt -CAkey ca.key -CAcreateserial \
          -days 3650 -extfile ext -out server.crt
    '';
in
    {lib, ...}: {
        virtualisation = {
            memorySize = 3072;
            cores = 2;
            diskSize = 4096;
        };
        users.users.alice = {
            isNormalUser = true;
            uid = 1000;
            linger = true;
        };
        services.nextcloud = {
            enable = true;
            package = pkgs.nextcloud35;
            hostName = "nextcloud";
            inherit https;
            config.dbtype = "pgsql";
            database.createLocally = true;
            configureRedis = true;
            # notify_push needs Postgres or MariaDB and Redis.
            notify_push = {
                enable = true;
                bendDomainToLocalhost = true;
                logLevel = "debug";
            };
            # No sample files for new users.
            settings.skeletondirectory = "";
        };
        services.nginx.virtualHosts.nextcloud = lib.mkIf https {
            forceSSL = true;
            sslCertificate = "${certs}/server.crt";
            sslCertificateKey = "${certs}/server.key";
        };
        security.pki.certificateFiles = lib.mkIf https ["${certs}/ca.crt"];
        # notify_push reaches Nextcloud over https too.
        systemd.services.nextcloud-notify_push.environment.SSL_CERT_FILE = "/etc/ssl/certs/ca-certificates.crt";
        environment.etc."vm-ca.crt".source = "${certs}/ca.crt";
        environment.systemPackages = [spectra-nextcloud pkgs.nextcloud-client client notifyd pkgs.curl] ++ extraPackages;
    }

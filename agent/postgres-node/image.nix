{ pkgs, major }:

let
  inherit (pkgs) lib;
  trustedExtensions = [ "vector" "postgis" "postgis_raster" "postgis_topology" ];
  postgresUid = 999;

  trusted = extension: pkgs.runCommand extension.name { nativeBuildInputs = [ pkgs.removeReferencesTo ]; } ''
    cp -r ${extension} $out
    chmod -R u+w $out
    find $out -type f -exec sed -i "s|${extension}|$out|g" {} +
    { grep -rhoaE '/nix/store/[a-z0-9]{32}-([A-Za-z0-9.+_-]*-dev|clang-wrapper[A-Za-z0-9.+_-]*)' $out || true; } | sort -u | while read -r reference; do
      find $out -type f -exec remove-references-to -t "$reference" {} +
    done
    for name in ${lib.concatStringsSep " " trustedExtensions}; do
      control="$out/share/postgresql/extension/$name.control"
      if [ -f "$control" ] && ! grep -q '^trusted' "$control"; then
        echo 'trusted = true' >> "$control"
      fi
    done
  '';

  postgresql = pkgs."postgresql_${major}".withPackages (extensions: [
    (trusted extensions.pgvector)
    (trusted extensions.postgis)
  ]);

  patroni = pkgs.patroni.overridePythonAttrs {
    dependencies = with pkgs.python3Packages; [
      click
      dnspython
      prettytable
      psutil
      psycopg2
      python-dateutil
      python-etcd
      pyyaml
      urllib3
    ];
    doCheck = false;
  };

  accounts = pkgs.runCommand "csfx-postgres-accounts" { } ''
    mkdir -p $out/etc
    cat > $out/etc/passwd <<PASSWD
    root:x:0:0:root:/root:/bin/sh
    postgres:x:${toString postgresUid}:${toString postgresUid}:PostgreSQL:/var/lib/postgresql:/bin/sh
    PASSWD
    cat > $out/etc/group <<GROUP
    root:x:0:
    postgres:x:${toString postgresUid}:
    GROUP
    echo 'hosts: files dns' > $out/etc/nsswitch.conf
  '';

  commands = pkgs.runCommand "csfx-db" { } ''
    mkdir -p $out/usr/bin $out/usr/local/bin $out/usr/local/lib/csfx $out/usr/lib/postgresql
    cp -r ${./csfx_database} $out/usr/local/lib/csfx/csfx_database
    install -m 0755 ${./csfx-db} $out/usr/local/bin/csfx-db
    ln -s ${pkgs.python3.withPackages (python: [ python.psycopg2 ])}/bin/python3 $out/usr/bin/python3
    ln -s ${postgresql} $out/usr/lib/postgresql/${major}
  '';
in
pkgs.dockerTools.buildLayeredImage {
  name = "csfx-postgres-node";
  tag = "pg${major}";
  maxLayers = 30;

  contents = [
    accounts
    commands
    postgresql
    pkgs.bashInteractive
    pkgs.cacert
    pkgs.coreutils
    pkgs.etcd_3_5
    pkgs.haproxy
    patroni
    pkgs.pgbackrest
    (pkgs.pgbouncer.override { systemd = pkgs.systemdLibs; })
  ];

  fakeRootCommands = ''
    mkdir -p tmp root run/postgresql proc dev sys var/lib/postgresql
    ln -s ../run var/run
    chmod 1777 tmp
    chown -R ${toString postgresUid}:${toString postgresUid} run/postgresql var/lib/postgresql
  '';

  config = {
    Entrypoint = [ "/usr/local/bin/csfx-db" "run-node" ];
    Env = [
      "PATH=/usr/local/bin:/usr/bin:/bin:/sbin"
      "PG_MAJOR=${major}"
      "LANG=C.UTF-8"
      "SSL_CERT_FILE=/etc/ssl/certs/ca-bundle.crt"
    ];
  };
}

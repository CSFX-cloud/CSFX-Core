ARG POSTGRES_MAJOR=17
FROM postgres:${POSTGRES_MAJOR}-bookworm

RUN set -eu; \
    apt-get update; \
    mkdir -p /etc/postgresql-common; \
    apt-get install -y --no-install-recommends \
        ca-certificates etcd-server haproxy patroni pgbackrest pgbouncer python3-psycopg2 \
        "postgresql-$PG_MAJOR-pgvector" "postgresql-$PG_MAJOR-postgis-3"; \
    rm -rf /var/lib/apt/lists/*; \
    for extension in vector postgis postgis_raster postgis_topology fuzzystrmatch; do \
        control="/usr/share/postgresql/$PG_MAJOR/extension/$extension.control"; \
        grep -q '^trusted' "$control" || echo 'trusted = true' >> "$control"; \
    done

COPY csfx_database /usr/local/lib/csfx/csfx_database
COPY --chmod=0755 csfx-db /usr/local/bin/csfx-db

ENTRYPOINT ["/usr/local/bin/csfx-db", "run-node"]
CMD []

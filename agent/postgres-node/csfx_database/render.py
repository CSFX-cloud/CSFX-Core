import hashlib
import json

from . import settings as paths
from .settings import Settings

REPLICATION_USER = "csfx_replication"
REWIND_USER = "csfx_rewind"
ARCHIVE_PUSH_TIMEOUT_SECONDS = 10
MAX_CONNECTIONS = 200
MAX_REPLICA_LAG_BYTES = 16 * 1024 * 1024
CLI = "/usr/local/bin/csfx-db"


def tuning(memory_mb: int) -> dict[str, str]:
    return {
        "shared_buffers": f"{memory_mb // 4}MB",
        "effective_cache_size": f"{memory_mb * 3 // 4}MB",
        "maintenance_work_mem": f"{min(max(memory_mb // 16, 64), 2048)}MB",
        "work_mem": f"{max(memory_mb // (MAX_CONNECTIONS * 2), 4)}MB",
        "random_page_cost": "1.1",
        "effective_io_concurrency": "200",
        "dynamic_shared_memory_type": "mmap",
    }


def server_parameters(settings: Settings) -> dict[str, str]:
    archive = f"pgbackrest --config={paths.BACKUP_FILE} --stanza={paths.STANZA} archive-push %p"
    return {
        **tuning(settings.memory_mb),
        "ssl": "on",
        "ssl_ca_file": str(paths.CA_FILE),
        "ssl_cert_file": str(paths.SERVER_FILE),
        "ssl_key_file": str(paths.SERVER_FILE),
        "ssl_min_protocol_version": "TLSv1.2",
        "password_encryption": "scram-sha-256",
        "shared_preload_libraries": "pg_stat_statements",
        "track_io_timing": "on",
        "archive_mode": "on",
        "archive_command": archive if settings.backups_enabled else "/bin/true",
        "archive_timeout": "60s",
        "unix_socket_directories": str(paths.SOCKETS),
    }


def shared_configuration(settings: Settings) -> dict:
    return {
        "ttl": 20,
        "loop_wait": 5,
        "retry_timeout": 7,
        "maximum_lag_on_failover": MAX_REPLICA_LAG_BYTES,
        "synchronous_mode": settings.synchronous,
        "postgresql": {
            "use_pg_rewind": True,
            "use_slots": True,
            "parameters": {
                "max_connections": MAX_CONNECTIONS,
                "max_worker_processes": 16,
                "max_wal_senders": 12,
                "max_replication_slots": 12,
                "wal_level": "logical",
                "wal_log_hints": "on",
                "hot_standby": "on",
                "wal_keep_size": "512MB",
                "max_slot_wal_keep_size": f"{max(settings.disk_gb // 5, 1)}GB",
            },
        },
    }


def bootstrap(settings: Settings) -> dict:
    result = {
        "dcs": shared_configuration(settings),
        "initdb": [{"encoding": "UTF8"}, {"locale": "C.UTF-8"}, "data-checksums"],
        "post_init": f"{CLI} initialise",
    }
    if settings.restore_bucket:
        result["method"] = "pgbackrest"
        result["pgbackrest"] = {
            "command": f"{CLI} restore",
            "keep_existing_recovery_conf": True,
            "no_params": True,
        }
    return result


def access_rules(settings: Settings) -> list[str]:
    return [
        f"local all {paths.SUPERUSER} peer map=csfx",
        f"local all {settings.owner} peer map=csfx",
        "local all all scram-sha-256",
        f"hostssl replication {REPLICATION_USER} all scram-sha-256 clientcert=verify-ca",
        f"hostssl all {REWIND_USER} all scram-sha-256 clientcert=verify-ca",
        f"hostssl all {paths.SUPERUSER} all reject",
        f"hostssl all {REPLICATION_USER} all reject",
        "hostssl all all all scram-sha-256",
    ]


def peer_authentication(username: str, password: str) -> dict:
    return {
        "username": username,
        "password": password,
        "sslmode": "verify-full",
        "sslrootcert": str(paths.SERVER_CA_FILE),
        "sslcert": str(paths.CERTIFICATE_FILE),
        "sslkey": str(paths.KEY_FILE),
    }


def postgresql(settings: Settings, replication_password: str, rewind_password: str) -> dict:
    section = {
        "listen": f"0.0.0.0:{paths.POSTGRES_PORT}",
        "connect_address": f"{settings.host(settings.node)}:{paths.POSTGRES_PORT}",
        "data_dir": str(paths.DATA),
        "bin_dir": settings.postgres_bin,
        "pgpass": str(paths.RUNTIME / "pgpass"),
        "use_unix_socket": True,
        "basebackup": [{"checkpoint": "fast"}],
        "remove_data_directory_on_rewind_failure": True,
        "remove_data_directory_on_diverged_timelines": True,
        "authentication": {
            "superuser": {"username": paths.SUPERUSER},
            "replication": peer_authentication(REPLICATION_USER, replication_password),
            "rewind": peer_authentication(REWIND_USER, rewind_password),
        },
        "parameters": server_parameters(settings),
        "pg_hba": access_rules(settings),
        "pg_ident": [
            f"csfx {paths.SUPERUSER} {paths.SUPERUSER}",
            f"csfx {paths.SUPERUSER} {settings.owner}",
        ],
    }
    if settings.backups_enabled:
        section["recovery_conf"] = {
            "restore_command": f'pgbackrest --config={paths.BACKUP_FILE} --stanza={paths.STANZA} archive-get %f "%p"'
        }
    return section


def certificate_tags(certificate: str) -> dict[str, str]:
    return {"certificate": hashlib.sha256(certificate.encode()).hexdigest()}


def patroni(settings: Settings, replication_password: str, rewind_password: str, server_certificate: str) -> str:
    tls = {"cacert": str(paths.CA_FILE), "certfile": str(paths.CERTIFICATE_FILE), "keyfile": str(paths.KEY_FILE)}
    document = {
        "scope": settings.cluster,
        "name": settings.node,
        "tags": certificate_tags(server_certificate),
        "restapi": {
            "listen": f"0.0.0.0:{paths.PATRONI_PORT}",
            "connect_address": f"{settings.host(settings.node)}:{paths.PATRONI_PORT}",
            "certfile": tls["certfile"],
            "keyfile": tls["keyfile"],
            "cafile": tls["cacert"],
            "verify_client": "required",
        },
        "ctl": tls,
        "etcd3": {
            "hosts": [f"{settings.host(node)}:{paths.ETCD_CLIENT_PORT}" for node in settings.etcd_members],
            "protocol": "https",
            "cacert": tls["cacert"],
            "cert": tls["certfile"],
            "key": tls["keyfile"],
        },
        "bootstrap": bootstrap(settings),
        "postgresql": postgresql(settings, replication_password, rewind_password),
    }
    return json.dumps(document, indent=2)


def haproxy(settings: Settings) -> str:
    backend_port = paths.POOLER_PORT if settings.pooler else paths.POSTGRES_PORT
    check = f"check port {paths.PATRONI_PORT} check-ssl verify required ca-file {paths.CA_FILE} crt {paths.BUNDLE_FILE}"

    def servers(port: int) -> list[str]:
        return [
            f"  server {node} {settings.host(node)}:{port} {check} resolvers platform init-addr last,libc,none"
            for node in settings.node_names
        ]

    lines = [
        "global",
        "  maxconn 4000",
        "defaults",
        "  mode tcp",
        "  timeout connect 3s",
        "  timeout check 3s",
        "  timeout client 24h",
        "  timeout server 24h",
        "  default-server inter 2s fastinter 500ms fall 2 rise 1 on-marked-down shutdown-sessions",
        "resolvers platform",
        "  parse-resolv-conf",
        "  hold valid 5s",
        "  hold obsolete 10s",
        "frontend primary",
        f"  bind *:{paths.PRIMARY_PORT}",
        "  default_backend primary",
        "frontend replicas",
        f"  bind *:{paths.REPLICA_PORT}",
        "  use_backend primary if { nbsrv(replicas) eq 0 }",
        "  default_backend replicas",
        "backend primary",
        "  option httpchk GET /primary",
        "  http-check expect status 200",
        *servers(backend_port),
        "backend replicas",
        "  balance roundrobin",
        f"  option httpchk GET /replica?lag={MAX_REPLICA_LAG_BYTES}",
        "  http-check expect status 200",
        *servers(paths.POSTGRES_PORT),
    ]
    if settings.storage_host:
        lines += [
            "listen storage",
            f"  bind 127.0.0.1:{paths.STORAGE_PROXY_PORT} ssl crt {paths.BUNDLE_FILE}",
            f"  server storage {settings.storage_host} resolvers platform init-addr last,libc,none",
        ]
    return "\n".join(lines) + "\n"


def pgbouncer(settings: Settings) -> str:
    query = (
        "SELECT rolname, rolpassword FROM pg_catalog.pg_authid "
        "WHERE rolname OPERATOR(pg_catalog.=) $1::name AND rolcanlogin AND NOT rolsuper AND NOT rolreplication"
    )
    return "\n".join(
        [
            "[databases]",
            f"* = host={paths.SOCKETS} port={paths.POSTGRES_PORT} auth_user={paths.SUPERUSER} auth_dbname=postgres",
            "[pgbouncer]",
            "listen_addr = *",
            f"listen_port = {paths.POOLER_PORT}",
            "unix_socket_dir =",
            "auth_type = scram-sha-256",
            f"auth_query = {query}",
            "pool_mode = transaction",
            "max_client_conn = 2000",
            "default_pool_size = 40",
            f"max_db_connections = {MAX_CONNECTIONS - 40}",
            "max_prepared_statements = 200",
            "ignore_startup_parameters = extra_float_digits,options",
            "client_tls_sslmode = require",
            f"client_tls_ca_file = {paths.SERVER_CA_FILE}",
            f"client_tls_cert_file = {paths.SERVER_FILE}",
            f"client_tls_key_file = {paths.SERVER_FILE}",
            "",
        ]
    )


def pgbackrest(settings: Settings, bucket: str, credentials: dict[str, str]) -> str:
    return "\n".join(
        [
            "[global]",
            "repo1-type=s3",
            "repo1-path=/backup",
            f"repo1-s3-bucket={bucket}",
            f"repo1-s3-endpoint={settings.storage_host.split(':')[0]}",
            f"repo1-s3-region={settings.storage_region}",
            f"repo1-s3-key={credentials['key']}",
            f"repo1-s3-key-secret={credentials['secret']}",
            "repo1-s3-uri-style=path",
            "repo1-storage-host=127.0.0.1",
            f"repo1-storage-port={paths.STORAGE_PROXY_PORT}",
            "repo1-storage-verify-tls=n",
            "repo1-cipher-type=aes-256-cbc",
            f"repo1-cipher-pass={credentials['cipher']}",
            "repo1-bundle=y",
            "repo1-retention-full-type=time",
            f"repo1-retention-full={max(settings.retention_days, 1)}",
            "start-fast=y",
            "archive-async=y",
            f"archive-push-queue-max={max(settings.disk_gb // 5, 1)}GB",
            f"spool-path={paths.SPOOL}",
            f"lock-path={paths.RUNTIME}/lock",
            "compress-type=zst",
            "process-max=2",
            "log-level-console=warn",
            "log-level-file=off",
            "[global:archive-push]",
            f"archive-timeout={ARCHIVE_PUSH_TIMEOUT_SECONDS}",
            f"[{paths.STANZA}]",
            f"pg1-path={paths.DATA}",
            f"pg1-socket-path={paths.SOCKETS}",
            "",
        ]
    )

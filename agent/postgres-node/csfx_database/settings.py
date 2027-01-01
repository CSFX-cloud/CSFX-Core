import json
import os
from dataclasses import asdict, dataclass
from pathlib import Path

CONFIG_VARIABLE = "CSFX_DB_CONFIG"
RUNTIME = Path("/run/csfx-db")
STORAGE = Path("/var/lib/csfx-db")
DATA = STORAGE / "data"
ETCD_DATA = STORAGE / "etcd"
SPOOL = STORAGE / "spool"
SOCKETS = Path("/var/run/postgresql")
SETTINGS_FILE = RUNTIME / "settings.json"
CA_FILE = RUNTIME / "ca.crt"
CERTIFICATE_FILE = RUNTIME / "node.crt"
KEY_FILE = RUNTIME / "node.key"
BUNDLE_FILE = RUNTIME / "node.pem"
SERVER_CA_FILE = RUNTIME / "server-ca.crt"
SERVER_FILE = RUNTIME / "server.pem"
OWNER_PASSWORD_FILE = RUNTIME / "owner-password"
PATRONI_FILE = RUNTIME / "patroni.json"
HAPROXY_FILE = RUNTIME / "haproxy.cfg"
PGBOUNCER_FILE = RUNTIME / "pgbouncer.ini"
BACKUP_FILE = RUNTIME / "pgbackrest.conf"
RESTORE_FILE = RUNTIME / "pgbackrest-restore.conf"

POSTGRES_PORT = 5432
POOLER_PORT = 6432
PRIMARY_PORT = 5000
REPLICA_PORT = 5001
PATRONI_PORT = 8008
ETCD_CLIENT_PORT = 2379
ETCD_PEER_PORT = 2380
STORAGE_PROXY_PORT = 3901
MAX_ETCD_MEMBERS = 3
MAX_NODES = 5
SUPERUSER = "postgres"
STANZA = "main"


@dataclass(frozen=True)
class Settings:
    cluster: str
    node: str
    domain: str
    initial_nodes: int
    synchronous: bool
    pooler: bool
    memory_mb: int
    disk_gb: int
    retention_days: int
    database: str
    owner: str
    storage_host: str | None = None
    storage_region: str | None = None
    bucket: str | None = None
    restore_bucket: str | None = None
    restore_time: str | None = None

    @property
    def etcd_members(self) -> list[str]:
        return self.node_names[: min(self.initial_nodes, MAX_ETCD_MEMBERS)]

    @property
    def node_names(self) -> list[str]:
        return [f"{self.cluster}-{index}" for index in range(MAX_NODES)]

    @property
    def backups_enabled(self) -> bool:
        return self.retention_days > 0

    def host(self, node: str) -> str:
        return f"{node}.{self.domain}"

    @property
    def postgres_bin(self) -> str:
        return f"/usr/lib/postgresql/{os.environ['PG_MAJOR']}/bin"


def from_environment() -> Settings:
    return Settings(**json.loads(os.environ[CONFIG_VARIABLE]))


def load() -> Settings:
    return Settings(**json.loads(SETTINGS_FILE.read_text()))


def serialise(settings: Settings) -> str:
    return json.dumps(asdict(settings))

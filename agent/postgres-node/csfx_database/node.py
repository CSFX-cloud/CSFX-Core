import json
import os
import pwd
import shutil
import signal
import subprocess
import time
from pathlib import Path

from . import render
from . import settings as paths
from .settings import Settings

RESTART_DELAY_SECONDS = 1
POLL_SECONDS = 0.2
STOP_GRACE_SECONDS = 17
SECRET_PREFIX = "CSFX_DB_"


def secret(name: str) -> str:
    return os.environ[f"{SECRET_PREFIX}{name}"]


def write_private(path: Path, content: str, owner: pwd.struct_passwd) -> None:
    descriptor = os.open(path, os.O_WRONLY | os.O_CREAT | os.O_TRUNC, 0o600)
    with os.fdopen(descriptor, "w") as file:
        file.write(content)
    os.chown(path, owner.pw_uid, owner.pw_gid)


def storage_credentials(prefix: str) -> dict[str, str]:
    return {
        "key": secret(f"{prefix}_KEY"),
        "secret": secret(f"{prefix}_SECRET"),
        "cipher": secret(f"{prefix}_CIPHER"),
    }


def configuration_files(settings: Settings) -> dict[Path, str]:
    certificate, key = secret("CERTIFICATE"), secret("KEY")
    server = json.loads(secret("SERVER_IDENTITY"))
    files = {
        paths.SETTINGS_FILE: paths.serialise(settings),
        paths.CA_FILE: secret("CA"),
        paths.CERTIFICATE_FILE: certificate,
        paths.KEY_FILE: key,
        paths.BUNDLE_FILE: f"{certificate}\n{key}",
        paths.SERVER_CA_FILE: secret("SERVER_CA"),
        paths.SERVER_FILE: f"{server['cert_pem']}\n{server['key_pem']}",
        paths.OWNER_PASSWORD_FILE: secret("OWNER_PASSWORD"),
        paths.PATRONI_FILE: render.patroni(
            settings, secret("REPLICATION_PASSWORD"), secret("REWIND_PASSWORD"), server["cert_pem"]
        ),
        paths.HAPROXY_FILE: render.haproxy(settings),
        paths.PGBOUNCER_FILE: render.pgbouncer(settings),
    }
    if settings.backups_enabled:
        files[paths.BACKUP_FILE] = render.pgbackrest(settings, settings.bucket, storage_credentials("BACKUP"))
    if settings.restore_bucket:
        files[paths.RESTORE_FILE] = render.pgbackrest(settings, settings.restore_bucket, storage_credentials("RESTORE"))
    return files


def prepare(settings: Settings) -> None:
    owner = pwd.getpwnam(paths.SUPERUSER)
    for directory in (paths.RUNTIME, paths.RUNTIME / "lock", paths.STORAGE, paths.DATA, paths.ETCD_DATA, paths.SPOOL, paths.SOCKETS):
        directory.mkdir(parents=True, exist_ok=True)
        os.chown(directory, owner.pw_uid, owner.pw_gid)
        directory.chmod(0o700 if directory != paths.SOCKETS else 0o755)
    for path, content in configuration_files(settings).items():
        write_private(path, content, owner)


def etcd_command(settings: Settings) -> list[str]:
    host = settings.host(settings.node)
    members = ",".join(f"{node}=https://{settings.host(node)}:{paths.ETCD_PEER_PORT}" for node in settings.etcd_members)
    command = [
        "etcd",
        f"--name={settings.node}",
        f"--data-dir={paths.ETCD_DATA}",
        f"--listen-client-urls=https://0.0.0.0:{paths.ETCD_CLIENT_PORT}",
        f"--advertise-client-urls=https://{host}:{paths.ETCD_CLIENT_PORT}",
        f"--listen-peer-urls=https://0.0.0.0:{paths.ETCD_PEER_PORT}",
        f"--initial-advertise-peer-urls=https://{host}:{paths.ETCD_PEER_PORT}",
        f"--initial-cluster={members}",
        f"--initial-cluster-token={settings.cluster}",
        "--auto-compaction-retention=1",
        "--experimental-peer-skip-client-san-verification",
        "--logger=zap",
        "--log-level=warn",
    ]
    for scope in ("", "peer-"):
        command += [
            f"--{scope}cert-file={paths.CERTIFICATE_FILE}",
            f"--{scope}key-file={paths.KEY_FILE}",
            f"--{scope}trusted-ca-file={paths.CA_FILE}",
            f"--{scope}client-cert-auth",
        ]
    return command


def commands(settings: Settings) -> dict[str, list[str]]:
    result = {
        "patroni": ["patroni", str(paths.PATRONI_FILE)],
        "haproxy": ["haproxy", "-db", "-f", str(paths.HAPROXY_FILE)],
    }
    if settings.node in settings.etcd_members:
        result["etcd"] = etcd_command(settings)
    if settings.pooler:
        result["pgbouncer"] = ["pgbouncer", str(paths.PGBOUNCER_FILE)]
    if settings.backups_enabled:
        result["backups"] = [render.CLI, "schedule-backups"]
    return result


def clean_environment() -> dict[str, str]:
    return {name: value for name, value in os.environ.items() if not name.startswith(SECRET_PREFIX)} | {
        "HOME": "/var/lib/postgresql"
    }


def start(command: list[str]) -> subprocess.Popen:
    executable = shutil.which(command[0], path=f"{os.environ['PATH']}:/usr/sbin:/usr/bin")
    return subprocess.Popen(
        [executable or command[0], *command[1:]],
        user=paths.SUPERUSER,
        group=paths.SUPERUSER,
        extra_groups=[],
        env=clean_environment(),
        cwd="/",
    )


def reap() -> set[int]:
    finished = set()
    while True:
        try:
            pid, _ = os.waitpid(-1, os.WNOHANG)
        except ChildProcessError:
            return finished
        if pid == 0:
            return finished
        finished.add(pid)


def stop(processes: dict[str, subprocess.Popen]) -> None:
    patroni = processes["patroni"].pid
    os.kill(patroni, signal.SIGTERM)
    deadline = time.monotonic() + STOP_GRACE_SECONDS
    while time.monotonic() < deadline and patroni not in reap():
        time.sleep(POLL_SECONDS)


def supervise(settings: Settings) -> int:
    stopping = []
    signal.signal(signal.SIGTERM, lambda *_: stopping.append(True))
    signal.signal(signal.SIGINT, lambda *_: stopping.append(True))
    wanted = commands(settings)
    processes = {name: start(command) for name, command in wanted.items()}
    while not stopping:
        finished = reap()
        if processes["patroni"].pid in finished:
            return 1
        for name in [name for name, process in processes.items() if process.pid in finished]:
            print(f"[WARN] service exited service={name}", flush=True)
            time.sleep(RESTART_DELAY_SECONDS)
            processes[name] = start(wanted[name])
        time.sleep(POLL_SECONDS)
    stop(processes)
    return 0


def run() -> int:
    settings = paths.from_environment()
    prepare(settings)
    return supervise(settings)

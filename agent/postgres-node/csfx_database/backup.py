import json
import subprocess
import time
from datetime import datetime, timedelta, timezone

from . import patroni_client
from . import settings as paths
from .settings import Settings

FULL_INTERVAL = timedelta(days=7)
DIFFERENTIAL_INTERVAL = timedelta(days=1)
RETRY_DELAY = timedelta(minutes=5)
POLL_SECONDS = 5
CATALOGUE_TIMEOUT_SECONDS = 8
MISSING_STANZA_CODES = (1, 3)
REQUEST_FILE = paths.RUNTIME / "backup-requested"
RUNNING_FILE = paths.RUNTIME / "backup-running"
ERROR_FILE = paths.RUNTIME / "backup-error"


def pgbackrest(*arguments: str, config=paths.BACKUP_FILE, timeout: int | None = None) -> str:
    try:
        result = subprocess.run(
            ["pgbackrest", f"--config={config}", f"--stanza={paths.STANZA}", *arguments],
            capture_output=True,
            text=True,
            timeout=timeout,
        )
    except subprocess.TimeoutExpired as error:
        raise RuntimeError("the backup storage does not answer") from error
    if result.returncode != 0:
        raise RuntimeError((result.stderr or result.stdout).strip()[-500:])
    return result.stdout


def timestamp(seconds: int) -> str:
    return datetime.fromtimestamp(seconds, timezone.utc).isoformat()


def describe(backup: dict) -> dict:
    return {
        "label": backup["label"],
        "type": backup["type"],
        "started_at": timestamp(backup["timestamp"]["start"]),
        "finished_at": timestamp(backup["timestamp"]["stop"]),
        "database_bytes": backup["info"]["size"],
        "stored_bytes": backup["info"]["repository"]["delta"],
        "failed": bool(backup.get("error")),
    }


def stored_stanzas() -> list[dict]:
    return json.loads(pgbackrest("info", "--output=json", timeout=CATALOGUE_TIMEOUT_SECONDS))


def catalogue() -> list[dict]:
    return [describe(backup) for stanza in stored_stanzas() for backup in stanza.get("backup", [])]


def ensure_stanza() -> None:
    if all(stanza["status"]["code"] in MISSING_STANZA_CODES for stanza in stored_stanzas()):
        pgbackrest("stanza-create")


def due_type(backups: list[dict], now: datetime) -> str | None:
    usable = [backup for backup in backups if not backup["failed"]]
    finished = [datetime.fromisoformat(backup["finished_at"]) for backup in usable]
    full = [end for backup, end in zip(usable, finished) if backup["type"] == "full"]
    if not full or now - max(full) >= FULL_INTERVAL:
        return "full"
    return "diff" if now - max(finished) >= DIFFERENTIAL_INTERVAL else None


def run_backup(kind: str) -> None:
    RUNNING_FILE.touch()
    try:
        pgbackrest("backup", f"--type={kind}")
        ERROR_FILE.unlink(missing_ok=True)
    finally:
        RUNNING_FILE.unlink(missing_ok=True)


def back_up_if_due() -> None:
    ensure_stanza()
    kind = due_type(catalogue(), datetime.now(timezone.utc))
    requested = REQUEST_FILE.exists()
    if kind or requested:
        run_backup(kind or "diff")
        REQUEST_FILE.unlink(missing_ok=True)


def schedule(settings: Settings) -> None:
    RUNNING_FILE.unlink(missing_ok=True)
    next_check = datetime.now(timezone.utc)
    while True:
        time.sleep(POLL_SECONDS)
        now = datetime.now(timezone.utc)
        if now < next_check and not REQUEST_FILE.exists():
            continue
        if not patroni_client.is_leader(settings.node):
            continue
        next_check = now + RETRY_DELAY
        try:
            back_up_if_due()
        except RuntimeError as error:
            REQUEST_FILE.unlink(missing_ok=True)
            ERROR_FILE.write_text(str(error))
            print(f"[ERROR] backup failed error={error}", flush=True)


def summary(settings: Settings) -> dict:
    if not settings.backups_enabled:
        return {"enabled": False, "running": False, "error": None, "items": []}
    error = ERROR_FILE.read_text() if ERROR_FILE.exists() else None
    try:
        items = catalogue()
    except RuntimeError as failure:
        items, error = [], str(failure)
    return {
        "enabled": True,
        "running": RUNNING_FILE.exists() or REQUEST_FILE.exists(),
        "error": error,
        "items": items,
    }


def restore(settings: Settings) -> None:
    pgbackrest(
        "restore",
        "--type=time",
        f"--target={settings.restore_time}",
        "--target-action=promote",
        config=paths.RESTORE_FILE,
    )

import json
import os
import signal
import ssl
from pathlib import Path

from . import patroni_client, render
from . import settings as paths
from .connection import connect
from .settings import Settings


def replace(path: Path, content: str) -> None:
    staged = path.with_suffix(".new")
    staged.unlink(missing_ok=True)
    descriptor = os.open(staged, os.O_WRONLY | os.O_CREAT | os.O_EXCL, 0o600)
    with os.fdopen(descriptor, "w") as file:
        file.write(content)
    staged.replace(path)


def ensure_usable(certificate: str, key: str) -> None:
    candidate = paths.RUNTIME / "server.candidate"
    replace(candidate, f"{certificate}\n{key}")
    try:
        ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER).load_cert_chain(str(candidate))
    except ssl.SSLError as error:
        raise ValueError("the certificate does not match its key") from error
    finally:
        candidate.unlink()


def reload_pooler() -> None:
    for name in Path("/proc").glob("[0-9]*/comm"):
        try:
            if name.read_text().strip() == "pgbouncer":
                os.kill(int(name.parent.name), signal.SIGHUP)
        except (FileNotFoundError, ProcessLookupError):
            continue


def serve(settings: Settings, certificate: str, key: str) -> dict:
    ensure_usable(certificate, key)
    replace(paths.SERVER_FILE, f"{certificate}\n{key}")
    with connect(paths.SUPERUSER, "postgres") as connection, connection.cursor() as cursor:
        cursor.execute("SELECT pg_reload_conf()")
    reload_pooler()
    document = json.loads(paths.PATRONI_FILE.read_text())
    document["tags"] = render.certificate_tags(certificate)
    replace(paths.PATRONI_FILE, json.dumps(document, indent=2))
    patroni_client.request("POST", "/reload")
    return {}

import base64
import json
import os
import pwd
import sys

import psycopg2

from . import backup, certificate, inspection, insights, node, operations, statements
from . import settings as paths
from .patroni_client import PatroniError

QUERIES = {
    "status": operations.status,
    "schema": inspection.schema,
    "rows": inspection.rows,
    "query": statements.query,
    "insights": insights.insights,
    "switchover": operations.switchover,
    "backup": operations.request_backup,
    "configure": operations.configure,
    "set-owner-password": operations.set_owner_password,
    "serve-certificate": certificate.serve,
}
HOOKS = {
    "initialise": operations.initialise,
    "restore": backup.restore,
    "schedule-backups": backup.schedule,
}


def drop_privileges() -> None:
    if os.geteuid() != 0:
        return
    account = pwd.getpwnam(paths.SUPERUSER)
    os.setgroups([])
    os.setgid(account.pw_gid)
    os.setuid(account.pw_uid)


def answer(command: str, encoded_arguments: str | None) -> dict:
    arguments = json.loads(base64.b64decode(encoded_arguments)) if encoded_arguments else {}
    try:
        return {"ok": QUERIES[command](paths.load(), **arguments)}
    except (PatroniError, ValueError, psycopg2.Error, FileNotFoundError) as error:
        return {"error": str(error).strip()}


def main(arguments: list[str]) -> None:
    command = arguments[0] if arguments else ""
    if command == "run-node":
        sys.exit(node.run())
    drop_privileges()
    if command in HOOKS:
        HOOKS[command](paths.load())
        return
    if command not in QUERIES:
        sys.exit("[ERROR] unknown command")
    result = answer(command, arguments[1] if len(arguments) > 1 else None)
    print(base64.b64encode(json.dumps(result, default=str).encode()).decode())

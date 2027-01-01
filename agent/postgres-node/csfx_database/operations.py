from psycopg2 import sql

from . import backup, patroni_client
from . import settings as paths
from .connection import connect, fetch, owner_cursor
from .settings import Settings

OWNER_ATTRIBUTES = sql.SQL("LOGIN CREATEDB CREATEROLE PASSWORD")
LEADER_STATE = """
SELECT pg_database_size(current_database()) AS database_bytes, a.last_archived_time::text AS last_archived_at,
       a.last_failed_time::text AS last_archive_failure_at,
       coalesce(a.last_failed_time > coalesce(a.last_archived_time, '-infinity'), false) AS archive_failing
FROM pg_stat_archiver a
"""

ROW_COUNTERS = """
SELECT coalesce(sum(seq_tup_read + coalesce(idx_tup_fetch, 0)), 0)::int8 AS rows_read,
       coalesce(sum(n_tup_ins + n_tup_upd + n_tup_del), 0)::int8 AS rows_written,
       to_regclass('public.pg_stat_statements') IS NOT NULL AS has_statements
FROM pg_stat_user_tables
"""
QUERY_COUNTERS = """
SELECT coalesce(sum(s.calls), 0)::int8 AS queries, coalesce(sum(s.total_exec_time), 0)::float8 AS query_ms
FROM public.pg_stat_statements s
WHERE s.dbid = (SELECT oid FROM pg_database WHERE datname = current_database()) AND s.toplevel
  AND s.query ~* '^\\s*(select|with|insert|update|delete|merge)\\M' AND s.query !~ '\\mpg_'
"""


def load_counters(cursor) -> dict:
    counters = fetch(cursor, ROW_COUNTERS)[0]
    if counters.pop("has_statements"):
        return counters | fetch(cursor, QUERY_COUNTERS)[0]
    return counters | {"queries": None, "query_ms": None}


def member(entry: dict) -> dict:
    lag = entry.get("lag")
    return {
        "name": entry["name"],
        "role": entry["role"],
        "state": entry["state"],
        "timeline": entry.get("timeline"),
        "lag_bytes": lag if isinstance(lag, int) else None,
        "certificate": entry.get("tags", {}).get("certificate"),
    }


def status(settings: Settings) -> dict:
    state = patroni_client.cluster()
    leader = patroni_client.leader(state)
    result = {
        "node": settings.node,
        "leader": leader,
        "synchronous": patroni_client.is_synchronous(),
        "members": sorted((member(entry) for entry in state["members"]), key=lambda entry: entry["name"]),
        "database": None,
        "backups": None,
    }
    if leader == settings.node:
        with owner_cursor(settings) as cursor:
            result["database"] = fetch(cursor, LEADER_STATE)[0] | {"load": load_counters(cursor)}
        result["backups"] = backup.summary(settings)
    return result


def switchover(settings: Settings, candidate: str | None = None) -> dict:
    leader = patroni_client.leader(patroni_client.cluster())
    if leader is None:
        raise patroni_client.PatroniError("the database has no leader")
    body = {"leader": leader} | ({"candidate": candidate} if candidate else {})
    return {"message": patroni_client.request("POST", "/switchover", body)}


def request_backup(settings: Settings) -> dict:
    if not settings.backups_enabled:
        raise ValueError("backups are turned off for this database")
    backup.REQUEST_FILE.touch()
    return {}


def configure(settings: Settings, synchronous: bool) -> dict:
    patroni_client.request("PATCH", "/config", {"synchronous_mode": synchronous})
    return {}


def set_owner_password(settings: Settings, password: str) -> dict:
    with connect(paths.SUPERUSER, "postgres") as connection, connection.cursor() as cursor:
        cursor.execute(sql.SQL("ALTER ROLE {} PASSWORD {}").format(sql.Identifier(settings.owner), sql.Literal(password)))
    return {}


def initialise(settings: Settings) -> None:
    password = paths.OWNER_PASSWORD_FILE.read_text()
    owner, database = sql.Identifier(settings.owner), sql.Identifier(settings.database)
    with connect(paths.SUPERUSER, "postgres") as connection, connection.cursor() as cursor:
        cursor.execute("ALTER SYSTEM RESET ALL")
        cursor.execute("SELECT 1 FROM pg_roles WHERE rolname = %s", (settings.owner,))
        action = sql.SQL("ALTER" if cursor.fetchone() else "CREATE")
        cursor.execute(sql.SQL("{} ROLE {} {} {}").format(action, owner, OWNER_ATTRIBUTES, sql.Literal(password)))
        cursor.execute(sql.SQL("GRANT pg_monitor TO {}").format(owner))
        cursor.execute("SELECT 1 FROM pg_database WHERE datname = %s", (settings.database,))
        if not cursor.fetchone():
            cursor.execute(sql.SQL("CREATE DATABASE {} OWNER {}").format(database, owner))
    with connect(paths.SUPERUSER, settings.database) as connection, connection.cursor() as cursor:
        cursor.execute("CREATE EXTENSION IF NOT EXISTS pg_stat_statements SCHEMA public")

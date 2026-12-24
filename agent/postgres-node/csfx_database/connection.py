from contextlib import contextmanager

import psycopg2
import psycopg2.extras

from . import settings as paths
from .settings import Settings

STATEMENT_TIMEOUT_MS = 15000


@contextmanager
def connect(user: str, database: str, read_only: bool = False):
    connection = psycopg2.connect(
        host=str(paths.SOCKETS),
        port=paths.POSTGRES_PORT,
        user=user,
        dbname=database,
        connect_timeout=5,
        options=f"-c search_path=pg_catalog -c statement_timeout={STATEMENT_TIMEOUT_MS}",
    )
    connection.set_session(readonly=read_only, autocommit=not read_only)
    try:
        yield connection
    finally:
        connection.close()


@contextmanager
def owner_cursor(settings: Settings):
    with connect(settings.owner, settings.database, read_only=True) as connection:
        with connection.cursor(cursor_factory=psycopg2.extras.RealDictCursor) as cursor:
            yield cursor


def fetch(cursor, query, arguments=None) -> list[dict]:
    cursor.execute(query, arguments)
    return [dict(row) for row in cursor.fetchall()]

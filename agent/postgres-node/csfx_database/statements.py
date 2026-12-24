import json
import resource
import time

import psycopg2
from psycopg2 import extensions

from .connection import connect
from .settings import Settings

MAX_ROWS = 500
MAX_CELL_LENGTH = 1000
MAX_RESULT_BYTES = 2_000_000
MAX_MEMORY_BYTES = 512 * 1024 * 1024
TYPE_NAMES = "SELECT oid::int8, format_type(oid, NULL) FROM pg_catalog.pg_type WHERE oid = ANY (%s::int8[]::oid[])"


def keep_values_as_text(connection) -> None:
    known = tuple(extensions.string_types)
    extensions.register_type(extensions.new_type(known, "TEXT_VALUE", lambda value, _: value), connection)


def open_cursor(connection, statement: str):
    if ";" not in statement:
        connection.autocommit = False
        cursor = connection.cursor("result")
        try:
            cursor.execute(statement)
            return cursor
        except (psycopg2.ProgrammingError, psycopg2.NotSupportedError):
            connection.rollback()
        connection.autocommit = True
    cursor = connection.cursor()
    cursor.execute(statement)
    return cursor


def limited(found: list[tuple]) -> tuple[list[list[str | None]], bool]:
    rows, size = [], 0
    for values in found[:MAX_ROWS]:
        row = [None if value is None else value[:MAX_CELL_LENGTH] for value in values]
        size += len(json.dumps(row))
        if size > MAX_RESULT_BYTES:
            return rows, True
        rows.append(row)
    return rows, len(found) > MAX_ROWS


def described(connection, description) -> list[dict]:
    with connection.cursor() as cursor:
        cursor.execute(TYPE_NAMES, ([column.type_code for column in description],))
        names = {int(oid): name for oid, name in cursor.fetchall()}
    return [{"name": column.name, "type": names.get(column.type_code, "unknown")} for column in description]


def execute(connection, statement: str) -> dict:
    started = time.monotonic()
    cursor = open_cursor(connection, statement)
    is_streamed = cursor.name is not None
    found = cursor.fetchmany(MAX_ROWS + 1) if is_streamed or cursor.description else []
    duration = round((time.monotonic() - started) * 1000)
    rows, truncated = limited(found)
    columns = described(connection, cursor.description) if cursor.description else []
    if is_streamed:
        cursor.close()
        connection.commit()
    return {
        "columns": columns,
        "rows": rows,
        "truncated": truncated,
        "message": None if is_streamed else cursor.statusmessage,
        "duration_ms": duration,
    }


def query(settings: Settings, sql: str) -> dict:
    statement = sql.strip().rstrip(";").strip()
    if not statement:
        raise ValueError("the statement is empty")
    resource.setrlimit(resource.RLIMIT_AS, (MAX_MEMORY_BYTES, MAX_MEMORY_BYTES))
    with connect(settings.owner, settings.database) as connection:
        with connection.cursor() as cursor:
            cursor.execute('SET search_path = "$user", public')
        keep_values_as_text(connection)
        try:
            return execute(connection, statement)
        except MemoryError as error:
            raise ValueError("the result is too large, add a LIMIT") from error

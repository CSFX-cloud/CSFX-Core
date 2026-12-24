from psycopg2 import sql

from .connection import fetch, owner_cursor
from .settings import Settings

MAX_TABLES = 500
MAX_ROWS = 100
MAX_CELL_LENGTH = 200
USER_SCHEMAS = "n.nspname !~ '^pg_' AND n.nspname <> 'information_schema'"
NOT_FROM_EXTENSION = (
    "NOT EXISTS (SELECT 1 FROM pg_depend d WHERE d.classid = 'pg_class'::regclass AND d.objid = c.oid AND d.deptype = 'e')"
)

TABLES = f"""
SELECT c.oid::int8 AS id, n.nspname AS schema, c.relname AS name, c.relkind = 'v' OR c.relkind = 'm' AS is_view,
       greatest(c.reltuples, 0)::int8 AS estimated_rows, pg_total_relation_size(c.oid) AS total_bytes
FROM pg_class c JOIN pg_namespace n ON n.oid = c.relnamespace
WHERE c.relkind IN ('r', 'p', 'v', 'm') AND NOT c.relispartition AND {USER_SCHEMAS} AND {NOT_FROM_EXTENSION}
ORDER BY n.nspname, c.relname LIMIT {MAX_TABLES + 1}
"""

COLUMNS = """
SELECT a.attrelid::int8 AS table_id, a.attname AS name, format_type(a.atttypid, a.atttypmod) AS type,
       NOT a.attnotnull AS nullable, pg_get_expr(d.adbin, d.adrelid) AS default_value,
       EXISTS (SELECT 1 FROM pg_index i WHERE i.indrelid = a.attrelid AND i.indisprimary AND a.attnum = ANY (i.indkey)) AS primary_key
FROM pg_attribute a LEFT JOIN pg_attrdef d ON d.adrelid = a.attrelid AND d.adnum = a.attnum
WHERE a.attrelid = ANY (%s::int8[]::oid[]) AND a.attnum > 0 AND NOT a.attisdropped
ORDER BY a.attrelid, a.attnum
"""

INDEXES = """
SELECT i.indrelid::int8 AS table_id, c.relname AS name, pg_get_indexdef(i.indexrelid) AS definition,
       pg_relation_size(i.indexrelid) AS bytes, i.indisunique AS is_unique
FROM pg_index i JOIN pg_class c ON c.oid = i.indexrelid
WHERE i.indrelid = ANY (%s::int8[]::oid[]) ORDER BY c.relname
"""

RELATIONS = """
SELECT k.oid::int8 AS id, k.conname AS name, k.conrelid::int8 AS source, k.confrelid::int8 AS target,
       array(SELECT a.attname::text FROM unnest(k.conkey) WITH ORDINALITY u(num, pos)
             JOIN pg_attribute a ON a.attrelid = k.conrelid AND a.attnum = u.num ORDER BY u.pos) AS source_columns,
       array(SELECT a.attname::text FROM unnest(k.confkey) WITH ORDINALITY u(num, pos)
             JOIN pg_attribute a ON a.attrelid = k.confrelid AND a.attnum = u.num ORDER BY u.pos) AS target_columns
FROM pg_constraint k
WHERE k.contype = 'f' AND k.conparentid = 0 AND k.conrelid = ANY (%s::int8[]::oid[]) ORDER BY k.conname
"""


def grouped(rows: list[dict]) -> dict[int, list[dict]]:
    result: dict[int, list[dict]] = {}
    for row in rows:
        result.setdefault(row.pop("table_id"), []).append(row)
    return result


def schema(settings: Settings) -> dict:
    with owner_cursor(settings) as cursor:
        tables = fetch(cursor, TABLES)
        truncated = len(tables) > MAX_TABLES
        tables = tables[:MAX_TABLES]
        ids = [table["id"] for table in tables]
        columns = grouped(fetch(cursor, COLUMNS, (ids,)))
        indexes = grouped(fetch(cursor, INDEXES, (ids,)))
        relations = fetch(cursor, RELATIONS, (ids,))
    for table in tables:
        table["columns"] = columns.get(table["id"], [])
        table["indexes"] = indexes.get(table["id"], [])
    return {"tables": tables, "relations": relations, "truncated": truncated}


def rows(settings: Settings, schema_name: str, table: str, offset: int = 0) -> dict:
    with owner_cursor(settings) as cursor:
        names = fetch(
            cursor,
            "SELECT attname AS name FROM pg_attribute WHERE attrelid = to_regclass(format('%%I.%%I', %s::text, %s::text)) "
            "AND attnum > 0 AND NOT attisdropped ORDER BY attnum",
            (schema_name, table),
        )
        if not names:
            raise ValueError("table not found")
        columns = [row["name"] for row in names]
        selected = sql.SQL(", ").join(
            sql.SQL("left({}::text, {})").format(sql.Identifier(name), sql.Literal(MAX_CELL_LENGTH)) for name in columns
        )
        query = sql.SQL("SELECT ARRAY[{}] AS cells FROM {} OFFSET {} LIMIT {}").format(
            selected, sql.Identifier(schema_name, table), sql.Literal(max(int(offset), 0)), sql.Literal(MAX_ROWS + 1)
        )
        found = [row["cells"] for row in fetch(cursor, query)]
    return {"columns": columns, "rows": found[:MAX_ROWS], "has_more": len(found) > MAX_ROWS}

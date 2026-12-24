from .connection import fetch, owner_cursor
from .inspection import NOT_FROM_EXTENSION, USER_SCHEMAS
from .settings import Settings

ACTIVITY = """
SELECT d.numbackends AS connections, current_setting('max_connections')::int AS max_connections,
       d.blks_hit::float8 / nullif(d.blks_hit + d.blks_read, 0) AS cache_hit_ratio,
       d.xact_commit AS commits, d.xact_rollback AS rollbacks, d.deadlocks, d.temp_bytes,
       (SELECT count(*) FROM pg_stat_activity a WHERE a.datname = d.datname AND a.wait_event_type = 'Lock') AS waiting,
       (SELECT coalesce(max(extract(epoch FROM now() - a.xact_start)), 0)::int FROM pg_stat_activity a
        WHERE a.datname = d.datname AND a.pid <> pg_backend_pid()) AS longest_transaction_seconds
FROM pg_stat_database d WHERE d.datname = current_database()
"""

QUERIES = """
SELECT s.queryid::text AS id, left(s.query, 500) AS query, s.calls, s.rows,
       s.total_exec_time AS total_ms, s.mean_exec_time AS mean_ms,
       s.total_exec_time / nullif(sum(s.total_exec_time) OVER (), 0) AS share,
       s.shared_blks_hit::float8 / nullif(s.shared_blks_hit + s.shared_blks_read, 0) AS cache_hit_ratio
FROM public.pg_stat_statements s
WHERE s.dbid = (SELECT oid FROM pg_database WHERE datname = current_database()) AND s.toplevel
ORDER BY s.total_exec_time DESC LIMIT 25
"""

UNINDEXED_FOREIGN_KEYS = f"""
SELECT format('%I.%I', n.nspname, c.relname) AS object, k.conname AS detail,
       format('CREATE INDEX CONCURRENTLY ON %I.%I (%s);', n.nspname, c.relname,
              (SELECT string_agg(quote_ident(a.attname), ', ' ORDER BY u.pos) FROM unnest(k.conkey) WITH ORDINALITY u(num, pos)
               JOIN pg_attribute a ON a.attrelid = k.conrelid AND a.attnum = u.num)) AS statement
FROM pg_constraint k JOIN pg_class c ON c.oid = k.conrelid JOIN pg_namespace n ON n.oid = c.relnamespace
WHERE k.contype = 'f' AND k.conparentid = 0 AND {USER_SCHEMAS} AND NOT EXISTS (
    SELECT 1 FROM pg_index i WHERE i.indrelid = k.conrelid AND i.indisvalid AND i.indpred IS NULL
    AND (i.indkey::int2[])[0:cardinality(k.conkey) - 1] @> k.conkey)
"""

UNUSED_INDEXES = f"""
SELECT format('%I.%I', n.nspname, x.relname) AS object, pg_size_pretty(pg_relation_size(i.indexrelid)) AS detail,
       format('DROP INDEX CONCURRENTLY %I.%I;', n.nspname, x.relname) AS statement
FROM pg_index i JOIN pg_class x ON x.oid = i.indexrelid JOIN pg_class c ON c.oid = i.indrelid
JOIN pg_namespace n ON n.oid = c.relnamespace JOIN pg_stat_user_indexes s ON s.indexrelid = i.indexrelid
WHERE s.idx_scan = 0 AND NOT i.indisunique AND pg_relation_size(i.indexrelid) > 1048576 AND {USER_SCHEMAS}
"""

INVALID_INDEXES = f"""
SELECT format('%I.%I', n.nspname, c.relname) AS object, NULL AS detail,
       format('REINDEX INDEX CONCURRENTLY %I.%I;', n.nspname, c.relname) AS statement
FROM pg_index i JOIN pg_class c ON c.oid = i.indexrelid JOIN pg_namespace n ON n.oid = c.relnamespace
WHERE NOT i.indisvalid AND {USER_SCHEMAS}
"""

SEQUENTIAL_SCANS = f"""
SELECT format('%I.%I', n.nspname, c.relname) AS object, s.seq_scan || ' scans, ' || s.n_live_tup || ' rows' AS detail,
       NULL AS statement
FROM pg_stat_user_tables s JOIN pg_class c ON c.oid = s.relid JOIN pg_namespace n ON n.oid = c.relnamespace
WHERE s.n_live_tup > 10000 AND s.seq_scan > 50 AND s.seq_scan > coalesce(s.idx_scan, 0) AND {USER_SCHEMAS}
"""

DEAD_ROWS = f"""
SELECT format('%I.%I', n.nspname, c.relname) AS object, s.n_dead_tup || ' dead of ' || s.n_live_tup || ' live rows' AS detail,
       format('VACUUM (ANALYZE) %I.%I;', n.nspname, c.relname) AS statement
FROM pg_stat_user_tables s JOIN pg_class c ON c.oid = s.relid JOIN pg_namespace n ON n.oid = c.relnamespace
WHERE s.n_dead_tup > 10000 AND s.n_dead_tup > s.n_live_tup * 0.2 AND {USER_SCHEMAS}
"""

MISSING_PRIMARY_KEYS = f"""
SELECT format('%I.%I', n.nspname, c.relname) AS object, NULL AS detail, NULL AS statement
FROM pg_class c JOIN pg_namespace n ON n.oid = c.relnamespace
WHERE c.relkind IN ('r', 'p') AND NOT c.relispartition AND {USER_SCHEMAS} AND {NOT_FROM_EXTENSION}
AND NOT EXISTS (SELECT 1 FROM pg_index i WHERE i.indrelid = c.oid AND i.indisprimary)
"""

ADVICE = {
    "invalid_index": INVALID_INDEXES,
    "unindexed_foreign_key": UNINDEXED_FOREIGN_KEYS,
    "sequential_scans": SEQUENTIAL_SCANS,
    "dead_rows": DEAD_ROWS,
    "missing_primary_key": MISSING_PRIMARY_KEYS,
    "unused_index": UNUSED_INDEXES,
}


def insights(settings: Settings) -> dict:
    with owner_cursor(settings) as cursor:
        activity = fetch(cursor, ACTIVITY)[0]
        advice = [{"kind": kind, **row} for kind, query in ADVICE.items() for row in fetch(cursor, query)]
        queries = fetch(cursor, QUERIES)
    return {"activity": activity, "queries": queries, "advice": advice}

#!/usr/bin/env bash
set -euo pipefail

major=${1:-17}
image=${2:-csfx-postgres-node:pg$major}
run=csfx-db-test-$major-$$
domain=$run.internal
work=$(mktemp -d)
failover_limit_seconds=30

cleanup() {
    docker ps -aq --filter "label=csfx-db-test=$run" | xargs -r docker rm -fv >/dev/null
    docker network rm "$run" >/dev/null 2>&1 || true
    rm -rf "$work"
}
trap cleanup EXIT

fail() {
    echo "[ERROR] $1" >&2
    for node in db-0 db-1 db-2 copy-0; do docker logs --tail 25 "$run-$node" >&2 2>&1 || true; done
    exit 1
}

retry() {
    local deadline=$((SECONDS + $1))
    shift
    until "$@" >/dev/null 2>&1; do
        [ $SECONDS -lt $deadline ] || return 1
        sleep 1
    done
}

passed() { echo "[INFO] passed check=\"$1\" elapsed=${SECONDS}s"; }

issue_certificate() {
    local names="DNS:localhost,DNS:db.$domain"
    for index in 0 1 2 3 4; do names+=",DNS:db-$index.$domain,DNS:copy-$index.$domain"; done
    openssl req -x509 -newkey ec -pkeyopt ec_paramgen_curve:P-256 -nodes -days 1 -subj /CN=test-ca \
        -addext keyUsage=critical,keyCertSign,digitalSignature \
        -keyout "$work/ca.key" -out "$work/ca.crt" 2>/dev/null
    openssl req -newkey ec -pkeyopt ec_paramgen_curve:P-256 -nodes -subj /CN=db -keyout "$work/node.key" -out "$work/node.csr" 2>/dev/null
    printf 'subjectAltName=%s\n' "$names" > "$work/san"
    openssl x509 -req -in "$work/node.csr" -CA "$work/ca.crt" -CAkey "$work/ca.key" -CAcreateserial -days 1 \
        -extfile "$work/san" -out "$work/node.crt" 2>/dev/null
}

issue_server_authority() {
    openssl req -x509 -newkey ec -pkeyopt ec_paramgen_curve:P-256 -nodes -days 1 -subj /CN=platform-root \
        -keyout "$work/root.key" -out "$work/root.crt" 2>/dev/null
    openssl req -newkey ec -pkeyopt ec_paramgen_curve:P-256 -nodes -subj /CN=zones-ca -keyout "$work/zones.key" -out "$work/zones.csr" 2>/dev/null
    printf 'basicConstraints=critical,CA:TRUE\n' > "$work/zones.ext"
    openssl x509 -req -in "$work/zones.csr" -CA "$work/root.crt" -CAkey "$work/root.key" -CAcreateserial -days 1 \
        -extfile "$work/zones.ext" -out "$work/zones.crt" 2>/dev/null
}

issue_server_identity() {
    openssl req -newkey ec -pkeyopt ec_paramgen_curve:P-256 -nodes -subj /CN=server -keyout "$work/server.key" -out "$work/server.csr" 2>/dev/null
    openssl x509 -req -in "$work/server.csr" -CA "$work/zones.crt" -CAkey "$work/zones.key" -CAcreateserial -days 1 \
        -extfile "$work/san" -out "$work/server.crt" 2>/dev/null
    cat "$work/zones.crt" >> "$work/server.crt"
    server_identity=$(jq -nc --rawfile cert "$work/server.crt" --rawfile key "$work/server.key" '{cert_pem: $cert, key_pem: $key}')
}

start_storage() {
    cat > "$work/garage.toml" <<TOML
metadata_dir = "/tmp/meta"
data_dir = "/tmp/data"
db_engine = "sqlite"
replication_factor = 1
rpc_bind_addr = "[::]:3901"
rpc_secret = "$(openssl rand -hex 32)"
[s3_api]
s3_region = "csfx"
api_bind_addr = "0.0.0.0:3900"
TOML
    docker run -d --name "$run-s3" --label "csfx-db-test=$run" --network "$run" --network-alias "s3.$domain" \
        -v "$work/garage.toml:/etc/garage.toml:ro" dxflrs/garage:v2.4.1 >/dev/null
    garage() { docker exec "$run-s3" /garage "$@" 2>/dev/null; }
    retry 20 garage status || fail "garage did not start"
    garage layout assign -z a -c 1G "$(garage node id -q | cut -d@ -f1)" >/dev/null
    garage layout apply --version 1 >/dev/null
    garage key create test > "$work/key"
    storage_key=$(awk '/Key ID/ {print $3}' "$work/key")
    storage_secret=$(awk '/Secret key/ {print $3}' "$work/key")
    for bucket in main copy; do
        garage bucket create "$bucket" >/dev/null
        garage bucket allow --read --write --owner "$bucket" --key test >/dev/null
    done
}

start_node() {
    local cluster=$1 index=$2 nodes=$3 extra=$4 bucket=$5
    local config="{\"cluster\":\"$cluster\",\"node\":\"$cluster-$index\",\"domain\":\"$domain\",\"initial_nodes\":$nodes,\"synchronous\":false,\"pooler\":true,\"memory_mb\":512,\"disk_gb\":10,\"retention_days\":7,\"database\":\"app\",\"owner\":\"app\",\"storage_host\":\"s3.$domain:3900\",\"storage_region\":\"csfx\",\"bucket\":\"$bucket\"$extra}"
    docker run -d --name "$run-$cluster-$index" --label "csfx-db-test=$run" --network "$run" \
        --network-alias "$cluster-$index.$domain" --restart always \
        -e CSFX_DB_CONFIG="$config" -e CSFX_DB_CA="$(cat "$work/ca.crt")" -e CSFX_DB_CERTIFICATE="$(cat "$work/node.crt")" \
        -e CSFX_DB_KEY="$(cat "$work/node.key")" -e CSFX_DB_SERVER_CA="$(cat "$work/root.crt")" \
        -e CSFX_DB_SERVER_IDENTITY="$server_identity" -e CSFX_DB_OWNER_PASSWORD=owner-secret \
        -e CSFX_DB_REPLICATION_PASSWORD=replication-secret -e CSFX_DB_REWIND_PASSWORD=rewind-secret \
        -e CSFX_DB_BACKUP_KEY="$storage_key" -e CSFX_DB_BACKUP_SECRET="$storage_secret" -e CSFX_DB_BACKUP_CIPHER=cipher \
        -e CSFX_DB_RESTORE_KEY="$storage_key" -e CSFX_DB_RESTORE_SECRET="$storage_secret" -e CSFX_DB_RESTORE_CIPHER=cipher \
        "$image" >/dev/null
}

ask() {
    local node=$1 command=$2 arguments=${3:-}
    docker exec "$run-$node" csfx-db "$command" ${arguments:+"$(printf '%s' "$arguments" | base64 | tr -d '\n')"} | base64 -d
}

query() {
    local host=$1 port=$2 statement=$3
    docker exec -e PGCONNECT_TIMEOUT=2 -e PGPASSWORD=owner-secret "$run-client" \
        psql "host=$host.$domain port=$port user=app dbname=app sslmode=verify-full sslrootcert=/tmp/root.crt" -v ON_ERROR_STOP=1 -Atc "$statement"
}

leader() {
    for node in db-0 db-1 db-2; do
        ask "$node" status 2>/dev/null | jq -er '.ok.leader // empty' 2>/dev/null && return 0
    done
    return 1
}

members() { ask "$(leader)" status | jq -e --argjson count "$1" '[.ok.members[] | select(.state == "running" or .state == "streaming")] | length == $count'; }
healthy() { members 3; }
has_backup() { ask "$(leader)" status | jq -e '.ok.backups.items | length > 0'; }
writable() { query "$survivor" 5000 "INSERT INTO notes (body) VALUES ('after failover')"; }

answers_https() {
    docker exec -i "$run-client" python3 - "$@" <<'PYTHON'
import ssl, sys, urllib.request
context = ssl._create_unverified_context()
if len(sys.argv) > 2:
    context.load_cert_chain(sys.argv[2])
urllib.request.urlopen(sys.argv[1], context=context, timeout=5)
PYTHON
}

served_certificate() {
    docker exec -i "$run-client" python3 - "$1.$domain" "$2" <<'PYTHON'
import hashlib, socket, ssl, struct, sys
connection = socket.create_connection((sys.argv[1], int(sys.argv[2])), timeout=5)
connection.sendall(struct.pack("!ii", 8, 80877103))
assert connection.recv(1) == b"S"
context = ssl._create_unverified_context()
print(hashlib.sha256(context.wrap_socket(connection).getpeercert(True)).hexdigest())
PYTHON
}

readers() {
    for _ in $(seq 20); do query db-0 5001 "SELECT inet_server_addr()"; done | sort | uniq -c | awk '{print $1}'
}
balanced() { [ "$(readers | tr '\n' ' ')" = "10 10 " ]; }
single_reader() { [ "$(readers)" = 20 ]; }
replica_reads() { [ "$(query db-2 5001 "SELECT pg_is_in_recovery()")" = t ]; }
leader_reads() { [ "$(query db-0 5001 "SELECT pg_is_in_recovery()")" = f ]; }
receiver() { docker exec -u postgres "$run-$1" psql -qAtc "SELECT pid FROM pg_stat_wal_receiver"; }
write_past_lag_limit() {
    query db-0 5000 "CREATE TABLE ballast AS SELECT repeat('x', 900) FROM generate_series(1, 30000)" >/dev/null
    query db-0 5000 "DROP TABLE ballast" >/dev/null
}

docker network create "$run" >/dev/null
issue_certificate
issue_server_authority
issue_server_identity
start_storage
docker run -d --name "$run-client" --label "csfx-db-test=$run" --network "$run" --entrypoint sleep "$image" infinity >/dev/null
cat "$work/node.crt" "$work/node.key" > "$work/node.pem"
chmod 0644 "$work/node.pem"
docker cp -q "$work/root.crt" "$run-client:/tmp/root.crt"
docker cp -q "$work/node.pem" "$run-client:/tmp/node.pem"
for index in 0 1 2; do start_node db "$index" 3 "" main; done

retry 90 healthy || fail "cluster did not become healthy"
passed "three nodes form a cluster"

query db-1 5000 "CREATE TABLE authors (id int PRIMARY KEY); CREATE TABLE notes (id serial PRIMARY KEY, author int REFERENCES authors, body text); INSERT INTO notes (body) VALUES ('first')" >/dev/null
query db-0 5000 "CREATE EXTENSION vector; CREATE EXTENSION postgis" >/dev/null
retry 20 replica_reads || fail "replica endpoint reached the leader"
retry 10 query db-2 5001 "SELECT 1 / count(*) FROM notes" || fail "replica endpoint does not serve reads"
passed "endpoints split writes and reads"

for endpoint in 8008/patroni 2379/version; do
    answers_https "https://db-0.$domain:$endpoint" /tmp/node.pem >/dev/null 2>&1 || fail "$endpoint refuses its own certificate"
    answers_https "https://db-0.$domain:$endpoint" >/dev/null 2>&1 && fail "$endpoint answers without a client certificate"
done
docker exec -e PGPASSWORD=owner-secret "$run-client" psql "host=db-0.$domain user=app dbname=app sslmode=disable" -c "SELECT 1" >/dev/null 2>&1 && fail "plain connections are accepted"
passed "management ports and plain connections are closed"

retry 20 balanced || fail "reads are not spread evenly over the replicas"
passed "reads are spread evenly over both replicas"

replicas=$(ask "$(leader)" status | jq -r '.ok.leader as $leader | .ok.members[].name | select(. != $leader)')
declare -A receivers
for replica in $replicas; do
    receivers[$replica]=$(receiver "$replica")
    docker exec "$run-$replica" bash -c "kill -STOP ${receivers[$replica]}"
    write_past_lag_limit
    if [ ${#receivers[@]} = 1 ]; then
        retry 30 single_reader || fail "a lagging replica still serves reads"
    else
        retry 30 leader_reads || fail "the leader does not serve reads without healthy replicas"
    fi
done
for replica in $replicas; do docker exec "$run-$replica" bash -c "kill -CONT ${receivers[$replica]}"; done
retry 60 balanced || fail "recovered replicas do not serve reads"
passed "lagging replicas leave the read pool and return"

docker exec -e PGPASSWORD=owner-secret "$run-client" bash -c "
    until [ -e /tmp/renewed ]; do echo 'SELECT 1;'; sleep 0.2; done |
        psql 'host=db-0.$domain port=5000 user=app dbname=app sslmode=require' -v ON_ERROR_STOP=1 -q" >/dev/null &
session=$!
before=$(served_certificate db-0 5432)
mismatched=$(jq -nc --rawfile cert "$work/server.crt" --rawfile key "$work/node.key" '{certificate: $cert, key: $key}')
ask db-0 serve-certificate "$mismatched" | jq -e '.error' >/dev/null || fail "a certificate with a foreign key is accepted"
[ "$(served_certificate db-0 5432)" = "$before" ] || fail "a refused certificate is served"
issue_server_identity
renewal=$(jq -c '{certificate: .cert_pem, key: .key_pem}' <<<"$server_identity")
expected=$(openssl x509 -in "$work/server.crt" -outform der | sha256sum | cut -d' ' -f1)
tag=$(sha256sum < <(jq -j .cert_pem <<<"$server_identity") | cut -d' ' -f1)
for node in db-0 db-1 db-2; do
    ask "$node" serve-certificate "$renewal" | jq -e '.ok' >/dev/null || fail "$node refuses a new certificate"
    for port in 5432 6432; do
        renewed() { [ "$(served_certificate "$node" "$port")" = "$expected" ]; }
        retry 10 renewed || fail "$node serves the old certificate on port $port"
    done
done
reported() { ask "$(leader)" status | jq -e --arg tag "$tag" '[.ok.members[] | select(.certificate == $tag)] | length == 3'; }
retry 20 reported || fail "the members do not report the new certificate"
docker exec "$run-client" touch /tmp/renewed
wait "$session" || fail "a connection broke while the certificate was replaced"
query db-0 5000 "SELECT 1" >/dev/null || fail "the new certificate is not trusted"
passed "a renewed certificate is served without a restart"

ask "$(leader)" schema | jq -e '(.ok.tables | map(.name) | contains(["authors", "notes"])) and (.ok.relations[0].source_columns == ["author"])' >/dev/null || fail "schema is incomplete"
ask "$(leader)" rows '{"schema_name":"public","table":"notes"}' | jq -e '.ok.rows[0][2] == "first"' >/dev/null || fail "rows are missing"
ask "$(leader)" insights | jq -e '.ok.advice | map(.kind) | index("unindexed_foreign_key") != null' >/dev/null || fail "advice is missing"
passed "schema rows and advice are reported"

run_sql() { ask "$(leader)" query "$(jq -nc --arg sql "$1" '{sql: $sql}')"; }
run_sql "SELECT id, body, now() AS at FROM notes;" | jq -e '.ok.rows[0][1] == "first" and .ok.columns[0].type == "integer"' >/dev/null || fail "a query returns no rows"
run_sql "SELECT repeat('x', 5000) FROM generate_series(1, 50000000)" | jq -e '(.ok.rows | length) == 500 and .ok.truncated' >/dev/null || fail "a large result is not limited"
run_sql "CREATE INDEX CONCURRENTLY notes_author ON notes (author)" | jq -e '.ok.message == "CREATE INDEX"' >/dev/null || fail "an index cannot be created"
run_sql "CREATE TABLE drafts (id int); INSERT INTO drafts VALUES (1), (2)" | jq -e '.ok.message == "INSERT 0 2"' >/dev/null || fail "several statements do not run"
run_sql "SELECT missing FROM notes" | jq -e '.error | test("missing") and (test("DECLARE") | not)' >/dev/null || fail "a mistake is not explained"
run_sql "COPY notes TO PROGRAM 'id'" | jq -e '.error | test("permission denied")' >/dev/null || fail "the editor can run programs"
run_sql "SET ROLE postgres" | jq -e '.error | test("permission denied")' >/dev/null || fail "the editor can become superuser"
before=$(ask "$(leader)" status | jq -c '.ok.database.load')
query db-0 5000 "INSERT INTO drafts SELECT generate_series(3, 102); SELECT count(*) FROM drafts" >/dev/null
measured() {
    ask "$(leader)" status | jq -e --argjson before "$before" '.ok.database.load | .rows_written - $before.rows_written >= 100 and .rows_read > $before.rows_read and .queries - $before.queries == 2 and .query_ms > $before.query_ms'
}
retry 20 measured || fail "load is not measured"
passed "sql runs as the owner with limited results"

retry 60 has_backup || fail "no backup was taken"
query db-0 5000 "INSERT INTO notes (body) VALUES ('keep')" >/dev/null
sleep 2
target=$(query db-0 5000 "SELECT now()")
sleep 2
query db-0 5000 "INSERT INTO notes (body) VALUES ('discard')" >/dev/null
docker exec -u postgres "$run-$(leader)" psql -qAtc "SELECT pg_switch_wal()" >/dev/null
passed "a backup is stored"

stored_backups() { ask "$(leader)" status | jq '[.ok.backups.items[] | select(.failed | not)] | length'; }
stored_before=$(stored_backups)
docker exec -e PGPASSWORD=owner-secret "$run-client" bash -c "
    echo 'INSERT INTO drafts SELECT generate_series(1, 100);' > /tmp/load.sql
    pgbench 'host=db-0.$domain port=5000 user=app dbname=app sslmode=require' -n -f /tmp/load.sql -c 4 -R 200 -T 40" >/dev/null &
session=$!
sleep 3
ask "$(leader)" backup | jq -e '.ok' >/dev/null || fail "a backup cannot be requested"
stored_under_load() { ask "$(leader)" status | jq -e --argjson before "$stored_before" '.ok.backups | .error == null and ([.items[] | select(.failed | not)] | length) > $before'; }
retry 30 stored_under_load || fail "no backup finished under write load"
kill -0 "$session" 2>/dev/null || fail "the write load ended before the backup"
ask "$(leader)" status | jq -e '.ok.database.archive_failing | not' >/dev/null || fail "archiving fails under write load"
wait "$session" || fail "the write load broke during the backup"
passed "a backup finishes under constant write load"

docker exec "$run-client" rm -f /tmp/stop
docker exec -e PGPASSWORD=owner-secret "$run-client" bash -c "
    until [ -e /tmp/stop ]; do echo \"INSERT INTO drafts VALUES (0);\"; sleep 0.2; done |
        psql 'host=db-0.$domain port=5000 user=app dbname=app sslmode=require' -v ON_ERROR_STOP=1 -q" &
session=$!
start_node db 3 3 "" main
retry 60 members 4 || fail "an added replica did not join"
docker stop --time 20 "$run-db-3" >/dev/null
docker rm -fv "$run-db-3" >/dev/null
retry 60 members 3 || fail "a removed replica is still a member"
docker exec "$run-client" touch /tmp/stop
wait "$session" || fail "a write connection broke while replicas changed"
passed "replicas join and leave without breaking a write connection"

old=$(leader)
survivor=$([ "$old" = db-0 ] && echo db-1 || echo db-0)
started=$SECONDS
docker kill "$run-$old" >/dev/null
retry $failover_limit_seconds writable || fail "no writable leader within $failover_limit_seconds seconds"
passed "failover after $((SECONDS - started)) seconds"
docker start "$run-$old" >/dev/null
retry 60 healthy || fail "the old leader did not rejoin"
passed "the old leader rejoined"

previous=$(leader)
ask "$previous" switchover >/dev/null
switched() { [ "$(leader)" != "$previous" ]; }
retry 30 switched || fail "switchover did not move the leader"
rotated() { ask "$(leader)" set-owner-password '{"password":"owner-secret"}' | jq -e '.ok'; }
retry 20 rotated || fail "password was not set"
passed "switchover moved the leader"

docker stop --time 2 "$run-s3" >/dev/null
stalled() { ask "$(leader)" status | jq -e '.ok.database.archive_failing'; }
for round in 1 2 3; do
    retry 10 query db-0 5000 "INSERT INTO drafts VALUES ($round)" || fail "writes stop without the backup storage"
    docker exec -u postgres "$run-$(leader)" psql -qAtc "SELECT pg_switch_wal()" >/dev/null
done
retry 90 stalled || fail "the archive outage is not reported"
current=$(leader)
asked=$SECONDS
ask "$current" status | jq -e '.ok.backups.error' >/dev/null || fail "the backup outage is not reported"
[ $((SECONDS - asked)) -lt 15 ] || fail "the status hangs without the backup storage"
writable || fail "the leader is blocked by the backup storage"
docker start "$run-s3" >/dev/null
archiving() { ask "$(leader)" status | jq -e '.ok.database.archive_failing | not'; }
retry 90 archiving || fail "archiving did not resume"
passed "a storage outage does not block writes and is reported"

start_node copy 0 1 ",\"restore_bucket\":\"main\",\"restore_time\":\"$target\"" copy
restored() { [ "$(query copy-0 5000 "SELECT string_agg(body, ',' ORDER BY id) FROM notes")" = "first,keep" ]; }
retry 60 restored || fail "restore did not reach the requested point in time"
passed "point in time restore returns the expected rows"

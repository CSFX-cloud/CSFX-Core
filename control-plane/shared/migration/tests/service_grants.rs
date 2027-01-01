use migration::{run_pending_migrations, SERVICE_ROLES};
use sea_orm_migration::sea_orm::{
    ConnectionTrait, Database, DatabaseConnection, DbErr, Statement, TransactionTrait,
};

const TRIGGER_WRITTEN_TABLE: &str = "workload_events";
const TABLES_WITHOUT_CODE: &[&str] = &["user_ssh_keys"];

async fn execute(db: &DatabaseConnection, sql: &str) -> Result<(), DbErr> {
    db.execute_unprepared(sql).await.map(|_| ())
}

async fn granted_database() -> DatabaseConnection {
    let url = std::env::var("DATABASE_URL").expect("DATABASE_URL must be set");
    let db = Database::connect(&url)
        .await
        .expect("database must be reachable");
    for role in SERVICE_ROLES {
        let create = format!(
            "DO $$ BEGIN CREATE ROLE {}; EXCEPTION WHEN duplicate_object OR unique_violation THEN NULL; END $$",
            role.name
        );
        execute(&db, &create).await.expect("role must exist");
    }
    run_pending_migrations(&url)
        .await
        .expect("migrations and grants must apply");
    db
}

async fn allowed(db: &DatabaseConnection, role: &str, table: &str, privilege: &str) -> bool {
    let statement = Statement::from_sql_and_values(
        db.get_database_backend(),
        "SELECT has_table_privilege($1, $2, $3) AS allowed",
        [
            role.into(),
            format!("public.\"{table}\"").into(),
            privilege.into(),
        ],
    );
    db.query_one(statement)
        .await
        .expect("privilege query")
        .expect("one row")
        .try_get("", "allowed")
        .expect("boolean")
}

async fn public_tables(db: &DatabaseConnection) -> Vec<String> {
    let statement = Statement::from_string(
        db.get_database_backend(),
        "SELECT c.relname AS name FROM pg_class c JOIN pg_namespace n ON n.oid = c.relnamespace
         WHERE n.nspname = 'public' AND c.relkind IN ('r', 'p') AND NOT c.relispartition
           AND c.relname <> 'seaql_migrations'",
    );
    db.query_all(statement)
        .await
        .expect("table query")
        .iter()
        .map(|row| row.try_get("", "name").expect("name"))
        .collect()
}

async fn run_as(db: &DatabaseConnection, role: &str, sql: &str) -> Result<(), DbErr> {
    let transaction = db.begin().await?;
    transaction
        .execute_unprepared(&format!("SET LOCAL ROLE {role}"))
        .await?;
    let result = transaction.execute_unprepared(sql).await.map(|_| ());
    transaction.rollback().await?;
    result
}

#[tokio::test]
async fn sdn_controller_cannot_write_users() {
    let db = granted_database().await;
    run_as(&db, "csfx_sdn_controller", "SELECT 1 FROM networks")
        .await
        .expect("own tables stay readable");
    let denied = run_as(&db, "csfx_sdn_controller", "DELETE FROM \"user\"")
        .await
        .expect_err("users must be protected");
    assert!(denied.to_string().contains("permission denied"), "{denied}");
    for privilege in ["SELECT", "INSERT", "UPDATE", "DELETE"] {
        assert!(!allowed(&db, "csfx_sdn_controller", "user", privilege).await);
    }
}

#[tokio::test]
async fn no_service_role_can_change_audit_records() {
    let db = granted_database().await;
    for role in SERVICE_ROLES {
        for table in ["audit_log", "vault_audit"] {
            for privilege in ["UPDATE", "DELETE", "TRUNCATE"] {
                assert!(
                    !allowed(&db, role.name, table, privilege).await,
                    "role={} table={table} privilege={privilege}",
                    role.name
                );
            }
        }
        assert!(
            allowed(&db, role.name, "audit_log", "INSERT").await,
            "{}",
            role.name
        );
        assert_eq!(
            allowed(&db, role.name, "audit_log", "SELECT").await,
            role.reads_everything,
            "{}",
            role.name
        );
    }
}

#[tokio::test]
async fn failover_controller_cannot_undo_a_revocation() {
    let db = granted_database().await;
    let role = "csfx_failover_controller";
    for privilege in ["INSERT", "UPDATE", "DELETE", "TRUNCATE"] {
        assert!(!allowed(&db, role, "certificate_revocations", privilege).await);
    }
    execute(
        &db,
        "INSERT INTO certificate_revocations (id, serial_number, agent_id, revoked_at, reason)
         VALUES (gen_random_uuid(), -1, gen_random_uuid(), now() AT TIME ZONE 'utc', 'test')",
    )
    .await
    .expect("revocation must be stored");
    run_as(
        &db,
        role,
        "DO $$ BEGIN
             PERFORM prune_certificate_revocations('infinity');
             SET LOCAL ROLE csfx_registry;
             IF NOT EXISTS (SELECT 1 FROM certificate_revocations WHERE serial_number = -1) THEN
                 RAISE EXCEPTION 'recent revocation was pruned';
             END IF;
         END $$",
    )
    .await
    .expect("recent revocations must survive pruning");
}

#[tokio::test]
async fn every_table_has_a_writing_service() {
    let db = granted_database().await;
    for table in public_tables(&db).await {
        if TABLES_WITHOUT_CODE.contains(&table.as_str()) || table == TRIGGER_WRITTEN_TABLE {
            continue;
        }
        let mut writable = false;
        for role in SERVICE_ROLES {
            writable |= allowed(&db, role.name, &table, "INSERT").await;
        }
        assert!(writable, "no service role can write table={table}");
    }
}

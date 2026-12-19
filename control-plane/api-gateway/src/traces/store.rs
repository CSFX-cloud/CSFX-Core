use sea_orm::{ConnectionTrait, DatabaseConnection, DbErr, Statement, Value};
use serde_json::Value as Json;
use uuid::Uuid;

use super::otlp::SpanRow;

const COLUMNS: usize = 15;
const ROWS_PER_STATEMENT: usize = 1_000;
const INSERT_HEAD: &str = "INSERT INTO trace_spans (trace_id, span_id, parent_span_id, resource_group_id, workload_id, service, name, kind, start_time, duration_us, http_method, http_route, status_code, error, attributes) VALUES ";
const INSERT_TAIL: &str = " ON CONFLICT (resource_group_id, trace_id, span_id) DO NOTHING";

pub async fn insert(
    db: &DatabaseConnection,
    resource_group_id: Uuid,
    workload_id: Uuid,
    rows: &[SpanRow],
) -> Result<u64, DbErr> {
    let mut stored = 0;
    for chunk in rows.chunks(ROWS_PER_STATEMENT) {
        let values = chunk
            .iter()
            .flat_map(|row| row_values(row, resource_group_id, workload_id));
        let statement = Statement::from_sql_and_values(
            db.get_database_backend(),
            insert_sql(chunk.len()),
            values,
        );
        stored += db.execute(statement).await?.rows_affected();
    }
    Ok(stored)
}

fn insert_sql(rows: usize) -> String {
    let tuples: Vec<String> = (0..rows)
        .map(|row| {
            let placeholders: Vec<String> = (1..=COLUMNS)
                .map(|column| format!("${}", row * COLUMNS + column))
                .collect();
            format!("({})", placeholders.join(", "))
        })
        .collect();
    format!("{INSERT_HEAD}{}{INSERT_TAIL}", tuples.join(", "))
}

fn row_values(row: &SpanRow, resource_group_id: Uuid, workload_id: Uuid) -> [Value; COLUMNS] {
    [
        row.trace_id.clone().into(),
        row.span_id.clone().into(),
        row.parent_span_id.clone().into(),
        resource_group_id.into(),
        workload_id.into(),
        row.service.clone().into(),
        row.name.clone().into(),
        row.kind.into(),
        row.start_time.into(),
        row.duration_us.into(),
        row.http_method.clone().into(),
        row.http_route.clone().into(),
        row.status_code.into(),
        row.error.into(),
        Json::Object(row.attributes.clone()).into(),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn placeholders_number_every_column_of_every_row() {
        let sql = insert_sql(2);
        assert!(sql.contains("($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15)"));
        assert!(sql.contains("($16, $17,"));
        assert!(sql.contains("$30)"));
        assert!(sql.ends_with(INSERT_TAIL));
    }
}

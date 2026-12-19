use chrono::{NaiveDateTime, Timelike};
use sea_orm::{DatabaseConnection, DbErr, FromQueryResult, JsonValue, Statement, Value};
use uuid::Uuid;

#[derive(Debug, Clone, PartialEq)]
pub enum Scope {
    All,
    Groups(Vec<Uuid>),
}

#[derive(Debug, Clone)]
pub struct SpanFilter {
    pub scope: Scope,
    pub from: NaiveDateTime,
    pub service: Option<String>,
    pub search: Option<String>,
}

impl SpanFilter {
    pub fn new(
        scope: Scope,
        from: NaiveDateTime,
        service: Option<String>,
        search: Option<String>,
    ) -> Self {
        let present = |value: Option<String>| {
            value
                .map(|text| text.trim().to_string())
                .filter(|text| !text.is_empty())
        };
        Self {
            scope,
            from: from.with_nanosecond(0).unwrap_or(from),
            service: present(service),
            search: present(search),
        }
    }
}

#[derive(Default)]
pub struct Params {
    values: Vec<Value>,
}

impl Params {
    pub fn bind(&mut self, value: impl Into<Value>) -> String {
        self.values.push(value.into());
        format!("${}", self.values.len())
    }

    pub fn statement(self, db: &DatabaseConnection, sql: String) -> Statement {
        Statement::from_sql_and_values(
            sea_orm::ConnectionTrait::get_database_backend(db),
            sql,
            self.values,
        )
    }
}

pub fn scope_clause(params: &mut Params, scope: &Scope) -> String {
    match scope {
        Scope::All => "TRUE".to_string(),
        Scope::Groups(groups) if groups.is_empty() => "FALSE".to_string(),
        Scope::Groups(groups) => {
            let placeholders: Vec<String> =
                groups.iter().map(|group| params.bind(*group)).collect();
            format!("resource_group_id IN ({})", placeholders.join(", "))
        }
    }
}

pub fn window_clause(params: &mut Params, filter: &SpanFilter) -> String {
    format!(
        "{} AND start_time >= {}",
        scope_clause(params, &filter.scope),
        params.bind(filter.from)
    )
}

fn escape_like(text: &str) -> String {
    text.replace('\\', "\\\\")
        .replace('%', "\\%")
        .replace('_', "\\_")
}

pub fn like_pattern(search: &str) -> String {
    format!("%{}%", escape_like(search))
}

pub fn prefix_pattern(search: &str) -> String {
    format!("{}%", escape_like(search))
}

pub async fn services(db: &DatabaseConnection, filter: &SpanFilter) -> Result<Vec<String>, DbErr> {
    #[derive(FromQueryResult)]
    struct Service {
        service: String,
    }
    let mut params = Params::default();
    let window = window_clause(&mut params, filter);
    let sql = format!(
        "SELECT DISTINCT service FROM trace_spans WHERE {window} ORDER BY service LIMIT 200"
    );
    let rows = Service::find_by_statement(params.statement(db, sql))
        .all(db)
        .await?;
    Ok(rows.into_iter().map(|row| row.service).collect())
}

pub fn attribute_text(value: &JsonValue) -> String {
    value
        .as_str()
        .map_or_else(|| value.to_string(), str::to_string)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn group_scopes_bind_every_group() {
        let mut params = Params::default();
        let groups = vec![Uuid::new_v4(), Uuid::new_v4()];
        assert_eq!(
            scope_clause(&mut params, &Scope::Groups(groups)),
            "resource_group_id IN ($1, $2)"
        );
        assert_eq!(params.values.len(), 2);
    }

    #[test]
    fn empty_and_unrestricted_scopes_need_no_parameters() {
        let mut params = Params::default();
        assert_eq!(scope_clause(&mut params, &Scope::Groups(vec![])), "FALSE");
        assert_eq!(scope_clause(&mut params, &Scope::All), "TRUE");
        assert!(params.values.is_empty());
    }

    #[test]
    fn filters_drop_blank_text_and_sub_second_precision() {
        let from = chrono::DateTime::from_timestamp(1_766_000_000, 123_456_789)
            .unwrap()
            .naive_utc();
        let filter = SpanFilter::new(Scope::All, from, Some("  ".into()), Some(" api ".into()));
        assert_eq!(filter.from.nanosecond(), 0);
        assert_eq!(filter.service, None);
        assert_eq!(filter.search.as_deref(), Some("api"));
    }

    #[test]
    fn like_wildcards_in_searches_are_escaped() {
        assert_eq!(like_pattern("50%_off\\"), "%50\\%\\_off\\\\%");
        assert_eq!(prefix_pattern("ab%"), "ab\\%%");
    }
}

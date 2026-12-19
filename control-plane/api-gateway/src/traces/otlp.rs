use chrono::{DateTime, Duration, NaiveDateTime};
use opentelemetry_proto::tonic::collector::trace::v1::ExportTraceServiceRequest;
use opentelemetry_proto::tonic::common::v1::{any_value::Value, KeyValue};
use opentelemetry_proto::tonic::trace::v1::{span::SpanKind, status::StatusCode, Span};
use prost::Message;
use serde_json::{Map, Value as Json};

use super::redact;

const TRACE_ID_BYTES: usize = 16;
const SPAN_ID_BYTES: usize = 8;
const MAX_SPANS: usize = 2_000;
const MAX_ATTRIBUTES: usize = 64;
const MAX_RESOURCE_ATTRIBUTES: usize = 16;
const MAX_TEXT_CHARS: usize = 1024;
const MAX_RESOURCE_TEXT_CHARS: usize = 256;
const MAX_SPAN_AGE_DAYS: i64 = 7;
const MAX_CLOCK_SKEW_MINUTES: i64 = 60;
const SERVER_ERROR_STATUS: i64 = 500;
const NANOS_PER_MICRO: u64 = 1_000;
const NANOS_PER_SECOND: u64 = 1_000_000_000;
const UNKNOWN_SERVICE: &str = "unknown_service";

#[derive(Debug, Clone, PartialEq)]
pub struct SpanRow {
    pub trace_id: String,
    pub span_id: String,
    pub parent_span_id: Option<String>,
    pub service: String,
    pub name: String,
    pub kind: &'static str,
    pub start_time: NaiveDateTime,
    pub duration_us: i64,
    pub http_method: Option<String>,
    pub http_route: Option<String>,
    pub status_code: Option<i32>,
    pub error: bool,
    pub attributes: Map<String, Json>,
}

#[derive(Debug)]
pub enum DecodeError {
    Malformed(prost::DecodeError),
    TooManySpans(usize),
}

impl std::fmt::Display for DecodeError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Malformed(error) => write!(formatter, "malformed otlp export: {error}"),
            Self::TooManySpans(count) => write!(
                formatter,
                "export holds {count} spans, limit is {MAX_SPANS}"
            ),
        }
    }
}

struct Window {
    earliest: NaiveDateTime,
    latest: NaiveDateTime,
}

impl Window {
    fn around(now: NaiveDateTime) -> Self {
        Self {
            earliest: now - Duration::days(MAX_SPAN_AGE_DAYS),
            latest: now + Duration::minutes(MAX_CLOCK_SKEW_MINUTES),
        }
    }

    fn admits(&self, start: NaiveDateTime, end: NaiveDateTime) -> bool {
        start >= self.earliest && end <= self.latest && start <= end
    }
}

pub fn decode(body: &[u8], now: NaiveDateTime) -> Result<Vec<SpanRow>, DecodeError> {
    let request = ExportTraceServiceRequest::decode(body).map_err(DecodeError::Malformed)?;
    let total: usize = request
        .resource_spans
        .iter()
        .flat_map(|resource_spans| &resource_spans.scope_spans)
        .map(|scope_spans| scope_spans.spans.len())
        .sum();
    if total > MAX_SPANS {
        return Err(DecodeError::TooManySpans(total));
    }
    let window = Window::around(now);
    let mut rows = Vec::with_capacity(total);
    for resource_spans in request.resource_spans {
        let mut resource = resource_spans
            .resource
            .map(|resource| {
                attributes(
                    &resource.attributes,
                    MAX_RESOURCE_ATTRIBUTES,
                    MAX_RESOURCE_TEXT_CHARS,
                )
            })
            .unwrap_or_default();
        let resource_db_system = text(resource.get("db.system"));
        redact::redact_attributes(&mut resource, resource_db_system.as_deref());
        let service =
            text(resource.get("service.name")).unwrap_or_else(|| UNKNOWN_SERVICE.to_string());
        for scope_spans in resource_spans.scope_spans {
            rows.extend(
                scope_spans
                    .spans
                    .iter()
                    .filter_map(|span| row(span, &service, &resource, &window)),
            );
        }
    }
    Ok(rows)
}

fn row(
    span: &Span,
    service: &str,
    resource: &Map<String, Json>,
    window: &Window,
) -> Option<SpanRow> {
    if span.trace_id.len() != TRACE_ID_BYTES || span.span_id.len() != SPAN_ID_BYTES {
        return None;
    }
    let parent_span_id = match span.parent_span_id.len() {
        0 => None,
        SPAN_ID_BYTES => Some(hex(&span.parent_span_id)),
        _ => return None,
    };
    let start_time = timestamp(span.start_time_unix_nano)?;
    if !window.admits(start_time, timestamp(span.end_time_unix_nano)?) {
        return None;
    }
    let mut own = attributes(&span.attributes, span.attributes.len(), MAX_TEXT_CHARS);
    let db_system = text(own.get("db.system").or_else(|| resource.get("db.system")));
    redact::redact_attributes(&mut own, db_system.as_deref());
    let lookup = |key: &str| own.get(key).or_else(|| resource.get(key));
    let status_code = integer(lookup("http.response.status_code"))
        .or_else(|| integer(lookup("http.status_code")));
    let http_method = text(lookup("http.request.method")).or_else(|| text(lookup("http.method")));
    let http_route = text(lookup("http.route"));
    let failed = span
        .status
        .as_ref()
        .is_some_and(|status| status.code == StatusCode::Error as i32);
    Some(SpanRow {
        trace_id: hex(&span.trace_id),
        span_id: hex(&span.span_id),
        parent_span_id,
        service: clip(service, MAX_TEXT_CHARS),
        name: clip(
            &redact::redact_name(&span.name, db_system.as_deref()),
            MAX_TEXT_CHARS,
        ),
        kind: kind(span.kind),
        start_time,
        duration_us: (span
            .end_time_unix_nano
            .saturating_sub(span.start_time_unix_nano)
            / NANOS_PER_MICRO) as i64,
        http_method,
        http_route,
        status_code: status_code.and_then(|code| i32::try_from(code).ok()),
        error: failed || status_code.is_some_and(|code| code >= SERVER_ERROR_STATUS),
        attributes: merged(own.into_iter().take(MAX_ATTRIBUTES).collect(), resource),
    })
}

fn merged(mut own: Map<String, Json>, resource: &Map<String, Json>) -> Map<String, Json> {
    for (key, value) in resource {
        if own.len() >= MAX_ATTRIBUTES {
            break;
        }
        own.entry(key.clone()).or_insert_with(|| value.clone());
    }
    own
}

fn kind(value: i32) -> &'static str {
    match SpanKind::try_from(value).unwrap_or(SpanKind::Unspecified) {
        SpanKind::Server => "server",
        SpanKind::Client => "client",
        SpanKind::Producer => "producer",
        SpanKind::Consumer => "consumer",
        SpanKind::Internal | SpanKind::Unspecified => "internal",
    }
}

fn timestamp(unix_nanos: u64) -> Option<NaiveDateTime> {
    let seconds = i64::try_from(unix_nanos / NANOS_PER_SECOND).ok()?;
    DateTime::from_timestamp(seconds, (unix_nanos % NANOS_PER_SECOND) as u32)
        .map(|time| time.naive_utc())
}

fn attributes(pairs: &[KeyValue], limit: usize, chars: usize) -> Map<String, Json> {
    pairs
        .iter()
        .filter_map(|pair| {
            Some((
                clip(&pair.key, chars),
                json(pair.value.as_ref()?.value.as_ref()?, chars)?,
            ))
        })
        .take(limit)
        .collect()
}

fn json(value: &Value, chars: usize) -> Option<Json> {
    match value {
        Value::StringValue(text) => Some(Json::String(clip(text, chars))),
        Value::BoolValue(flag) => Some(Json::Bool(*flag)),
        Value::IntValue(number) => Some(Json::from(*number)),
        Value::DoubleValue(number) => serde_json::Number::from_f64(*number).map(Json::Number),
        Value::ArrayValue(array) => {
            let items: Vec<Json> = array
                .values
                .iter()
                .filter_map(|item| json(item.value.as_ref()?, chars))
                .collect();
            Some(Json::String(clip(&Json::Array(items).to_string(), chars)))
        }
        Value::KvlistValue(_) | Value::BytesValue(_) | Value::StringValueStrindex(_) => None,
    }
}

fn text(value: Option<&Json>) -> Option<String> {
    value.and_then(Json::as_str).map(str::to_string)
}

fn integer(value: Option<&Json>) -> Option<i64> {
    match value? {
        Json::Number(number) => number.as_i64(),
        Json::String(text) => text.parse().ok(),
        _ => None,
    }
}

fn clip(text: &str, chars: usize) -> String {
    text.chars().take(chars).collect()
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use opentelemetry_proto::tonic::common::v1::AnyValue;
    use opentelemetry_proto::tonic::resource::v1::Resource;
    use opentelemetry_proto::tonic::trace::v1::{ResourceSpans, ScopeSpans, Status};

    const START: u64 = 1_766_140_000_000_000_000;

    fn now() -> NaiveDateTime {
        timestamp(START).unwrap()
    }

    fn attribute(key: &str, value: Value) -> KeyValue {
        KeyValue {
            key: key.to_string(),
            value: Some(AnyValue { value: Some(value) }),
            ..Default::default()
        }
    }

    fn span(span_id: u8, parent: Option<u8>, attributes: Vec<KeyValue>) -> Span {
        Span {
            trace_id: vec![7; TRACE_ID_BYTES],
            span_id: vec![span_id; SPAN_ID_BYTES],
            parent_span_id: parent.map(|id| vec![id; SPAN_ID_BYTES]).unwrap_or_default(),
            name: "GET /orders".to_string(),
            kind: SpanKind::Server as i32,
            start_time_unix_nano: START,
            end_time_unix_nano: START + 42_000_000,
            attributes,
            ..Default::default()
        }
    }

    fn encode(spans: Vec<Span>) -> Vec<u8> {
        ExportTraceServiceRequest {
            resource_spans: vec![ResourceSpans {
                resource: Some(Resource {
                    attributes: vec![attribute(
                        "service.name",
                        Value::StringValue("orders".into()),
                    )],
                    ..Default::default()
                }),
                scope_spans: vec![ScopeSpans {
                    spans,
                    ..Default::default()
                }],
                ..Default::default()
            }],
        }
        .encode_to_vec()
    }

    #[test]
    fn server_spans_carry_http_fields_and_resource_service() {
        let attributes = vec![
            attribute("http.request.method", Value::StringValue("GET".into())),
            attribute("http.route", Value::StringValue("/orders".into())),
            attribute("http.response.status_code", Value::IntValue(200)),
        ];
        let rows = decode(&encode(vec![span(1, None, attributes)]), now()).unwrap();
        let row = &rows[0];
        assert_eq!(row.service, "orders");
        assert_eq!(row.trace_id, "07".repeat(TRACE_ID_BYTES));
        assert_eq!(row.parent_span_id, None);
        assert_eq!(row.kind, "server");
        assert_eq!(row.duration_us, 42_000);
        assert_eq!(row.http_method.as_deref(), Some("GET"));
        assert_eq!(row.http_route.as_deref(), Some("/orders"));
        assert_eq!(row.status_code, Some(200));
        assert!(!row.error);
        assert_eq!(row.attributes["service.name"], "orders");
    }

    #[test]
    fn error_status_and_server_errors_mark_spans_failed() {
        let mut failed = span(1, None, vec![]);
        failed.status = Some(Status {
            code: StatusCode::Error as i32,
            ..Default::default()
        });
        let server_error = span(
            2,
            Some(1),
            vec![attribute(
                "http.status_code",
                Value::StringValue("503".into()),
            )],
        );
        let rows = decode(&encode(vec![failed, server_error]), now()).unwrap();
        assert!(rows.iter().all(|row| row.error));
        assert_eq!(rows[1].parent_span_id, Some("01".repeat(SPAN_ID_BYTES)));
    }

    #[test]
    fn malformed_ids_are_dropped() {
        let mut short = span(1, None, vec![]);
        short.span_id = vec![1; 3];
        let mut bad_parent = span(2, None, vec![]);
        bad_parent.parent_span_id = vec![1; 5];
        assert!(decode(&encode(vec![short, bad_parent]), now())
            .unwrap()
            .is_empty());
    }

    #[test]
    fn long_values_are_clipped_and_attribute_count_is_capped() {
        let mut attributes: Vec<KeyValue> = (0..100)
            .map(|index| attribute(&format!("k{index:03}"), Value::BoolValue(true)))
            .collect();
        attributes.push(attribute(
            "db.statement",
            Value::StringValue("x".repeat(5000)),
        ));
        let rows = decode(&encode(vec![span(1, None, attributes)]), now()).unwrap();
        assert_eq!(rows[0].attributes.len(), MAX_ATTRIBUTES);
        assert!(rows[0].attributes.values().all(|value| value
            .as_str()
            .is_none_or(|text| text.chars().count() <= MAX_TEXT_CHARS)));
    }

    #[test]
    fn http_fields_survive_attribute_truncation() {
        let mut attributes: Vec<KeyValue> = (0..100)
            .map(|index| attribute(&format!("a{index:03}"), Value::BoolValue(true)))
            .collect();
        attributes.push(attribute(
            "http.route",
            Value::StringValue("/orders".into()),
        ));
        let rows = decode(&encode(vec![span(1, None, attributes)]), now()).unwrap();
        assert_eq!(rows[0].http_route.as_deref(), Some("/orders"));
    }

    #[test]
    fn resource_attributes_are_capped_before_they_are_shared() {
        let mut request =
            ExportTraceServiceRequest::decode(encode(vec![span(1, None, vec![])]).as_slice())
                .unwrap();
        let resource = request.resource_spans[0].resource.as_mut().unwrap();
        resource.attributes.extend((0..500).map(|index| {
            attribute(
                &format!("r{index:03}"),
                Value::StringValue("v".repeat(2000)),
            )
        }));
        let rows = decode(&request.encode_to_vec(), now()).unwrap();
        let shared: Vec<&Json> = rows[0]
            .attributes
            .iter()
            .filter(|(key, _)| key.starts_with('r'))
            .map(|(_, value)| value)
            .collect();
        assert!(shared.len() < MAX_RESOURCE_ATTRIBUTES);
        assert!(shared
            .iter()
            .all(|value| value.as_str().unwrap().chars().count() == MAX_RESOURCE_TEXT_CHARS));
    }

    #[test]
    fn oversized_exports_are_refused_before_rows_are_built() {
        let spans = (0..=MAX_SPANS)
            .map(|index| span((index % 200) as u8, None, vec![]))
            .collect();
        assert!(
            matches!(decode(&encode(spans), now()), Err(DecodeError::TooManySpans(count)) if count == MAX_SPANS + 1)
        );
    }

    #[test]
    fn spans_outside_the_accepted_window_are_dropped() {
        let mut future = span(1, None, vec![]);
        future.start_time_unix_nano = START + 2 * 3_600 * NANOS_PER_SECOND;
        future.end_time_unix_nano = future.start_time_unix_nano + 1;
        let mut ancient = span(2, None, vec![]);
        ancient.start_time_unix_nano = START - 8 * 86_400 * NANOS_PER_SECOND;
        let mut reversed = span(3, None, vec![]);
        reversed.end_time_unix_nano = START - 1;
        assert!(decode(&encode(vec![future, ancient, reversed]), now())
            .unwrap()
            .is_empty());
    }

    #[test]
    fn garbage_is_a_decode_error() {
        assert!(decode(&[0xff, 0xff, 0xff], now()).is_err());
    }
}

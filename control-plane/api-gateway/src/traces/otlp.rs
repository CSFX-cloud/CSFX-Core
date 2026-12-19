use chrono::{DateTime, NaiveDateTime};
use opentelemetry_proto::tonic::collector::trace::v1::ExportTraceServiceRequest;
use opentelemetry_proto::tonic::common::v1::{any_value::Value, KeyValue};
use opentelemetry_proto::tonic::trace::v1::{span::SpanKind, status::StatusCode, Span};
use prost::Message;
use serde_json::{Map, Value as Json};

const TRACE_ID_BYTES: usize = 16;
const SPAN_ID_BYTES: usize = 8;
const MAX_ATTRIBUTES: usize = 64;
const MAX_TEXT_CHARS: usize = 1024;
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

pub fn decode(body: &[u8]) -> Result<Vec<SpanRow>, prost::DecodeError> {
    let request = ExportTraceServiceRequest::decode(body)?;
    let mut rows = Vec::new();
    for resource_spans in request.resource_spans {
        let resource = resource_spans
            .resource
            .map(|resource| attributes(&resource.attributes))
            .unwrap_or_default();
        let service =
            text(resource.get("service.name")).unwrap_or_else(|| UNKNOWN_SERVICE.to_string());
        for scope_spans in resource_spans.scope_spans {
            rows.extend(
                scope_spans
                    .spans
                    .iter()
                    .filter_map(|span| row(span, &service, &resource)),
            );
        }
    }
    Ok(rows)
}

fn row(span: &Span, service: &str, resource: &Map<String, Json>) -> Option<SpanRow> {
    if span.trace_id.len() != TRACE_ID_BYTES || span.span_id.len() != SPAN_ID_BYTES {
        return None;
    }
    let parent_span_id = match span.parent_span_id.len() {
        0 => None,
        SPAN_ID_BYTES => Some(hex(&span.parent_span_id)),
        _ => return None,
    };
    let mut merged = resource.clone();
    merged.extend(attributes(&span.attributes));
    merged = merged.into_iter().take(MAX_ATTRIBUTES).collect();
    let status_code = integer(merged.get("http.response.status_code"))
        .or_else(|| integer(merged.get("http.status_code")));
    let failed = span
        .status
        .as_ref()
        .is_some_and(|status| status.code == StatusCode::Error as i32);
    Some(SpanRow {
        trace_id: hex(&span.trace_id),
        span_id: hex(&span.span_id),
        parent_span_id,
        service: clip(service),
        name: clip(&span.name),
        kind: kind(span.kind),
        start_time: timestamp(span.start_time_unix_nano)?,
        duration_us: (span
            .end_time_unix_nano
            .saturating_sub(span.start_time_unix_nano)
            / NANOS_PER_MICRO) as i64,
        http_method: text(merged.get("http.request.method"))
            .or_else(|| text(merged.get("http.method"))),
        http_route: text(merged.get("http.route")),
        status_code: status_code.and_then(|code| i32::try_from(code).ok()),
        error: failed || status_code.is_some_and(|code| code >= SERVER_ERROR_STATUS),
        attributes: merged,
    })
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

fn attributes(pairs: &[KeyValue]) -> Map<String, Json> {
    pairs
        .iter()
        .filter_map(|pair| Some((clip(&pair.key), json(pair.value.as_ref()?.value.as_ref()?)?)))
        .collect()
}

fn json(value: &Value) -> Option<Json> {
    match value {
        Value::StringValue(text) => Some(Json::String(clip(text))),
        Value::BoolValue(flag) => Some(Json::Bool(*flag)),
        Value::IntValue(number) => Some(Json::from(*number)),
        Value::DoubleValue(number) => serde_json::Number::from_f64(*number).map(Json::Number),
        Value::ArrayValue(array) => {
            let items: Vec<Json> = array
                .values
                .iter()
                .filter_map(|item| json(item.value.as_ref()?))
                .collect();
            Some(Json::String(clip(&Json::Array(items).to_string())))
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

fn clip(text: &str) -> String {
    text.chars().take(MAX_TEXT_CHARS).collect()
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
        let rows = decode(&encode(vec![span(1, None, attributes)])).unwrap();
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
        let rows = decode(&encode(vec![failed, server_error])).unwrap();
        assert!(rows.iter().all(|row| row.error));
        assert_eq!(rows[1].parent_span_id, Some("01".repeat(SPAN_ID_BYTES)));
    }

    #[test]
    fn malformed_ids_are_dropped() {
        let mut short = span(1, None, vec![]);
        short.span_id = vec![1; 3];
        let mut bad_parent = span(2, None, vec![]);
        bad_parent.parent_span_id = vec![1; 5];
        assert!(decode(&encode(vec![short, bad_parent])).unwrap().is_empty());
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
        let rows = decode(&encode(vec![span(1, None, attributes)])).unwrap();
        assert_eq!(rows[0].attributes.len(), MAX_ATTRIBUTES);
        assert!(rows[0].attributes.values().all(|value| value
            .as_str()
            .is_none_or(|text| text.chars().count() <= MAX_TEXT_CHARS)));
    }

    #[test]
    fn garbage_is_a_decode_error() {
        assert!(decode(&[0xff, 0xff, 0xff]).is_err());
    }
}

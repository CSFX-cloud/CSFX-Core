use regex::{Captures, Regex};
use serde_json::{Map, Value as Json};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use std::sync::LazyLock;

pub const REDACTED: &str = "[redacted]";
const MASK: &str = "***";
const PLACEHOLDER: &str = "?";
const SENSITIVE_KEY_PARTS: [&str; 19] = [
    "authorization",
    "cookie",
    "password",
    "passwd",
    "secret",
    "token",
    "apikey",
    "api_key",
    "api-key",
    "private_key",
    "private-key",
    "access_key",
    "access-key",
    "credential",
    "session",
    "signature",
    "email",
    "command_args",
    "command_line",
];
const URL_KEYS: [&str; 5] = [
    "url.full",
    "url.query",
    "url.original",
    "http.url",
    "http.target",
];
const ADDRESS_KEYS: [&str; 7] = [
    "client.address",
    "source.address",
    "network.peer.address",
    "net.peer.ip",
    "net.sock.peer.addr",
    "http.client_ip",
    "x-forwarded-for",
];
const KEPT_IPV6_SEGMENTS: usize = 3;
const TOKEN_COUNT_SUFFIX: &str = "_tokens";
const STATEMENT_KEYS: [&str; 2] = ["db.statement", "db.query.text"];
const COMMAND_ONLY_SYSTEMS: [&str; 2] = ["redis", "valkey"];
const CARD_MIN_DIGITS: usize = 13;
const CARD_MAX_DIGITS: usize = 19;

static TOKENS: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(concat!(
        r"(?s)eyJ[A-Za-z0-9_-]{5,}\.[A-Za-z0-9_-]{5,}\.[A-Za-z0-9_-]*",
        r"|(?i:\b(?:bearer|basic)\s+[A-Za-z0-9._~+/=-]{8,})",
        r"|\b(?:AKIA|ASIA)[0-9A-Z]{16}\b",
        r"|-----BEGIN [A-Z ]*PRIVATE KEY-----.*?(?:-----END [A-Z ]*PRIVATE KEY-----|$)",
        r"|\b(?:gh[pousr]_[A-Za-z0-9]{30,}|xox[abprs]-[A-Za-z0-9-]{10,}|sk_live_[A-Za-z0-9]{16,})",
    ))
    .expect("token pattern must compile")
});
static EMAIL: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"[A-Za-z0-9._%+-]+@[A-Za-z0-9-]+(?:\.[A-Za-z0-9-]+)*\.[A-Za-z]{2,}")
        .expect("email pattern must compile")
});
static CARD: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\b\d(?:[ -]?\d){12,18}\b").expect("card pattern must compile"));
static QUERY_VALUE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"([?&;][^=&#;\s]+)=([^&#;\s]*)").expect("query pattern must compile")
});
static SQL_LITERAL: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"\$\d+|'(?:[^']|'')*'|\b\d+(?:\.\d+)?\b").expect("sql pattern must compile")
});

pub fn redact_attributes(attributes: &mut Map<String, Json>, db_system: Option<&str>) {
    let command_only = db_system.is_some_and(|system| COMMAND_ONLY_SYSTEMS.contains(&system));
    for (key, value) in attributes.iter_mut() {
        *value = redact_value(key, value, command_only);
    }
}

pub fn redact_name(name: &str, db_system: Option<&str>) -> String {
    match db_system {
        Some(system) if COMMAND_ONLY_SYSTEMS.contains(&system) => command_only(name),
        Some(_) => scrub(&sanitize_statement(name)),
        None => scrub(&mask_query(name)),
    }
}

fn redact_value(key: &str, value: &Json, command_only_statement: bool) -> Json {
    if is_sensitive_key(key) {
        return Json::String(REDACTED.to_string());
    }
    let Some(text) = value.as_str() else {
        return value.clone();
    };
    let shaped = if STATEMENT_KEYS.contains(&key) {
        if command_only_statement {
            command_only(text)
        } else {
            sanitize_statement(text)
        }
    } else if URL_KEYS.contains(&key) {
        mask_query(text)
    } else if is_address_key(key) {
        anonymize_addresses(text)
    } else {
        text.to_string()
    };
    Json::String(scrub(&shaped))
}

fn is_address_key(key: &str) -> bool {
    let lowered = key.to_ascii_lowercase();
    ADDRESS_KEYS.iter().any(|part| lowered.ends_with(part)) || lowered.ends_with("x-real-ip")
}

fn anonymize_addresses(text: &str) -> String {
    text.split(',')
        .map(|entry| match entry.trim().parse::<IpAddr>() {
            Ok(address) => anonymize(address).to_string(),
            Err(_) => entry.trim().to_string(),
        })
        .collect::<Vec<_>>()
        .join(", ")
}

fn anonymize(address: IpAddr) -> IpAddr {
    match address {
        IpAddr::V4(v4) => {
            let [a, b, c, _] = v4.octets();
            IpAddr::V4(Ipv4Addr::new(a, b, c, 0))
        }
        IpAddr::V6(v6) => {
            let mut segments = v6.segments();
            segments[KEPT_IPV6_SEGMENTS..].fill(0);
            IpAddr::V6(Ipv6Addr::from(segments))
        }
    }
}

fn is_sensitive_key(key: &str) -> bool {
    let lowered = key.to_ascii_lowercase();
    !lowered.ends_with(TOKEN_COUNT_SUFFIX)
        && SENSITIVE_KEY_PARTS
            .iter()
            .any(|part| lowered.contains(part))
}

fn mask_query(text: &str) -> String {
    QUERY_VALUE
        .replace_all(text, format!("$1={MASK}"))
        .into_owned()
}

fn sanitize_statement(statement: &str) -> String {
    SQL_LITERAL
        .replace_all(statement, |captures: &Captures| {
            let literal = &captures[0];
            if literal.starts_with('$') {
                literal.to_string()
            } else {
                PLACEHOLDER.to_string()
            }
        })
        .into_owned()
}

fn command_only(statement: &str) -> String {
    let mut words = statement.split_whitespace();
    let command = words.next().unwrap_or_default();
    match words.next() {
        Some(_) => format!("{command} {PLACEHOLDER}"),
        None => command.to_string(),
    }
}

fn scrub(text: &str) -> String {
    let without_tokens = TOKENS.replace_all(text, REDACTED);
    let without_emails = EMAIL.replace_all(&without_tokens, REDACTED);
    CARD.replace_all(&without_emails, |captures: &Captures| {
        let candidate = &captures[0];
        if is_card_number(candidate) {
            REDACTED.to_string()
        } else {
            candidate.to_string()
        }
    })
    .into_owned()
}

fn is_card_number(candidate: &str) -> bool {
    let digits: Vec<u32> = candidate.chars().filter_map(|c| c.to_digit(10)).collect();
    if !(CARD_MIN_DIGITS..=CARD_MAX_DIGITS).contains(&digits.len()) {
        return false;
    }
    let sum: u32 = digits
        .iter()
        .rev()
        .enumerate()
        .map(|(index, digit)| match index % 2 {
            0 => *digit,
            _ if *digit * 2 > 9 => *digit * 2 - 9,
            _ => *digit * 2,
        })
        .sum();
    sum.is_multiple_of(10)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn redacted(attributes: Json) -> Map<String, Json> {
        let mut map = attributes.as_object().unwrap().clone();
        let system = map
            .get("db.system")
            .and_then(Json::as_str)
            .map(str::to_string);
        redact_attributes(&mut map, system.as_deref());
        map
    }

    #[test]
    fn sensitive_keys_lose_their_values() {
        let map = redacted(json!({
            "http.request.header.authorization": "Basic dXNlcjpwYXNz",
            "http.request.header.cookie": "sid=1",
            "myapp.password_hint": "first pet",
            "app.retry_count": 3,
            "gen_ai.usage.input_tokens": 812,
            "http.route": "/orders",
        }));
        assert_eq!(map["http.request.header.authorization"], REDACTED);
        assert_eq!(map["http.request.header.cookie"], REDACTED);
        assert_eq!(map["myapp.password_hint"], REDACTED);
        assert_eq!(map["app.retry_count"], 3);
        assert_eq!(map["gen_ai.usage.input_tokens"], 812);
        assert_eq!(map["http.route"], "/orders");
    }

    #[test]
    fn query_values_are_masked_but_names_stay() {
        let map =
            redacted(json!({ "url.full": "https://shop.example/login?token=abc&user=x#top" }));
        assert_eq!(
            map["url.full"],
            "https://shop.example/login?token=***&user=***#top"
        );
    }

    #[test]
    fn sql_literals_become_placeholders() {
        let map = redacted(json!({
            "db.system": "postgresql",
            "db.statement": "SELECT * FROM users WHERE email = 'a@b.de' AND id = 42 AND name = 'O''Brien' AND org = $1 AND table2.x = 3.5",
        }));
        assert_eq!(
            map["db.statement"],
            "SELECT * FROM users WHERE email = ? AND id = ? AND name = ? AND org = $1 AND table2.x = ?"
        );
    }

    #[test]
    fn key_value_store_commands_keep_only_the_command() {
        let map = redacted(
            json!({ "db.system": "redis", "db.statement": "SET session:9c21 secret-value" }),
        );
        assert_eq!(map["db.statement"], "SET ?");
        assert_eq!(
            redact_name("GET cart:7f3a", map.get("db.system").and_then(Json::as_str)),
            "GET ?"
        );
    }

    #[test]
    fn known_token_shapes_are_removed_anywhere() {
        let jwt = "eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiIxMjM0NSJ9.c2lnbmF0dXJl";
        let map = redacted(json!({
            "exception.message": format!("token {jwt} rejected"),
            "app.note": "used AKIAABCDEFGHIJKLMNOP and Bearer abcdefghijkl12345",
            "app.key_file": "-----BEGIN PRIVATE KEY-----\nMIIE\n-----END PRIVATE KEY-----",
        }));
        assert_eq!(
            map["exception.message"],
            format!("token {REDACTED} rejected")
        );
        assert_eq!(map["app.note"], format!("used {REDACTED} and {REDACTED}"));
        assert_eq!(map["app.key_file"], REDACTED);
    }

    #[test]
    fn only_luhn_valid_card_numbers_are_removed() {
        let map = redacted(
            json!({ "app.card": "paid with 4111 1111 1111 1111", "app.order": "order 1234567890123" }),
        );
        assert_eq!(map["app.card"], format!("paid with {REDACTED}"));
        assert_eq!(map["app.order"], "order 1234567890123");
    }

    #[test]
    fn client_addresses_are_cut_to_their_network() {
        let map = redacted(json!({
            "client.address": "203.0.113.57",
            "http.request.header.x-forwarded-for": "198.51.100.7, 2001:db8:85a3:1:2:3:4:5",
            "server.address": "payments-api",
        }));
        assert_eq!(map["client.address"], "203.0.113.0");
        assert_eq!(
            map["http.request.header.x-forwarded-for"],
            "198.51.100.0, 2001:db8:85a3::"
        );
        assert_eq!(map["server.address"], "payments-api");
    }

    #[test]
    fn personal_data_and_command_lines_are_removed() {
        let map = redacted(json!({
            "exception.message": "no account for jane.doe@example.com",
            "process.command_args": "[\"app\", \"--db-pass=hunter2\"]",
            "user.email": "jane@example.com",
        }));
        assert_eq!(
            map["exception.message"],
            format!("no account for {REDACTED}")
        );
        assert_eq!(map["process.command_args"], REDACTED);
        assert_eq!(map["user.email"], REDACTED);
    }

    #[test]
    fn span_names_follow_the_rules_of_their_span() {
        let sql = json!({ "db.system": "mysql" });
        assert_eq!(
            redact_name("SELECT * FROM t WHERE id = 7", sql["db.system"].as_str()),
            "SELECT * FROM t WHERE id = ?"
        );
        assert_eq!(
            redact_name("GET /reset?code=991", None),
            "GET /reset?code=***"
        );
    }
}

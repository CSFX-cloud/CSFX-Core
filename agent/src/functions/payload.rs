use axum::body::Bytes;
use axum::http::{HeaderMap, Method, StatusCode};
use csfx_agent_api::functions::{is_forwardable, REQUEST_ID_HEADER};

pub struct Invocation {
    pub method: Method,
    pub path_and_query: String,
    pub headers: HeaderMap,
    pub body: Bytes,
}

pub struct Reply {
    pub status: StatusCode,
    pub headers: HeaderMap,
    pub body: Bytes,
    pub log: Vec<u8>,
}

pub fn guest_facing(headers: &HeaderMap) -> HeaderMap {
    filtered(headers, |name| {
        is_forwardable(name) || name == REQUEST_ID_HEADER
    })
}

pub fn client_facing(headers: &HeaderMap) -> HeaderMap {
    filtered(headers, is_forwardable)
}

fn filtered(headers: &HeaderMap, keep: impl Fn(&str) -> bool) -> HeaderMap {
    headers
        .iter()
        .filter(|(name, _)| keep(name.as_str()))
        .map(|(name, value)| (name.clone(), value.clone()))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::http::header;
    use csfx_agent_api::functions::OUTCOME_HEADER;

    #[test]
    fn functions_neither_see_nor_forge_platform_headers() {
        let mut headers = HeaderMap::new();
        headers.insert(OUTCOME_HEADER, "node_capacity".parse().unwrap());
        headers.insert(REQUEST_ID_HEADER, "id".parse().unwrap());
        headers.insert(header::TRANSFER_ENCODING, "chunked".parse().unwrap());
        headers.append("set-cookie", "a=1".parse().unwrap());
        headers.append("set-cookie", "b=2".parse().unwrap());

        let reply = client_facing(&headers);
        assert_eq!(reply.len(), 2);
        assert_eq!(reply.get_all("set-cookie").iter().count(), 2);
        assert!(guest_facing(&headers).contains_key(REQUEST_ID_HEADER));
        assert!(!guest_facing(&headers).contains_key(OUTCOME_HEADER));
    }
}

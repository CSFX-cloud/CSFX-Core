use std::collections::HashMap;

use axum::http::{header, uri::PathAndQuery, HeaderMap, HeaderName, HeaderValue, Method};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use shared::env_secrets::{self, EnvSecretError};
use uuid::Uuid;

use super::dispatch::Call;

pub const MAX_STORED_BYTES: usize = 256 * 1024;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FunctionRequest {
    #[serde(default = "default_method")]
    pub method: String,
    #[serde(default = "default_path")]
    pub path: String,
    #[serde(default)]
    pub headers: HashMap<String, String>,
    #[serde(default)]
    pub body: String,
}

fn default_method() -> String {
    "POST".to_string()
}

fn default_path() -> String {
    "/".to_string()
}

impl FunctionRequest {
    pub fn call(&self) -> Option<Call> {
        let path_and_query: PathAndQuery = self.path.parse().ok()?;
        self.path.starts_with('/').then_some(())?;
        let mut headers = HeaderMap::new();
        for (name, value) in &self.headers {
            headers.insert(
                name.parse::<HeaderName>().ok()?,
                HeaderValue::from_str(value).ok()?,
            );
        }
        headers.remove(header::CONTENT_LENGTH);
        Some(Call {
            method: self.method.parse::<Method>().ok()?,
            path_and_query: path_and_query.to_string(),
            headers,
            body: self.body.clone().into(),
        })
    }

    pub fn is_storable(&self) -> bool {
        json!(self).to_string().len() <= MAX_STORED_BYTES
    }

    pub fn seal(&self, function_id: Uuid) -> Result<Value, EnvSecretError> {
        env_secrets::seal(&json!(self), &env_secrets::function_request(function_id))
    }

    pub fn open(stored: &Value, function_id: Uuid) -> Result<Self, EnvSecretError> {
        let opened = env_secrets::open(stored, &env_secrets::function_request(function_id))?;
        serde_json::from_value(opened).map_err(|_| EnvSecretError::Decrypt)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn request(value: Value) -> FunctionRequest {
        serde_json::from_value(value).unwrap()
    }

    #[test]
    fn calls_need_an_absolute_path_and_clean_headers() {
        let call = |value: Value| request(value).call();
        assert_eq!(call(json!({})).unwrap().method, Method::POST);
        assert!(call(json!({ "path": "http://evil/" })).is_none());
        assert!(call(json!({ "headers": { "a": "b\r\nc: d" } })).is_none());
    }

    #[test]
    fn only_small_requests_are_stored() {
        assert!(request(json!({ "body": "x" })).is_storable());
        assert!(!request(json!({ "body": "x".repeat(MAX_STORED_BYTES) })).is_storable());
    }
}

use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use uuid::Uuid;

pub const MAX_INSTANCES_HEADER: &str = "x-csfx-max-instances";
pub const REQUEST_ID_HEADER: &str = "x-csfx-request-id";
pub const OUTCOME_HEADER: &str = "x-csfx-function-outcome";
pub const INSTANCES_HEADER: &str = "x-csfx-function-instances";
pub const COLD_START_HEADER: &str = "x-csfx-function-cold-start";
pub const LOG_HEADER: &str = "x-csfx-function-log";
pub const MAX_PAYLOAD_BYTES: usize = 6 * 1024 * 1024;
pub const MAX_CODE_BYTES: usize = 10 * 1024 * 1024;
pub const START_ALLOWANCE_SECONDS: u64 = 120;

const INTERNAL_HEADER_PREFIX: &str = "x-csfx-";
const HOP_BY_HOP_HEADERS: [&str; 8] = [
    "connection",
    "keep-alive",
    "proxy-authenticate",
    "proxy-authorization",
    "te",
    "trailer",
    "transfer-encoding",
    "upgrade",
];

pub fn is_forwardable(header: &str) -> bool {
    !header.starts_with(INTERNAL_HEADER_PREFIX) && !HOP_BY_HOP_HEADERS.contains(&header)
}

pub fn ticket_scope(version_id: Uuid) -> String {
    format!("__function__{version_id}")
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum FunctionRuntime {
    Nodejs,
    Python,
    Image,
}

impl FunctionRuntime {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Nodejs => "nodejs",
            Self::Python => "python",
            Self::Image => "image",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        [Self::Nodejs, Self::Python, Self::Image]
            .into_iter()
            .find(|runtime| runtime.as_str() == value)
    }
}

#[derive(Clone, Serialize, Deserialize)]
pub struct FunctionSpec {
    pub runtime: FunctionRuntime,
    pub image: String,
    pub code_base64: Option<String>,
    pub env: HashMap<String, String>,
    pub memory_mib: u32,
    pub timeout_seconds: u32,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct WarmRequest {
    pub instances: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    Completed,
    Unregistered,
    InstanceLimit,
    NodeCapacity,
    Failed,
    TimedOut,
}

impl Outcome {
    const ALL: [Self; 6] = [
        Self::Completed,
        Self::Unregistered,
        Self::InstanceLimit,
        Self::NodeCapacity,
        Self::Failed,
        Self::TimedOut,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Completed => "completed",
            Self::Unregistered => "unregistered",
            Self::InstanceLimit => "instance_limit",
            Self::NodeCapacity => "node_capacity",
            Self::Failed => "failed",
            Self::TimedOut => "timed_out",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|outcome| outcome.as_str() == value)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_survive_a_round_trip() {
        for outcome in Outcome::ALL {
            assert_eq!(Outcome::parse(outcome.as_str()), Some(outcome));
        }
        assert_eq!(Outcome::parse("other"), None);
        for name in ["nodejs", "python", "image"] {
            assert_eq!(FunctionRuntime::parse(name).unwrap().as_str(), name);
            assert_eq!(
                serde_json::to_value(FunctionRuntime::parse(name)).unwrap(),
                name
            );
        }
        assert_eq!(FunctionRuntime::parse("ruby"), None);
    }
}

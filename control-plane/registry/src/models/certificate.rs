use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

pub use csfx_agent_api::{
    IssueCertificateRequest, IssueCertificateResponse, RotateCertificateRequest,
};

#[derive(Debug, Serialize, Deserialize)]
pub struct RevokeCertificateRequest {
    pub reason: String,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct CrlResponse {
    pub revoked_serials: Vec<i64>,
    pub generated_at: DateTime<Utc>,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct AgentEndpointResponse {
    pub agent_id: Uuid,
    pub hostname: String,
    pub ip_address: Option<String>,
    pub public_key_pem: Option<String>,
}

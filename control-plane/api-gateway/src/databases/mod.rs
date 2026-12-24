pub mod backup_storage;
pub mod certificate;
pub mod guest;
pub mod plan;
pub mod provision;
pub mod reconcile;
pub mod secrets;
pub mod spec;

use std::collections::BTreeMap;
use uuid::Uuid;

use crate::kubernetes::parse_images;

pub const KIND: &str = "database";
const IMAGES_VARIABLE: &str = "CSFX_POSTGRES_IMAGES";

pub fn images() -> BTreeMap<String, String> {
    parse_images(&std::env::var(IMAGES_VARIABLE).unwrap_or_default())
}

pub fn domain(resource_group_id: Uuid) -> String {
    format!("svc.{resource_group_id}.internal")
}

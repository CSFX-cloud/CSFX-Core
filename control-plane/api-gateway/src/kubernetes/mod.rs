pub mod config;
pub mod inspect;
pub mod pki;
pub mod plan;
pub mod reconcile;
pub mod spec;

use std::collections::BTreeMap;

pub const KIND: &str = "kubernetes";
const IMAGES_VARIABLE: &str = "CSFX_RKE2_IMAGES";

pub fn parse_images(value: &str) -> BTreeMap<String, String> {
    value
        .split(',')
        .filter_map(|entry| entry.trim().split_once('='))
        .filter(|(version, image)| !version.is_empty() && !image.is_empty())
        .map(|(version, image)| (version.to_string(), image.to_string()))
        .collect()
}

pub fn images() -> BTreeMap<String, String> {
    parse_images(&std::env::var(IMAGES_VARIABLE).unwrap_or_default())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn image_entries_need_a_version_and_a_reference() {
        let parsed = parse_images("v1.34=registry/rke2:v1.34, v1.33=,junk");

        assert_eq!(parsed.len(), 1);
        assert_eq!(parsed["v1.34"], "registry/rke2:v1.34");
    }
}

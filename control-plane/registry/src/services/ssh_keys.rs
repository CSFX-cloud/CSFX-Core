use std::collections::BTreeMap;

use reqwest::Method;
use serde_json::Value;
use shared::openbao::{OpenBao, OpenBaoError};

fn keys_of(mut response: Value) -> Result<BTreeMap<String, String>, OpenBaoError> {
    serde_json::from_value(response["data"]["data"].take()).map_err(|_| OpenBaoError::Decode)
}

pub async fn registered(
    openbao: &OpenBao,
    path: &str,
) -> Result<BTreeMap<String, String>, OpenBaoError> {
    match openbao.request(Method::GET, path, None).await {
        Err(OpenBaoError::Rejected { status: 404, .. }) => Ok(BTreeMap::new()),
        Err(error) => Err(error),
        Ok(response) => keys_of(response.ok_or(OpenBaoError::Decode)?),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn keys_are_read_by_name_and_damaged_entries_are_an_error() {
        let stored = json!({"data": {"data": {"alice": "sk-ssh-ed25519@openssh.com AAAA"}}});
        let keys = keys_of(stored).unwrap();
        assert_eq!(keys["alice"], "sk-ssh-ed25519@openssh.com AAAA");
        assert!(keys_of(json!({"data": {"data": {"alice": 1}}})).is_err());
        assert!(keys_of(json!({})).is_err());
    }
}

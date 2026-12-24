use serde_json::json;

use super::plan::DesiredNode;
use super::spec::ClusterSpec;

pub const API_PORT: u16 = 6443;
pub const SUPERVISOR_PORT: u16 = 9345;

pub fn render(spec: &ClusterSpec, node: &DesiredNode, vip: &str) -> String {
    let mut config = json!({ "node-name": node.name });
    if !node.is_first_server() {
        config["server"] = json!(format!("https://{vip}:{SUPERVISOR_PORT}"));
    }
    if node.is_server() {
        config["tls-san"] = json!([vip]);
        config["cni"] = json!("canal");
    }
    if let Some(pool) = spec.pools.iter().find(|pool| pool.name == node.pool) {
        let labels: Vec<String> = pool
            .labels
            .iter()
            .map(|(key, value)| format!("{key}={value}"))
            .collect();
        config["node-label"] = json!(labels);
        config["node-taint"] = json!(pool.taints);
    }
    config.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::kubernetes::plan::desired_nodes;
    use crate::kubernetes::spec::tests::spec;
    use serde_json::Value;

    fn config_of(index: usize) -> Value {
        let spec = spec(3, 1);
        let nodes = desired_nodes("k", &spec);
        serde_json::from_str(&render(&spec, &nodes[index], "10.20.0.254")).unwrap()
    }

    #[test]
    fn only_the_first_server_initialises_the_cluster() {
        assert!(config_of(0).get("server").is_none());
        assert_eq!(config_of(1)["server"], "https://10.20.0.254:9345");
        assert_eq!(config_of(3)["server"], "https://10.20.0.254:9345");
    }

    #[test]
    fn servers_certify_the_service_address_and_agents_do_not() {
        assert_eq!(config_of(0)["tls-san"], json!(["10.20.0.254"]));
        assert!(config_of(3).get("tls-san").is_none());
    }
}

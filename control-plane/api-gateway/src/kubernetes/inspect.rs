use serde::Serialize;

const PODS_MARKER: &str = "__CSFX_PODS__";
const SERVICES_MARKER: &str = "__CSFX_SERVICES__";

#[derive(Debug, Serialize, PartialEq, Eq)]
pub struct KubeNode {
    pub name: String,
    pub ready: bool,
    pub version: String,
}

#[derive(Debug, Serialize, PartialEq, Eq)]
pub struct KubePod {
    pub namespace: String,
    pub name: String,
    pub phase: String,
    pub node: String,
    pub ready: usize,
    pub containers: usize,
}

#[derive(Debug, Serialize, PartialEq, Eq)]
pub struct KubeService {
    pub namespace: String,
    pub name: String,
    pub kind: String,
    pub cluster_ip: String,
    pub ports: String,
}

#[derive(Debug, Serialize)]
pub struct ClusterContents {
    pub nodes: Vec<KubeNode>,
    pub pods: Vec<KubePod>,
    pub services: Vec<KubeService>,
}

fn node(line: &str) -> Option<KubeNode> {
    let mut fields = line.split_whitespace();
    Some(KubeNode {
        name: fields.next()?.to_string(),
        ready: fields.next()? == "True",
        version: fields.next()?.to_string(),
    })
}

fn pod(line: &str) -> Option<KubePod> {
    let mut fields = line.split_whitespace();
    let namespace = fields.next()?.to_string();
    let name = fields.next()?.to_string();
    let phase = fields.next()?.to_string();
    let node = fields.next()?.to_string();
    let states: Vec<&str> = fields.next()?.split(',').collect();
    Some(KubePod {
        namespace,
        name,
        phase,
        node,
        ready: states.iter().filter(|state| **state == "true").count(),
        containers: states.iter().filter(|state| **state != "<none>").count(),
    })
}

fn service(line: &str) -> Option<KubeService> {
    let mut fields = line.split_whitespace().map(str::to_string);
    Some(KubeService {
        namespace: fields.next()?,
        name: fields.next()?,
        kind: fields.next()?,
        cluster_ip: fields.next()?,
        ports: fields.next()?,
    })
}

pub fn parse(listing: &str) -> Option<ClusterContents> {
    let (nodes, rest) = listing.split_once(PODS_MARKER)?;
    let (pods, services) = rest.split_once(SERVICES_MARKER)?;
    Some(ClusterContents {
        nodes: nodes.lines().filter_map(node).collect(),
        pods: pods.lines().filter_map(pod).collect(),
        services: services.lines().filter_map(service).collect(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn listing_is_split_into_nodes_and_pods() {
        let listing = "\r\nk-server-0 True v1.37.4\n__CSFX_PODS__\nkube-system dns Running k-server-0 true,false\nkube-system job Pending <none> <none>\n__CSFX_SERVICES__\ndefault web ClusterIP 10.43.0.9 80,443\n";

        let contents = parse(listing).unwrap();

        assert!(contents.nodes[0].ready);
        assert_eq!(
            (contents.pods[0].ready, contents.pods[0].containers),
            (1, 2)
        );
        assert_eq!(contents.pods[1].containers, 0);
        assert_eq!(contents.services[0].ports, "80,443");
    }

    #[test]
    fn a_failed_listing_has_no_contents() {
        assert!(parse("The connection to the server was refused").is_none());
    }
}

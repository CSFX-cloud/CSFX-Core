use crate::backoff;
use crate::wireguard::{self, Peer};
use futures_util::{stream, StreamExt};
use std::time::Duration;
use tokio::net::TcpStream;
use tracing::warn;

const PROBE_PORT: u16 = 9;
const PROBE_SAMPLE_SIZE: usize = 64;
const MAX_PARALLEL_PROBES: usize = 256;
const PROBE_TIMEOUT: Duration = Duration::from_secs(2);

pub async fn in_mesh_minority() -> bool {
    minority_of(mesh_targets().await).await
}

async fn minority_of(targets: Vec<String>) -> bool {
    let sampled = sample(targets.clone(), PROBE_SAMPLE_SIZE);
    let sample_size = sampled.len();
    if count_reachable(sampled).await * 4 >= sample_size * 3 {
        return false;
    }
    let peers = targets.len();
    is_minority(count_reachable(targets).await, peers)
}

fn is_minority(reachable_peers: usize, peers: usize) -> bool {
    peers > 0 && (reachable_peers + 1) * 2 <= peers + 1
}

async fn mesh_targets() -> Vec<String> {
    match wireguard::load_peer_cache().await {
        Ok(peers) => probe_targets(&peers),
        Err(error) => {
            warn!(error = %error, "peer cache unreadable, assuming not isolated");
            Vec::new()
        }
    }
}

fn probe_targets(peers: &[Peer]) -> Vec<String> {
    peers
        .iter()
        .filter(|peer| peer.endpoint.is_some())
        .filter_map(|peer| peer.allowed_ips.strip_suffix("/32"))
        .map(|address| format!("{address}:{PROBE_PORT}"))
        .collect()
}

fn sample(mut targets: Vec<String>, limit: usize) -> Vec<String> {
    let count = limit.min(targets.len());
    for index in 0..count {
        let remaining = targets.len() - index;
        let offset = (backoff::random_unit() * remaining as f64) as usize;
        targets.swap(index, index + offset);
    }
    targets.truncate(count);
    targets
}

async fn count_reachable(targets: Vec<String>) -> usize {
    stream::iter(targets)
        .map(|target| async move { peer_answers(&target).await })
        .buffer_unordered(MAX_PARALLEL_PROBES)
        .filter(|reachable| std::future::ready(*reachable))
        .count()
        .await
}

async fn peer_answers(target: &str) -> bool {
    match tokio::time::timeout(PROBE_TIMEOUT, TcpStream::connect(target)).await {
        Ok(Ok(_)) => true,
        Ok(Err(error)) => error.kind() == std::io::ErrorKind::ConnectionRefused,
        Err(_) => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn peer(endpoint: Option<&str>, allowed_ips: &str) -> Peer {
        Peer {
            public_key: "key".to_string(),
            endpoint: endpoint.map(str::to_string),
            allowed_ips: allowed_ips.to_string(),
        }
    }

    #[test]
    fn only_mesh_peers_with_an_endpoint_are_probed() {
        let peers = vec![
            peer(Some("192.168.105.5:51820"), "10.100.0.3/32"),
            peer(None, "10.200.0.9/32"),
            peer(Some("203.0.113.7:51820"), "192.168.83.0/24"),
        ];
        assert_eq!(probe_targets(&peers), vec!["10.100.0.3:9".to_string()]);
    }

    #[test]
    fn a_probe_round_takes_at_most_the_sample_size_of_distinct_targets() {
        let targets: Vec<String> = (0..100).map(|n| n.to_string()).collect();
        let mut sampled = sample(targets.clone(), PROBE_SAMPLE_SIZE);
        assert!(sampled.iter().all(|target| targets.contains(target)));
        sampled.sort();
        sampled.dedup();
        assert_eq!(sampled.len(), PROBE_SAMPLE_SIZE);
    }

    #[test]
    fn small_meshes_are_probed_completely() {
        let mut sampled = sample(vec!["a".to_string(), "b".to_string()], PROBE_SAMPLE_SIZE);
        sampled.sort();
        assert_eq!(sampled, vec!["a".to_string(), "b".to_string()]);
    }

    #[test]
    fn half_of_the_fleet_or_less_is_a_minority() {
        assert!(is_minority(0, 1));
        assert!(!is_minority(1, 1));
        assert!(is_minority(0, 2));
        assert!(!is_minority(1, 2));
        assert!(is_minority(1, 3));
        assert!(is_minority(999, 2_999));
        assert!(!is_minority(1_999, 2_999));
    }

    fn zone(reachable: usize, silent: usize, address: &str) -> Vec<String> {
        std::iter::repeat_n(address.to_string(), reachable)
            .chain((0..silent).map(|n| format!("192.0.2.{}:9", n % 250 + 1)))
            .collect()
    }

    #[tokio::test]
    async fn a_separated_zone_is_a_minority_although_its_neighbours_answer() {
        let (_socket, address) = crate::testing::refusing_socket();
        let address = address.to_string();

        assert!(minority_of(zone(32, 67, &address)).await);
        assert!(!minority_of(zone(66, 33, &address)).await);
    }

    #[tokio::test]
    async fn a_node_without_known_peers_is_not_a_minority() {
        assert!(!minority_of(Vec::new()).await);
    }

    #[tokio::test]
    async fn listening_and_refusing_peers_count_as_reachable() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let open = listener.local_addr().unwrap().to_string();
        assert!(peer_answers(&open).await);
        drop(listener);
        assert!(peer_answers(&open).await);
    }
}

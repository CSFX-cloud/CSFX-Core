use crate::backoff;
use crate::wireguard::{self, Peer};
use std::time::{Duration, Instant};
use tokio::net::TcpStream;
use tokio::sync::OnceCell;
use tokio::task::JoinSet;
use tracing::warn;

const PROBE_PORT: u16 = 9;
const PROBE_SAMPLE_SIZE: usize = 8;
const PROBE_TIMEOUT: Duration = Duration::from_secs(2);

#[derive(Clone, Copy)]
pub struct Verdict {
    pub probed_at: Instant,
    pub isolated: bool,
}

pub type IsolationVerdict = OnceCell<Verdict>;

pub async fn sampled_verdict(verdict: &IsolationVerdict) -> Verdict {
    *verdict.get_or_init(probe_sample).await
}

async fn probe_sample() -> Verdict {
    let probed_at = Instant::now();
    let isolated = silent_after_escalation(mesh_targets().await).await;
    Verdict {
        probed_at,
        isolated,
    }
}

async fn silent_after_escalation(targets: Vec<String>) -> bool {
    all_silent(sample(targets.clone(), PROBE_SAMPLE_SIZE)).await && all_silent(targets).await
}

pub async fn isolated_from_all_peers() -> bool {
    all_silent(mesh_targets().await).await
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

async fn all_silent(targets: Vec<String>) -> bool {
    !targets.is_empty() && !any_reachable(targets).await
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

async fn any_reachable(targets: Vec<String>) -> bool {
    let mut probes = JoinSet::new();
    for target in targets {
        probes.spawn(async move { peer_answers(&target).await });
    }
    while let Some(outcome) = probes.join_next().await {
        if outcome.unwrap_or(false) {
            return true;
        }
    }
    false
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

    #[tokio::test]
    async fn one_live_peer_outside_the_sample_is_still_found() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let mut targets: Vec<String> = (1..40).map(|n| format!("192.0.2.{n}:9")).collect();
        targets.push(listener.local_addr().unwrap().to_string());
        assert!(!silent_after_escalation(targets).await);
    }

    #[tokio::test]
    async fn listening_and_refusing_peers_count_as_reachable() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let open = listener.local_addr().unwrap().to_string();
        assert!(peer_answers(&open).await);
        drop(listener);
        assert!(peer_answers(&open).await);
    }

    #[tokio::test]
    async fn no_reachable_target_means_isolated() {
        assert!(!any_reachable(Vec::new()).await);
    }
}

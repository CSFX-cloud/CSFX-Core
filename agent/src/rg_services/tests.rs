use super::*;
use tokio::net::TcpListener;

fn endpoint(backends: &[[u8; 4]]) -> ServiceEndpoint {
    ServiceEndpoint {
        name: "api".into(),
        vip: Ipv4Addr::new(10, 20, 0, 254),
        ports: vec![ServicePort {
            port: 80,
            target_port: 8080,
        }],
        health_path: None,
        backends: backends.iter().copied().map(Ipv4Addr::from).collect(),
    }
}

fn pool(failures: &HashMap<Probe, u8>) -> Vec<Ipv4Addr> {
    let endpoints = [endpoint(&[[10, 20, 0, 3], [10, 20, 0, 4]])];
    virtual_services(&endpoints, failures)[0].listeners[0]
        .backends
        .clone()
}

#[test]
fn a_backend_leaves_the_pool_after_two_failures_and_returns_on_success() {
    let probe = Probe {
        target: "10.20.0.3:8080".parse().unwrap(),
        path: None,
    };
    let mut failures = HashMap::new();

    record(&mut failures, vec![(probe.clone(), false)]);
    assert_eq!(pool(&failures).len(), 2);
    record(&mut failures, vec![(probe.clone(), false)]);
    assert_eq!(pool(&failures), [Ipv4Addr::new(10, 20, 0, 4)]);
    record(&mut failures, vec![(probe, true)]);
    assert_eq!(pool(&failures).len(), 2);
}

async fn answering(response: &'static str) -> Probe {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let target = listener.local_addr().unwrap();
    tokio::spawn(async move {
        let (mut stream, _) = listener.accept().await.unwrap();
        let mut request = [0u8; 256];
        let _ = stream.read(&mut request).await;
        let _ = stream.write_all(response.as_bytes()).await;
    });
    Probe {
        target,
        path: Some("/healthz".into()),
    }
}

#[tokio::test]
async fn http_probes_follow_the_status_code() {
    assert!(is_healthy(&answering("HTTP/1.1 200 OK\r\n\r\n").await).await);
    assert!(!is_healthy(&answering("HTTP/1.1 503 Busy\r\n\r\n").await).await);
    assert!(!is_healthy(&answering("junk").await).await);
}

#[tokio::test]
async fn closed_ports_are_unhealthy() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let target = listener.local_addr().unwrap();
    drop(listener);

    assert!(!is_healthy(&Probe { target, path: None }).await);
}

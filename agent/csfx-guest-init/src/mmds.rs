use anyhow::{Context, Result};
use serde::Deserialize;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::time::{Duration, timeout};

use crate::function::MmdsFunction;

pub(crate) const MMDS_BOOTSTRAP_NETMASK: std::net::Ipv4Addr =
    std::net::Ipv4Addr::new(255, 255, 0, 0);
pub(crate) const MMDS_BOOTSTRAP_IP: std::net::Ipv4Addr = std::net::Ipv4Addr::new(169, 254, 169, 2);
pub(crate) const MMDS_TIMEOUT: Duration = Duration::from_secs(5);
pub(crate) const MMDS_ADDR: &str = "169.254.169.254:80";

#[derive(Debug, Deserialize)]
pub(crate) struct MmdsVolume {
    pub(crate) device: String,
    pub(crate) mount_path: String,
}

#[derive(Debug, Deserialize)]
pub(crate) struct MmdsNetwork {
    pub(crate) ip: String,
    pub(crate) prefix: String,
    pub(crate) gateway: Option<String>,
    pub(crate) dns: Option<String>,
    pub(crate) search: Option<String>,
}

#[derive(Debug, Deserialize, Default)]
pub(crate) struct MmdsData {
    #[serde(default)]
    pub(crate) volumes: Vec<MmdsVolume>,
    pub(crate) network: Option<MmdsNetwork>,
    #[serde(default)]
    pub(crate) env: std::collections::HashMap<String, String>,
    pub(crate) function: Option<MmdsFunction>,
}

pub(crate) async fn fetch_mmds_data() -> Result<MmdsData> {
    timeout(MMDS_TIMEOUT, fetch_mmds_data_inner())
        .await
        .context("Timed out fetching mmds data")?
}

pub(crate) async fn fetch_mmds_data_inner() -> Result<MmdsData> {
    let mut stream = TcpStream::connect(MMDS_ADDR)
        .await
        .context("Failed to connect to mmds")?;

    let request = "GET / HTTP/1.1\r\nHost: 169.254.169.254\r\nAccept: application/json\r\nConnection: close\r\n\r\n";
    stream
        .write_all(request.as_bytes())
        .await
        .context("Failed to write mmds request")?;

    let body = read_http_body(&mut stream).await?;
    serde_json::from_str(&body).context("Failed to parse mmds json")
}

pub(crate) async fn read_http_body(stream: &mut TcpStream) -> Result<String> {
    let mut buf = Vec::new();
    let mut chunk = [0u8; 4096];
    let header_end = loop {
        if let Some(pos) = find_header_end(&buf) {
            break pos;
        }
        let n = stream
            .read(&mut chunk)
            .await
            .context("Failed to read mmds response headers")?;
        anyhow::ensure!(n > 0, "mmds connection closed before headers completed");
        buf.extend_from_slice(&chunk[..n]);
    };

    let header_text = String::from_utf8_lossy(&buf[..header_end]);
    let content_length: usize = header_text
        .lines()
        .find_map(|line| {
            line.to_lowercase()
                .strip_prefix("content-length:")
                .map(str::trim)
                .map(str::to_string)
        })
        .context("mmds response missing content-length")?
        .parse()
        .context("mmds response has invalid content-length")?;

    let body_start = header_end + 4;
    while buf.len() < body_start + content_length {
        let n = stream
            .read(&mut chunk)
            .await
            .context("Failed to read mmds response body")?;
        anyhow::ensure!(n > 0, "mmds connection closed before body completed");
        buf.extend_from_slice(&chunk[..n]);
    }

    Ok(String::from_utf8_lossy(&buf[body_start..body_start + content_length]).into_owned())
}

pub(crate) fn find_header_end(buf: &[u8]) -> Option<usize> {
    buf.windows(4).position(|window| window == b"\r\n\r\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn header_terminator_is_located() {
        assert_eq!(find_header_end(b"HTTP/1.1 200 OK\r\n\r\nbody"), Some(15));
        assert_eq!(find_header_end(b"HTTP/1.1 200 OK\r\n"), None);
    }

    #[test]
    fn mmds_data_tolerates_missing_sections() {
        let empty: MmdsData = serde_json::from_str("{}").unwrap();
        assert!(empty.volumes.is_empty() && empty.network.is_none() && empty.env.is_empty());

        let full: MmdsData = serde_json::from_str(
            r#"{"volumes":[{"device":"/dev/vdb","mount_path":"/data"}],
                "network":{"ip":"10.0.0.3","prefix":"24","gateway":"10.0.0.2"},
                "env":{"A":"b"}}"#,
        )
        .unwrap();
        assert_eq!(full.volumes[0].device, "/dev/vdb");
        assert_eq!(full.volumes[0].mount_path, "/data");
        let network = full.network.unwrap();
        assert_eq!(network.ip, "10.0.0.3");
        assert_eq!(network.gateway.as_deref(), Some("10.0.0.2"));
        assert!(network.dns.is_none() && network.search.is_none());
        assert_eq!(network.prefix, "24");
        assert_eq!(full.env["A"], "b");
    }

    async fn serve_once(response: &'static [u8]) -> TcpStream {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        tokio::spawn(async move {
            let (mut socket, _) = listener.accept().await.unwrap();
            socket.write_all(response).await.unwrap();
        });
        TcpStream::connect(address).await.unwrap()
    }

    #[tokio::test]
    async fn http_bodies_are_read_by_content_length() {
        let mut stream =
            serve_once(b"HTTP/1.1 200 OK\r\nContent-Length: 5\r\n\r\nhello-extra").await;
        assert_eq!(read_http_body(&mut stream).await.unwrap(), "hello");
    }

    #[tokio::test]
    async fn malformed_http_responses_are_rejected() {
        let mut missing = serve_once(b"HTTP/1.1 200 OK\r\n\r\nhello").await;
        assert!(read_http_body(&mut missing).await.is_err());
        let mut invalid = serve_once(b"HTTP/1.1 200 OK\r\nContent-Length: x\r\n\r\n").await;
        assert!(read_http_body(&mut invalid).await.is_err());
        let mut truncated = serve_once(b"HTTP/1.1 200 OK\r\nContent-Length: 9\r\n\r\nab").await;
        assert!(read_http_body(&mut truncated).await.is_err());
        let mut headless = serve_once(b"HTTP/1.1 200").await;
        assert!(read_http_body(&mut headless).await.is_err());
    }
}

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::UnixStream;

const SOCKET_VARIABLE: &str = "CSFX_ETCD_MEMBER_SOCKET";
const REFUSAL_PREFIX: &str = "error";

#[derive(Debug, thiserror::Error)]
pub enum SocketError {
    #[error("etcd member helper unreachable: {0}")]
    Unreachable(#[from] std::io::Error),
    #[error("etcd member helper refused the request: {0}")]
    Refused(String),
}

pub fn path() -> Option<String> {
    std::env::var(SOCKET_VARIABLE)
        .ok()
        .filter(|path| !path.is_empty())
}

pub async fn request(path: &str, command: &str) -> Result<String, SocketError> {
    let mut stream = UnixStream::connect(path).await?;
    stream.write_all(format!("{command}\n").as_bytes()).await?;
    stream.shutdown().await?;
    let mut reply = String::new();
    stream.read_to_string(&mut reply).await?;
    if reply.starts_with(REFUSAL_PREFIX) {
        return Err(SocketError::Refused(reply.trim().to_string()));
    }
    Ok(reply)
}

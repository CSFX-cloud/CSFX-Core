use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::UnixStream;

const REFUSAL_PREFIX: &str = "error";

#[derive(Debug, thiserror::Error)]
pub enum SocketError {
    #[error("privileged helper unreachable: {0}")]
    Unreachable(#[from] std::io::Error),
    #[error("privileged helper refused the request: {0}")]
    Refused(String),
}

pub const ETCD_MEMBER_SOCKET: &str = "CSFX_ETCD_MEMBER_SOCKET";
pub const CEPH_KEY_SOCKET: &str = "CSFX_CEPH_KEY_SOCKET";
pub const VAULT_PRINCIPAL_SOCKET: &str = "CSFX_VAULT_PRINCIPAL_SOCKET";

pub fn path(variable: &str) -> Option<String> {
    std::env::var(variable).ok().filter(|path| !path.is_empty())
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

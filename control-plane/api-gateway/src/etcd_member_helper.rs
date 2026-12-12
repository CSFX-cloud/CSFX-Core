use crate::etcd_members::{EtcdMember, MembershipError};
use serde::Deserialize;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::UnixStream;

const SOCKET_VARIABLE: &str = "CSFX_ETCD_MEMBER_SOCKET";
const REFUSAL_PREFIX: &str = "error";

#[derive(Deserialize)]
struct HelperMember {
    #[serde(rename = "ID")]
    id: u64,
    #[serde(default)]
    name: String,
    #[serde(rename = "peerURLs", default)]
    peer_urls: Vec<String>,
    #[serde(rename = "clientURLs", default)]
    client_urls: Vec<String>,
    #[serde(rename = "isLearner", default)]
    is_learner: bool,
}

#[derive(Deserialize)]
struct ListReply {
    members: Vec<HelperMember>,
}

#[derive(Deserialize)]
struct AddReply {
    member: HelperMember,
    members: Vec<HelperMember>,
}

impl From<HelperMember> for EtcdMember {
    fn from(member: HelperMember) -> Self {
        Self {
            id: member.id,
            name: member.name,
            peer_urls: member.peer_urls,
            client_urls: member.client_urls,
            is_learner: member.is_learner,
        }
    }
}

pub fn socket() -> Option<String> {
    std::env::var(SOCKET_VARIABLE)
        .ok()
        .filter(|path| !path.is_empty())
}

async fn request(socket: &str, command: &str) -> Result<String, MembershipError> {
    let mut stream = UnixStream::connect(socket).await?;
    stream.write_all(format!("{command}\n").as_bytes()).await?;
    stream.shutdown().await?;
    let mut reply = String::new();
    stream.read_to_string(&mut reply).await?;
    if reply.starts_with(REFUSAL_PREFIX) {
        return Err(MembershipError::HelperRefused(reply.trim().to_string()));
    }
    Ok(reply)
}

fn parse_add_reply(reply: &str) -> Result<(u64, Vec<EtcdMember>), MembershipError> {
    let reply: AddReply =
        serde_json::from_str(reply).map_err(|_| MembershipError::MissingMember)?;
    let members = reply.members.into_iter().map(EtcdMember::from).collect();
    Ok((reply.member.id, members))
}

pub async fn list(socket: &str) -> Result<Vec<EtcdMember>, MembershipError> {
    let reply = request(socket, "list").await?;
    let reply: ListReply =
        serde_json::from_str(&reply).map_err(|_| MembershipError::MissingMember)?;
    Ok(reply.members.into_iter().map(EtcdMember::from).collect())
}

pub async fn add_learner(
    socket: &str,
    name: &str,
    peer_url: &str,
) -> Result<(u64, Vec<EtcdMember>), MembershipError> {
    parse_add_reply(&request(socket, &format!("add {name} {peer_url}")).await?)
}

pub async fn promote(socket: &str, id: u64) -> Result<(), MembershipError> {
    request(socket, &format!("promote {id}")).await.map(|_| ())
}

pub async fn remove(socket: &str, id: u64) -> Result<(), MembershipError> {
    request(socket, &format!("remove {id}")).await.map(|_| ())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn add_replies_from_etcdctl_are_understood() {
        let reply = r#"{"header":{},"member":{"ID":18000000000000000001,"peerURLs":["https://10.100.0.2:2380"],"isLearner":true},
            "members":[{"ID":1,"name":"a","peerURLs":["https://10.100.0.1:2380"]},
            {"ID":18000000000000000001,"peerURLs":["https://10.100.0.2:2380"],"isLearner":true}]}"#;
        let (added, members) = parse_add_reply(reply).unwrap();
        assert_eq!(added, 18_000_000_000_000_000_001);
        assert_eq!(members.len(), 2);
        assert!(members[1].is_learner);
    }

    #[tokio::test]
    async fn refusals_become_errors() {
        let path = std::env::temp_dir().join(format!("csfx-members-{}", uuid::Uuid::new_v4()));
        let listener = tokio::net::UnixListener::bind(&path).unwrap();
        let server = tokio::spawn(async move {
            let (mut stream, _) = listener.accept().await.unwrap();
            let mut command = String::new();
            stream.read_to_string(&mut command).await.unwrap();
            stream.write_all(b"error invalid request\n").await.unwrap();
            command
        });
        let result = promote(path.to_str().unwrap(), 7).await;
        assert!(matches!(result, Err(MembershipError::HelperRefused(_))));
        assert_eq!(server.await.unwrap(), "promote 7\n");
        std::fs::remove_file(path).unwrap();
    }
}

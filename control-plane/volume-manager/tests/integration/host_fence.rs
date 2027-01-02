use std::sync::{Mutex, OnceLock};

use axum::http::{Method, StatusCode};
use entity::entities::agents;
use sea_orm::{ActiveModelTrait, ActiveValue::Set, DatabaseConnection};
use serde_json::json;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use uuid::Uuid;

use crate::common::{call, ceph_manager, insert_agent, migrated_database, router, service};

static REQUESTS: OnceLock<Mutex<Vec<String>>> = OnceLock::new();
static FENCED: Mutex<Vec<String>> = Mutex::new(Vec::new());

fn requests() -> &'static Mutex<Vec<String>> {
    REQUESTS.get_or_init(|| {
        let path = std::env::temp_dir().join(format!("csfx-ceph-helper-{}", Uuid::new_v4()));
        let listener = std::os::unix::net::UnixListener::bind(&path).unwrap();
        listener.set_nonblocking(true).unwrap();
        std::env::set_var(shared::helper_socket::CEPH_KEY_SOCKET, &path);
        std::thread::spawn(move || serve(listener));
        Mutex::default()
    })
}

#[tokio::main(flavor = "current_thread")]
async fn serve(listener: std::os::unix::net::UnixListener) {
    let listener = tokio::net::UnixListener::from_std(listener).unwrap();
    loop {
        let (mut stream, _) = listener.accept().await.unwrap();
        let mut line = String::new();
        BufReader::new(&mut stream)
            .read_line(&mut line)
            .await
            .unwrap();
        let reply = match line.trim() {
            "host-fences" => FENCED.lock().unwrap().join("\n"),
            refused if refused.ends_with(".66") => "error refused".to_string(),
            _ => String::new(),
        };
        requests().lock().unwrap().push(line.trim().to_string());
        stream.write_all(reply.as_bytes()).await.unwrap();
    }
}

fn seen(needle: &str) -> usize {
    let requests = requests().lock().unwrap();
    requests.iter().filter(|line| *line == needle).count()
}

async fn host(db: &DatabaseConnection, status: &str, address: &str) -> Uuid {
    requests();
    let id = insert_agent(db).await;
    agents::ActiveModel {
        id: Set(id),
        status: Set(status.to_string()),
        wg_tunnel_ip: Set(Some(address.to_string())),
        ..Default::default()
    }
    .update(db)
    .await
    .unwrap();
    id
}

async fn detach_all(agent: Uuid, volume_names: &[&str]) -> (StatusCode, serde_json::Value) {
    let app = router(true).await;
    for name in volume_names {
        let name = format!("{name}-{}", Uuid::new_v4().simple());
        let body = json!({ "name": name, "size_gb": 1 });
        let (_, volume) = call(&app, Method::POST, "/volumes", Some(body)).await;
        let uri = format!("/volumes/{}/attach", volume["id"].as_str().unwrap());
        call(&app, Method::POST, &uri, Some(json!({ "agent_id": agent }))).await;
    }
    let uri = format!("/internal/agents/{agent}/detach-all");
    call(&app, Method::POST, &uri, None).await
}

#[tokio::test]
#[ignore = "requires postgres via DATABASE_URL"]
async fn a_lost_host_is_fenced_once_for_all_its_volumes() {
    let agent = host(&migrated_database().await, "Offline", "10.100.9.1").await;
    let (status, body) = detach_all(agent, &["nostatus", "nostatus", "nostatus"]).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["detached_volume_ids"].as_array().unwrap().len(), 3);
    assert_eq!(seen("host-fence 10.100.9.1"), 1);
}

#[tokio::test]
#[ignore = "requires postgres via DATABASE_URL"]
async fn a_drained_host_keeps_its_ceph_access() {
    let agent = host(&migrated_database().await, "Online", "10.100.9.2").await;
    let (status, _) = detach_all(agent, &["watched"]).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(seen("host-fence 10.100.9.2"), 0);
}

#[tokio::test]
#[ignore = "requires postgres via DATABASE_URL"]
async fn a_refused_host_fence_falls_back_to_each_volume() {
    let agent = host(&migrated_database().await, "Offline", "10.100.9.66").await;
    let (status, _) = detach_all(agent, &["nostatus"]).await;
    assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR);
    assert_eq!(seen("host-fence 10.100.9.66"), 1);
}

#[tokio::test]
#[ignore = "requires postgres via DATABASE_URL"]
async fn only_returned_hosts_get_their_fence_lifted() {
    let db = migrated_database().await;
    host(&db, "Online", "10.100.9.3").await;
    host(&db, "Offline", "10.100.9.4").await;
    host(&db, "Online", "10.100.9.5").await;
    FENCED
        .lock()
        .unwrap()
        .extend(["10.100.9.3".to_string(), "10.100.9.4".to_string()]);
    let service = service(db, Some(ceph_manager()));
    service.lift_returned_hosts().await.unwrap();
    assert_eq!(seen("host-unfence 10.100.9.3"), 1);
    assert_eq!(seen("host-unfence 10.100.9.4"), 0);
    assert_eq!(seen("host-unfence 10.100.9.5"), 0);
}

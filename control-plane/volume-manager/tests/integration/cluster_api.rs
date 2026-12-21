use axum::http::{Method, StatusCode};
use entity::entities::agents;
use sea_orm::{ActiveModelTrait, ActiveValue::Set};
use serde_json::json;
use volume_manager::cluster::{planner, store};

use crate::common::{call, insert_agent, migrated_database, router};

#[tokio::test]
#[ignore = "requires postgres via DATABASE_URL"]
async fn storage_reports_feed_node_plans_once_the_cluster_bootstraps() {
    let db = migrated_database().await;
    let app = router(false).await;
    let agent = insert_agent(&db).await;
    agents::ActiveModel {
        id: Set(agent),
        role: Set("master".to_string()),
        wg_tunnel_ip: Set(Some("10.100.0.9".to_string())),
        ..Default::default()
    }
    .update(&db)
    .await
    .unwrap();

    let report = json!({
        "free_disks": [{"path": "/dev/vdc", "size_bytes": 53687091200u64}],
        "data_free_bytes": 1024,
        "has_cluster_secrets": true
    });
    let uri = format!("/internal/agents/{agent}/storage");
    let (status, _) = call(&app, Method::PUT, &uri, Some(report)).await;
    assert_eq!(status, StatusCode::NO_CONTENT);

    let plan_uri = format!("/internal/agents/{agent}/ceph");
    store::set_phase(&db, store::PHASE_INACTIVE, None)
        .await
        .unwrap();
    let (status, _) = call(&app, Method::GET, &plan_uri, None).await;
    assert_eq!(status, StatusCode::NO_CONTENT);

    let (status, cluster) = call(&app, Method::GET, "/internal/ceph/status", None).await;
    assert_eq!(status, StatusCode::OK);
    let reported = cluster["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .find(|node| node["agent_id"] == agent.to_string())
        .unwrap();
    assert_eq!(reported["free_disks"][0]["path"], "/dev/vdc");
    assert!(reported.get("osd_key").is_none());

    let fsid = uuid::Uuid::new_v4().to_string();
    store::set_phase(&db, store::PHASE_BOOTSTRAPPING, Some(fsid.clone()))
        .await
        .unwrap();
    store::assign_mons(&db, &[agent]).await.unwrap();
    let (status, plan) = call(&app, Method::GET, &plan_uri, None).await;
    store::set_phase(&db, store::PHASE_INACTIVE, None)
        .await
        .unwrap();

    assert_eq!(status, StatusCode::OK);
    assert_eq!(plan["fsid"], fsid);
    assert_eq!(plan["public_addr"], "10.100.0.9");
    assert_eq!(plan["mon_id"], planner::mon_id(agent));
    assert_eq!(plan["mons"][0]["addr"], "10.100.0.9");
    assert_eq!(plan["admin"], true);
    assert!(plan["osd"].is_null());
}

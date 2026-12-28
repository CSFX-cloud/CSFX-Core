use crate::services::master_placement::is_placement_refusal;
use axum::{
    extract::{Path, Query, State},
    http::StatusCode,
    response::IntoResponse,
    Json,
};
use shared::pagination::{cursor_headers, split_page, PageParams};
use uuid::Uuid;

use crate::{
    db,
    models::workload::{CreateWorkloadRequest, DesiredState, UpdateWorkloadRequest},
    server::AppState,
    services::attachment_guard::{self, AttachmentError},
};

pub async fn create_workload(
    State(state): State<AppState>,
    Json(req): Json<CreateWorkloadRequest>,
) -> impl IntoResponse {
    if let Err(e) = req.validate() {
        return (
            StatusCode::BAD_REQUEST,
            Json(serde_json::json!({ "error": e })),
        )
            .into_response();
    }
    if let Err(error) = attachment_guard::ensure_same_resource_group(
        &state.db,
        req.resource_group_id,
        req.managed_service_id,
        req.volume_mounts.as_deref().unwrap_or_default(),
        req.bucket_bindings.as_deref().unwrap_or_default(),
    )
    .await
    {
        return attachment_error_response(error);
    }
    match state.scheduler.schedule_replicas(req).await {
        Ok(mut responses) if responses.len() == 1 => (
            StatusCode::CREATED,
            Json(serde_json::json!(responses.remove(0))),
        )
            .into_response(),
        Ok(responses) => (StatusCode::CREATED, Json(serde_json::json!(responses))).into_response(),
        Err(e) => scheduling_error(e),
    }
}

pub(crate) fn scheduling_error(error: String) -> axum::response::Response {
    let status = if is_placement_refusal(&error) {
        StatusCode::CONFLICT
    } else {
        StatusCode::INTERNAL_SERVER_ERROR
    };
    (status, Json(serde_json::json!({ "error": error }))).into_response()
}

pub async fn list_workload_events(
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
) -> impl IntoResponse {
    match db::workload_events::newest_first(&state.db, id).await {
        Ok(events) => (StatusCode::OK, Json(events)).into_response(),
        Err(e) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(serde_json::json!({ "error": e.to_string() })),
        )
            .into_response(),
    }
}

pub async fn list_workloads(
    State(state): State<AppState>,
    Query(filter): Query<db::workloads::WorkloadFilter>,
    Query(page): Query<PageParams>,
) -> impl IntoResponse {
    let Ok(after) = page.cursor_id() else {
        return (
            StatusCode::BAD_REQUEST,
            Json(serde_json::json!({ "error": "invalid cursor" })),
        )
            .into_response();
    };
    match state.scheduler.list_workloads(&filter, after, &page).await {
        Ok(workloads) => {
            let (workloads, next) = split_page(workloads, &page, |w| w.id.to_string());
            (StatusCode::OK, cursor_headers(next), Json(workloads)).into_response()
        }
        Err(e) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(serde_json::json!({ "error": e })),
        )
            .into_response(),
    }
}

pub async fn delete_workload(
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
) -> impl IntoResponse {
    match state.scheduler.delete_workload(id).await {
        Ok(()) => StatusCode::NO_CONTENT.into_response(),
        Err(e) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(serde_json::json!({ "error": e })),
        )
            .into_response(),
    }
}

pub async fn stop_workload(
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
) -> impl IntoResponse {
    match db::workloads::set_desired_state(&state.db, id, DesiredState::Stopped).await {
        Ok(model) => {
            if let Some(agent_id) = model.assigned_agent_id {
                tokio::spawn(crate::services::gateway_notify::notify_assignment(agent_id));
            }
            (
                StatusCode::OK,
                Json(serde_json::json!(db::workloads::redacted(model))),
            )
                .into_response()
        }
        Err(sea_orm::DbErr::RecordNotFound(_)) => StatusCode::NOT_FOUND.into_response(),
        Err(e) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(serde_json::json!({ "error": e.to_string() })),
        )
            .into_response(),
    }
}

async fn claim_requested_volumes(
    state: &AppState,
    workload_id: Uuid,
    req: &UpdateWorkloadRequest,
) -> Result<(), Box<axum::response::Response>> {
    let Some(mounts) = &req.volume_mounts else {
        return Ok(());
    };
    let workload = match db::workloads::get_by_id(&state.db, workload_id).await {
        Ok(Some(workload)) => workload,
        Ok(None) => return Err(Box::new(StatusCode::NOT_FOUND.into_response())),
        Err(e) => {
            return Err(Box::new(error_response(
                StatusCode::INTERNAL_SERVER_ERROR,
                e.to_string(),
            )))
        }
    };
    attachment_guard::ensure_same_resource_group(
        &state.db,
        workload.resource_group_id,
        workload.managed_service_id,
        mounts,
        &[],
    )
    .await
    .map_err(|error| Box::new(attachment_error_response(error)))?;
    let volume_ids: Vec<Uuid> = mounts.iter().map(|mount| mount.volume_id).collect();
    if let Some(agent_id) = workload.assigned_agent_id {
        claim_for_agent(state, workload_id, agent_id, &volume_ids).await?;
    }
    shared::volumes::release_unlisted(&state.db, workload_id, &volume_ids)
        .await
        .map_err(|e| {
            Box::new(error_response(
                StatusCode::INTERNAL_SERVER_ERROR,
                e.to_string(),
            ))
        })?;
    Ok(())
}

async fn claim_for_agent(
    state: &AppState,
    workload_id: Uuid,
    agent_id: Uuid,
    volume_ids: &[Uuid],
) -> Result<(), Box<axum::response::Response>> {
    match shared::volumes::claim(&state.db, volume_ids, agent_id, Some(workload_id)).await {
        Ok(true) => Ok(()),
        Ok(false) => Err(Box::new(error_response(
            StatusCode::CONFLICT,
            "A volume is attached to another workload or node".to_string(),
        ))),
        Err(e) => Err(Box::new(error_response(
            StatusCode::INTERNAL_SERVER_ERROR,
            e.to_string(),
        ))),
    }
}

fn attachment_error_response(error: AttachmentError) -> axum::response::Response {
    match error {
        AttachmentError::Forbidden => error_response(
            StatusCode::FORBIDDEN,
            "volume or bucket does not belong to the resource group".to_string(),
        ),
        AttachmentError::Database(e) => {
            error_response(StatusCode::INTERNAL_SERVER_ERROR, e.to_string())
        }
    }
}

fn error_response(status: StatusCode, message: String) -> axum::response::Response {
    (status, Json(serde_json::json!({ "error": message }))).into_response()
}

pub async fn update_workload(
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
    Json(req): Json<UpdateWorkloadRequest>,
) -> impl IntoResponse {
    let req = match state.scheduler.prepare_vm_update(id, req).await {
        Ok(Some(req)) => req,
        Ok(None) => return StatusCode::NOT_FOUND.into_response(),
        Err(message) => return error_response(StatusCode::BAD_REQUEST, message),
    };
    if let Err(response) = claim_requested_volumes(&state, id, &req).await {
        return *response;
    }
    match state.scheduler.apply_update(id, &req).await {
        Ok(model) => {
            if let Some(agent_id) = model.assigned_agent_id {
                tokio::spawn(crate::services::gateway_notify::notify_assignment(agent_id));
            }
            (
                StatusCode::OK,
                Json(serde_json::json!(db::workloads::redacted(model))),
            )
                .into_response()
        }
        Err(sea_orm::DbErr::RecordNotFound(_)) => StatusCode::NOT_FOUND.into_response(),
        Err(sea_orm::DbErr::RecordNotUpdated) => (
            StatusCode::CONFLICT,
            Json(serde_json::json!({ "error": "workload was modified concurrently" })),
        )
            .into_response(),
        Err(e) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(serde_json::json!({ "error": e.to_string() })),
        )
            .into_response(),
    }
}

pub async fn restart_workload(
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
) -> impl IntoResponse {
    match state.scheduler.apply_restart(id).await {
        Ok(model) => {
            if let Some(agent_id) = model.assigned_agent_id {
                tokio::spawn(crate::services::gateway_notify::notify_assignment(agent_id));
            }
            (
                StatusCode::OK,
                Json(serde_json::json!(db::workloads::redacted(model))),
            )
                .into_response()
        }
        Err(sea_orm::DbErr::RecordNotFound(_)) => StatusCode::NOT_FOUND.into_response(),
        Err(sea_orm::DbErr::RecordNotUpdated) => (
            StatusCode::CONFLICT,
            Json(
                serde_json::json!({ "error": "an update of this workload is already in progress" }),
            ),
        )
            .into_response(),
        Err(e) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(serde_json::json!({ "error": e.to_string() })),
        )
            .into_response(),
    }
}

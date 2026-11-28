use axum::{
    extract::{Path, State},
    http::StatusCode,
    response::Json,
    routing::{get, put},
    Router,
};
use chrono::Utc;
use entity::{
    resource_group_members, role, user, user_organization, ResourceGroupMembers, Role, User,
    UserOrganization,
};
use sea_orm::{
    sea_query::OnConflict, ActiveValue::Set, ColumnTrait, EntityTrait, QueryFilter, QueryOrder,
};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use uuid::Uuid;

use super::resource_groups::{db_error, error, load_group, ApiError};
use crate::{
    auth::rbac::{CanManageResourceGroups, CanViewResourceGroups},
    cache_sync,
    role_grants::{ensure_group_role_grantable, GrantError},
    AppState,
};

#[derive(Serialize)]
pub struct GroupMemberResponse {
    user_id: Uuid,
    username: String,
    role_id: Uuid,
    role_name: String,
    created_at: chrono::NaiveDateTime,
}

#[derive(Deserialize)]
pub struct GroupMemberRequest {
    role_id: Uuid,
}

fn grant_error(cause: GrantError) -> ApiError {
    error(cause.status(), cause.message())
}

pub async fn list_group_members(
    CanViewResourceGroups(_claims): CanViewResourceGroups,
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
) -> Result<Json<Vec<GroupMemberResponse>>, ApiError> {
    load_group(&state, id).await?;
    let members = ResourceGroupMembers::find()
        .filter(resource_group_members::Column::ResourceGroupId.eq(id))
        .order_by_asc(resource_group_members::Column::CreatedAt)
        .all(&state.db_conn)
        .await
        .map_err(db_error("failed to list resource group members"))?;
    let user_ids: Vec<Uuid> = members.iter().map(|member| member.user_id).collect();
    let role_ids: Vec<Uuid> = members.iter().map(|member| member.role_id).collect();
    let names: HashMap<Uuid, String> = User::find()
        .filter(user::Column::Id.is_in(user_ids))
        .all(&state.db_conn)
        .await
        .map_err(db_error("failed to load member users"))?
        .into_iter()
        .map(|member| (member.id, member.name))
        .collect();
    let roles: HashMap<Uuid, String> = Role::find()
        .filter(role::Column::Id.is_in(role_ids))
        .all(&state.db_conn)
        .await
        .map_err(db_error("failed to load member roles"))?
        .into_iter()
        .map(|entry| (entry.id, entry.name))
        .collect();
    Ok(Json(
        members
            .into_iter()
            .filter_map(|member| {
                Some(GroupMemberResponse {
                    username: names.get(&member.user_id)?.clone(),
                    role_name: roles.get(&member.role_id)?.clone(),
                    user_id: member.user_id,
                    role_id: member.role_id,
                    created_at: member.created_at,
                })
            })
            .collect(),
    ))
}

pub async fn set_group_member(
    CanManageResourceGroups(claims): CanManageResourceGroups,
    State(state): State<AppState>,
    Path((id, user_id)): Path<(Uuid, Uuid)>,
    Json(request): Json<GroupMemberRequest>,
) -> Result<StatusCode, ApiError> {
    load_group(&state, id).await?;
    let org_id = state.default_org_id;
    let is_member = UserOrganization::find()
        .filter(user_organization::Column::UserId.eq(user_id))
        .filter(user_organization::Column::OrganizationId.eq(org_id))
        .one(&state.db_conn)
        .await
        .map_err(db_error("failed to look up organization member"))?
        .is_some();
    if !is_member {
        return Err(grant_error(GrantError::NotMember));
    }
    ensure_group_role_grantable(&state.db_conn, claims.user_id, org_id, id, request.role_id)
        .await
        .map_err(grant_error)?;
    let member = resource_group_members::ActiveModel {
        id: Set(Uuid::new_v4()),
        resource_group_id: Set(id),
        user_id: Set(user_id),
        role_id: Set(request.role_id),
        created_at: Set(Utc::now().naive_utc()),
    };
    ResourceGroupMembers::insert(member)
        .on_conflict(
            OnConflict::columns([
                resource_group_members::Column::ResourceGroupId,
                resource_group_members::Column::UserId,
            ])
            .update_column(resource_group_members::Column::RoleId)
            .to_owned(),
        )
        .exec(&state.db_conn)
        .await
        .map_err(db_error("failed to store resource group member"))?;
    cache_sync::invalidate(&state.db_conn).await;
    Ok(StatusCode::NO_CONTENT)
}

pub async fn remove_group_member(
    CanManageResourceGroups(_claims): CanManageResourceGroups,
    State(state): State<AppState>,
    Path((id, user_id)): Path<(Uuid, Uuid)>,
) -> Result<StatusCode, ApiError> {
    let result = ResourceGroupMembers::delete_many()
        .filter(resource_group_members::Column::ResourceGroupId.eq(id))
        .filter(resource_group_members::Column::UserId.eq(user_id))
        .exec(&state.db_conn)
        .await
        .map_err(db_error("failed to remove resource group member"))?;
    if result.rows_affected == 0 {
        return Err(error(StatusCode::NOT_FOUND, "member not found"));
    }
    cache_sync::invalidate(&state.db_conn).await;
    Ok(StatusCode::NO_CONTENT)
}

pub fn resource_group_access_routes() -> Router<AppState> {
    Router::new()
        .route("/resource-groups/{id}/access", get(list_group_members))
        .route(
            "/resource-groups/{id}/access/{user_id}",
            put(set_group_member).delete(remove_group_member),
        )
}

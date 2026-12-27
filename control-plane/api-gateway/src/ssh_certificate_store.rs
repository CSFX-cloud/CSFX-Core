use std::collections::HashMap;

use chrono::{Duration, Utc};
use entity::{agents, ssh_certificate_requests, user, Agents, SshCertificateRequests, User};
use sea_orm::{
    sea_query::Expr, ActiveModelTrait, ActiveValue::Set, ColumnTrait, DatabaseConnection, DbErr,
    EntityTrait, QueryFilter, QueryOrder,
};
use shared::ssh_certificate::APPROVAL_WINDOW_MINUTES;
use uuid::Uuid;

pub type Request = ssh_certificate_requests::Model;
type Column = ssh_certificate_requests::Column;

pub async fn load(db: &DatabaseConnection, id: Uuid) -> Result<Option<Request>, DbErr> {
    SshCertificateRequests::find_by_id(id).one(db).await
}

pub async fn insert(
    db: &DatabaseConnection,
    requester_id: Uuid,
    agent_id: Uuid,
    public_key: String,
) -> Result<Request, DbErr> {
    let now = Utc::now().naive_utc();
    ssh_certificate_requests::ActiveModel {
        id: Set(Uuid::new_v4()),
        requester_id: Set(requester_id),
        agent_id: Set(agent_id),
        public_key: Set(public_key),
        approved_by: Set(None),
        certificate: Set(None),
        expires_at: Set(now + Duration::minutes(APPROVAL_WINDOW_MINUTES)),
        created_at: Set(now),
    }
    .insert(db)
    .await
}

pub async fn claim(db: &DatabaseConnection, id: Uuid, approver: Uuid) -> Result<bool, DbErr> {
    let claimed = SshCertificateRequests::update_many()
        .col_expr(Column::ApprovedBy, Expr::value(approver))
        .filter(Column::Id.eq(id))
        .filter(Column::ApprovedBy.is_null())
        .filter(Column::Certificate.is_null())
        .filter(Column::ExpiresAt.gt(Utc::now().naive_utc()))
        .exec(db)
        .await?;
    Ok(claimed.rows_affected == 1)
}

pub async fn release(db: &DatabaseConnection, id: Uuid) -> Result<(), DbErr> {
    SshCertificateRequests::update_many()
        .col_expr(Column::ApprovedBy, Expr::value(Option::<Uuid>::None))
        .filter(Column::Id.eq(id))
        .filter(Column::Certificate.is_null())
        .exec(db)
        .await?;
    Ok(())
}

pub async fn store(db: &DatabaseConnection, id: Uuid, certificate: String) -> Result<(), DbErr> {
    SshCertificateRequests::update_many()
        .col_expr(Column::Certificate, Expr::value(certificate))
        .filter(Column::Id.eq(id))
        .exec(db)
        .await?;
    Ok(())
}

pub async fn pending(db: &DatabaseConnection) -> Result<Vec<Request>, DbErr> {
    SshCertificateRequests::find()
        .filter(Column::Certificate.is_null())
        .filter(Column::ApprovedBy.is_null())
        .filter(Column::ExpiresAt.gt(Utc::now().naive_utc()))
        .order_by_asc(Column::CreatedAt)
        .all(db)
        .await
}

pub async fn user_names(
    db: &DatabaseConnection,
    ids: Vec<Uuid>,
) -> Result<HashMap<Uuid, String>, DbErr> {
    let users = User::find()
        .filter(user::Column::Id.is_in(ids))
        .all(db)
        .await?;
    Ok(users.into_iter().map(|user| (user.id, user.name)).collect())
}

pub async fn node_names(
    db: &DatabaseConnection,
    ids: Vec<Uuid>,
) -> Result<HashMap<Uuid, String>, DbErr> {
    let nodes = Agents::find()
        .filter(agents::Column::Id.is_in(ids))
        .all(db)
        .await?;
    Ok(nodes.into_iter().map(|node| (node.id, node.name)).collect())
}

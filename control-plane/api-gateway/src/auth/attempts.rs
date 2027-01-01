use entity::{user, User};
use sea_orm::{
    sea_query::Expr, ColumnTrait, Condition, DatabaseConnection, DbErr, EntityTrait, QueryFilter,
};
use uuid::Uuid;

// Locks from the fifth failure on: 30 seconds, doubling up to 15 minutes.
const LOCKED_UNTIL: &str = "CASE WHEN failed_logins + 1 >= 5 THEN now() + \
    LEAST(900, 30 * power(2, LEAST(failed_logins - 4, 5))) * interval '1 second' END";

/// Counts the attempt before the credential is checked, so parallel guesses cannot outrun the lock.
pub async fn reserve(db: &DatabaseConnection, user_id: Uuid) -> Result<bool, DbErr> {
    let reserved = User::update_many()
        .col_expr(user::Column::FailedLogins, Expr::cust("failed_logins + 1"))
        .col_expr(user::Column::LockedUntil, Expr::cust(LOCKED_UNTIL))
        .filter(user::Column::Id.eq(user_id))
        .filter(
            Condition::any()
                .add(user::Column::LockedUntil.is_null())
                .add(Expr::cust("locked_until <= now()")),
        )
        .exec(db)
        .await?;
    Ok(reserved.rows_affected == 1)
}

/// Takes one reserved attempt back without forgiving the earlier failures.
pub async fn release(db: &DatabaseConnection, user_id: Uuid) -> Result<(), DbErr> {
    clear_lock(db, user_id, "GREATEST(failed_logins - 1, 0)").await
}

pub async fn reset(db: &DatabaseConnection, user_id: Uuid) -> Result<(), DbErr> {
    clear_lock(db, user_id, "0").await
}

async fn clear_lock(db: &DatabaseConnection, user_id: Uuid, failures: &str) -> Result<(), DbErr> {
    User::update_many()
        .col_expr(user::Column::FailedLogins, Expr::cust(failures))
        .col_expr(user::Column::LockedUntil, Expr::cust("NULL"))
        .filter(user::Column::Id.eq(user_id))
        .exec(db)
        .await?;
    Ok(())
}

use std::time::Duration;

use entity::entities::functions;
use futures_util::StreamExt;
use sea_orm::{ColumnTrait, DbErr, EntityTrait, QueryFilter};
use shared::leader::LeaderLease;
use tokio::time::{interval, MissedTickBehavior};

use super::dispatch;
use crate::AppState;

const LEADER_KEY: &str = "/csfx/leaders/function-warmer";
const WARM_INTERVAL: Duration = Duration::from_secs(30);
const PARALLEL_FUNCTIONS: usize = 32;

pub fn spawn(state: AppState) {
    tokio::spawn(async move {
        let leader = LeaderLease::connect_with_retry(LEADER_KEY).await;
        let mut tick = interval(WARM_INTERVAL);
        tick.set_missed_tick_behavior(MissedTickBehavior::Delay);
        loop {
            tick.tick().await;
            if !leader.is_leader() {
                continue;
            }
            if let Err(error) = warm_all(&state).await {
                tracing::error!(error = %error, "loading warm functions failed");
            }
        }
    });
}

async fn warm_all(state: &AppState) -> Result<(), DbErr> {
    let warm = functions::Entity::find()
        .filter(functions::Column::MinInstances.gt(0))
        .filter(functions::Column::CurrentVersionId.is_not_null())
        .all(&state.db_conn)
        .await?;
    futures_util::stream::iter(warm)
        .for_each_concurrent(PARALLEL_FUNCTIONS, |function| async move {
            if let Err(error) = dispatch::warm(state, &function).await {
                tracing::warn!(function_id = %function.id, error = ?error, "keeping function warm failed");
            }
        })
        .await;
    Ok(())
}

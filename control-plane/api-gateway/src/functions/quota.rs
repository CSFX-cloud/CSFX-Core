use entity::entities::{function_quotas, functions, resource_groups};
use sea_orm::{ColumnTrait, ConnectionTrait, DbErr, EntityTrait, QueryFilter, QuerySelect};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

const DEFAULT_MAX_FUNCTIONS: i32 = 50;
const DEFAULT_MAX_MEMORY_MIB: i64 = 64 * 1024;

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct Limits {
    pub max_functions: i32,
    pub max_memory_mib: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct Usage {
    pub functions: i64,
    pub memory_mib: i64,
}

#[derive(Clone, Copy)]
pub struct Reservation {
    pub function_id: Uuid,
    pub memory_mib: i32,
    pub max_instances: i32,
}

impl Reservation {
    pub fn total_mib(&self) -> i64 {
        i64::from(self.memory_mib) * i64::from(self.max_instances)
    }
}

pub async fn limits(db: &impl ConnectionTrait, group_id: Uuid) -> Result<Limits, DbErr> {
    let stored = function_quotas::Entity::find_by_id(group_id)
        .one(db)
        .await?;
    Ok(stored.map_or(
        Limits {
            max_functions: DEFAULT_MAX_FUNCTIONS,
            max_memory_mib: DEFAULT_MAX_MEMORY_MIB,
        },
        |quota| Limits {
            max_functions: quota.max_functions,
            max_memory_mib: quota.max_memory_mib,
        },
    ))
}

async fn reservations(
    db: &impl ConnectionTrait,
    group_id: Uuid,
) -> Result<Vec<Reservation>, DbErr> {
    let rows: Vec<(Uuid, i32, i32)> = functions::Entity::find()
        .select_only()
        .columns([
            functions::Column::Id,
            functions::Column::MemoryMib,
            functions::Column::MaxInstances,
        ])
        .filter(functions::Column::ResourceGroupId.eq(group_id))
        .into_tuple()
        .all(db)
        .await?;
    Ok(rows
        .into_iter()
        .map(|(function_id, memory_mib, max_instances)| Reservation {
            function_id,
            memory_mib,
            max_instances,
        })
        .collect())
}

fn usage_of(reservations: &[Reservation]) -> Usage {
    Usage {
        functions: reservations.len() as i64,
        memory_mib: reservations.iter().map(Reservation::total_mib).sum(),
    }
}

pub async fn usage(db: &impl ConnectionTrait, group_id: Uuid) -> Result<Usage, DbErr> {
    reservations(db, group_id)
        .await
        .map(|reservations| usage_of(&reservations))
}

fn check(
    limits: Limits,
    stored: &[Reservation],
    requested: Reservation,
) -> Result<(), &'static str> {
    let current = usage_of(stored);
    let previous = stored
        .iter()
        .find(|reservation| reservation.function_id == requested.function_id);
    if previous.is_none() && current.functions >= i64::from(limits.max_functions) {
        return Err("the resource group reached its number of functions");
    }
    let released = previous.map_or(0, Reservation::total_mib);
    let grows = requested.total_mib() > released;
    if grows && current.memory_mib - released + requested.total_mib() > limits.max_memory_mib {
        return Err(
            "memory_mib times max_instances exceeds the function quota of the resource group",
        );
    }
    Ok(())
}

pub async fn reserve(
    db: &impl ConnectionTrait,
    group_id: Uuid,
    requested: Reservation,
) -> Result<Result<(), &'static str>, DbErr> {
    resource_groups::Entity::find_by_id(group_id)
        .select_only()
        .column(resource_groups::Column::Id)
        .lock_exclusive()
        .into_tuple::<Uuid>()
        .one(db)
        .await?;
    let stored = reservations(db, group_id).await?;
    Ok(check(limits(db, group_id).await?, &stored, requested))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reservation(memory_mib: i32, max_instances: i32) -> Reservation {
        Reservation {
            function_id: Uuid::new_v4(),
            memory_mib,
            max_instances,
        }
    }

    #[test]
    fn groups_cannot_reserve_more_than_their_quota() {
        let limits = Limits {
            max_functions: 2,
            max_memory_mib: 1024,
        };
        let first = reservation(256, 2);
        assert!(check(limits, &[first], reservation(256, 2)).is_ok());
        assert!(check(limits, &[first], reservation(256, 3)).is_err());
        assert!(check(limits, &[first, first], reservation(128, 1)).is_err());
    }

    #[test]
    fn existing_functions_can_shrink_below_a_lowered_quota() {
        let limits = Limits {
            max_functions: 1,
            max_memory_mib: 256,
        };
        let stored = reservation(512, 4);
        let smaller = Reservation {
            max_instances: 2,
            ..stored
        };
        let larger = Reservation {
            max_instances: 5,
            ..stored
        };
        assert!(check(limits, &[stored], smaller).is_ok());
        assert!(check(limits, &[stored], larger).is_err());
    }
}

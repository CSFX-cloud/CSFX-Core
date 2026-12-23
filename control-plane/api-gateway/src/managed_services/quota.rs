use entity::{
    entities::{resource_group_quotas, workloads},
    ResourceGroupQuotas, Workloads,
};
use sea_orm::{ColumnTrait, DbConn, DbErr, EntityTrait, QueryFilter};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

const BYTES_PER_GB: i64 = 1 << 30;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Resources {
    pub cpu_millicores: i64,
    pub memory_bytes: i64,
    pub storage_bytes: i64,
}

impl Resources {
    pub fn add_node(&mut self, cpu_millicores: i32, memory_bytes: i64, disk_gb: i32, count: u8) {
        let count = i64::from(count);
        self.cpu_millicores += i64::from(cpu_millicores) * count;
        self.memory_bytes += memory_bytes.saturating_mul(count);
        self.storage_bytes += i64::from(disk_gb) * BYTES_PER_GB * count;
    }
}

pub fn exceeded(
    limits: &resource_group_quotas::Model,
    used: Resources,
    wanted: Resources,
) -> Option<&'static str> {
    let over = |limit: Option<i64>, used: i64, wanted: i64| {
        limit.is_some_and(|limit| used.saturating_add(wanted) > limit)
    };
    if over(
        limits.cpu_millicores,
        used.cpu_millicores,
        wanted.cpu_millicores,
    ) {
        return Some("cpu quota of the resource group exceeded");
    }
    if over(limits.memory_bytes, used.memory_bytes, wanted.memory_bytes) {
        return Some("memory quota of the resource group exceeded");
    }
    over(
        limits.storage_bytes,
        used.storage_bytes,
        wanted.storage_bytes,
    )
    .then_some("storage quota of the resource group exceeded")
}

async fn usage(db: &DbConn, group_id: Uuid, except: Option<Uuid>) -> Result<Resources, DbErr> {
    let rows = Workloads::find()
        .filter(workloads::Column::ResourceGroupId.eq(group_id))
        .all(db)
        .await?;
    let mut used = Resources::default();
    for row in rows {
        if except.is_some() && row.managed_service_id == except {
            continue;
        }
        used.cpu_millicores += i64::from(row.cpu_millicores);
        used.memory_bytes += row.memory_bytes;
        used.storage_bytes += row.disk_bytes;
    }
    Ok(used)
}

pub async fn violation(
    db: &DbConn,
    group_id: Uuid,
    except: Option<Uuid>,
    wanted: Resources,
) -> Result<Option<&'static str>, DbErr> {
    let Some(limits) = ResourceGroupQuotas::find_by_id(group_id).one(db).await? else {
        return Ok(None);
    };
    Ok(exceeded(
        &limits,
        usage(db, group_id, except).await?,
        wanted,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn limits(cpu: Option<i64>) -> resource_group_quotas::Model {
        resource_group_quotas::Model {
            resource_group_id: Uuid::nil(),
            cpu_millicores: cpu,
            memory_bytes: None,
            storage_bytes: None,
        }
    }

    #[test]
    fn missing_limits_are_unlimited_and_set_limits_include_current_usage() {
        let mut wanted = Resources::default();
        wanted.add_node(1000, 1, 1, 3);
        let used = Resources {
            cpu_millicores: 1000,
            ..Resources::default()
        };

        assert!(exceeded(&limits(None), used, wanted).is_none());
        assert!(exceeded(&limits(Some(4000)), used, wanted).is_none());
        assert!(exceeded(&limits(Some(3999)), used, wanted).is_some());
    }
}

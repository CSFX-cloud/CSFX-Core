use entity::{
    entities::{managed_services, resource_group_quotas, workloads},
    ManagedServices, ResourceGroupQuotas, Workloads,
};
use sea_orm::{
    ColumnTrait, ConnectionTrait, DbBackend, DbErr, EntityTrait, QueryFilter, Statement,
};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::databases::{self, spec::DatabaseSpec};
use crate::kubernetes::{self, spec::ClusterSpec};

const BYTES_PER_GB: i64 = 1 << 30;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Resources {
    pub cpu_millicores: i64,
    pub memory_bytes: i64,
    pub storage_bytes: i64,
}

impl Resources {
    pub fn extend(&mut self, other: Resources) {
        self.cpu_millicores = self.cpu_millicores.saturating_add(other.cpu_millicores);
        self.memory_bytes = self.memory_bytes.saturating_add(other.memory_bytes);
        self.storage_bytes = self.storage_bytes.saturating_add(other.storage_bytes);
    }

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

fn service_resources(service: managed_services::Model) -> Resources {
    let resources = match service.kind.as_str() {
        kubernetes::KIND => {
            serde_json::from_value::<ClusterSpec>(service.spec).map(|spec| spec.resources())
        }
        databases::KIND => {
            serde_json::from_value::<DatabaseSpec>(service.spec).map(|spec| spec.resources())
        }
        _ => return Resources::default(),
    };
    resources.unwrap_or_default()
}

async fn usage(
    db: &impl ConnectionTrait,
    group_id: Uuid,
    except: Option<Uuid>,
) -> Result<Resources, DbErr> {
    let mut used = Resources::default();
    let loose = Workloads::find()
        .filter(workloads::Column::ResourceGroupId.eq(group_id))
        .filter(workloads::Column::ManagedServiceId.is_null())
        .all(db)
        .await?;
    for row in loose {
        used.cpu_millicores += i64::from(row.cpu_millicores);
        used.memory_bytes += row.memory_bytes;
        used.storage_bytes += row.disk_bytes;
    }
    let services = ManagedServices::find()
        .filter(managed_services::Column::ResourceGroupId.eq(group_id))
        .all(db)
        .await?;
    for service in services.into_iter().filter(|row| Some(row.id) != except) {
        used.extend(service_resources(service));
    }
    Ok(used)
}

pub async fn violation(
    db: &impl ConnectionTrait,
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

pub async fn lock_group(db: &impl ConnectionTrait, group_id: Uuid) -> Result<(), DbErr> {
    db.execute(Statement::from_sql_and_values(
        DbBackend::Postgres,
        "SELECT pg_advisory_xact_lock(hashtext($1))",
        [group_id.to_string().into()],
    ))
    .await?;
    Ok(())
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

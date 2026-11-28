use entity::{
    organization, permission, resource_group_members, role, role_permission, user_organization,
    Organization, Permission, ResourceGroupMembers, Role, RolePermission, UserOrganization,
};
use sea_orm::{
    sea_query::SelectStatement, ActiveModelTrait, ActiveValue, ColumnTrait, DatabaseConnection,
    EntityTrait, QueryFilter, QuerySelect, QueryTrait,
};
use std::sync::{Arc, LazyLock};
use std::time::Duration;
use tracing::info;
use uuid::Uuid;

use crate::{cache_sync, ttl_cache::TtlCache};

const PERMISSION_CACHE_TTL: Duration = Duration::from_secs(30);

pub fn forget_granted_permissions() {
    GRANTED.clear();
    GROUP_GRANTED.clear();
}

type GrantedPermissions = Arc<Vec<(String, String)>>;

static GRANTED: LazyLock<TtlCache<GrantedPermissions>> =
    LazyLock::new(|| TtlCache::new(PERMISSION_CACHE_TTL));
static GROUP_GRANTED: LazyLock<TtlCache<GrantedPermissions>> =
    LazyLock::new(|| TtlCache::new(PERMISSION_CACHE_TTL));

fn grants(granted: &GrantedPermissions, resource: &str, action: &str) -> bool {
    granted
        .iter()
        .any(|(res, act)| res == resource && (act == action || act == "*"))
}

#[derive(Debug, Clone)]
pub struct RbacService {
    db: DatabaseConnection,
}

impl RbacService {
    pub fn new(db: DatabaseConnection) -> Self {
        Self { db }
    }

    pub async fn has_permission(
        &self,
        user_id: Uuid,
        organization_id: Uuid,
        resource: &str,
        action: &str,
    ) -> Result<bool, Box<dyn std::error::Error>> {
        let granted = self.granted_permissions(user_id, organization_id).await?;
        Ok(grants(&granted, resource, action))
    }

    pub async fn has_group_permission(
        &self,
        user_id: Uuid,
        group_id: Uuid,
        resource: &str,
        action: &str,
    ) -> Result<bool, Box<dyn std::error::Error>> {
        let granted = self.group_permissions(user_id, group_id).await?;
        Ok(grants(&granted, resource, action))
    }

    pub async fn has_any_group_permission(
        &self,
        user_id: Uuid,
        resource: &str,
        action: &str,
    ) -> Result<bool, Box<dyn std::error::Error>> {
        let roles = ResourceGroupMembers::find()
            .select_only()
            .column(resource_group_members::Column::RoleId)
            .filter(resource_group_members::Column::UserId.eq(user_id))
            .into_query();
        let granted: GrantedPermissions = Arc::new(self.permissions_of_roles(roles).await?);
        Ok(grants(&granted, resource, action))
    }

    async fn group_permissions(
        &self,
        user_id: Uuid,
        group_id: Uuid,
    ) -> Result<GrantedPermissions, Box<dyn std::error::Error>> {
        let key = format!("{user_id}:{group_id}");
        if let Some(cached) = GROUP_GRANTED.get(&key) {
            return Ok(cached);
        }
        let roles = ResourceGroupMembers::find()
            .select_only()
            .column(resource_group_members::Column::RoleId)
            .filter(resource_group_members::Column::UserId.eq(user_id))
            .filter(resource_group_members::Column::ResourceGroupId.eq(group_id))
            .into_query();
        let granted: GrantedPermissions = Arc::new(self.permissions_of_roles(roles).await?);
        GROUP_GRANTED.insert(&key, granted.clone());
        Ok(granted)
    }

    async fn permissions_of_roles(
        &self,
        roles: SelectStatement,
    ) -> Result<Vec<(String, String)>, Box<dyn std::error::Error>> {
        let role_grants = RolePermission::find()
            .select_only()
            .column(role_permission::Column::PermissionId)
            .filter(role_permission::Column::RoleId.in_subquery(roles))
            .into_query();
        Ok(Permission::find()
            .filter(permission::Column::Id.in_subquery(role_grants))
            .all(&self.db)
            .await?
            .into_iter()
            .map(|p| (p.resource, p.action))
            .collect())
    }

    async fn granted_permissions(
        &self,
        user_id: Uuid,
        organization_id: Uuid,
    ) -> Result<GrantedPermissions, Box<dyn std::error::Error>> {
        let key = format!("{user_id}:{organization_id}");
        if let Some(cached) = GRANTED.get(&key) {
            return Ok(cached);
        }
        let member_roles = UserOrganization::find()
            .select_only()
            .column(user_organization::Column::RoleId)
            .filter(user_organization::Column::UserId.eq(user_id))
            .filter(user_organization::Column::OrganizationId.eq(organization_id))
            .into_query();
        let granted: GrantedPermissions = Arc::new(self.permissions_of_roles(member_roles).await?);
        GRANTED.insert(&key, granted.clone());
        Ok(granted)
    }

    /// Get all permissions for a role
    pub async fn get_role_permissions(
        &self,
        role_id: Uuid,
    ) -> Result<Vec<permission::Model>, Box<dyn std::error::Error>> {
        let role_perms = RolePermission::find()
            .filter(role_permission::Column::RoleId.eq(role_id))
            .all(&self.db)
            .await?;

        let permission_ids: Vec<Uuid> = role_perms.iter().map(|rp| rp.permission_id).collect();

        let permissions = Permission::find()
            .filter(permission::Column::Id.is_in(permission_ids))
            .all(&self.db)
            .await?;

        Ok(permissions)
    }

    /// Get user's organizations
    #[allow(dead_code)]
    pub async fn get_user_organizations(
        &self,
        user_id: Uuid,
    ) -> Result<Vec<organization::Model>, Box<dyn std::error::Error>> {
        let user_orgs = UserOrganization::find()
            .filter(user_organization::Column::UserId.eq(user_id))
            .all(&self.db)
            .await?;

        let org_ids: Vec<Uuid> = user_orgs.iter().map(|uo| uo.organization_id).collect();

        let organizations = Organization::find()
            .filter(organization::Column::Id.is_in(org_ids))
            .all(&self.db)
            .await?;

        Ok(organizations)
    }

    /// Get user's role in an organization
    pub async fn get_user_role(
        &self,
        user_id: Uuid,
        organization_id: Uuid,
    ) -> Result<Option<role::Model>, Box<dyn std::error::Error>> {
        let user_org = UserOrganization::find()
            .filter(user_organization::Column::UserId.eq(user_id))
            .filter(user_organization::Column::OrganizationId.eq(organization_id))
            .one(&self.db)
            .await?;

        if let Some(uo) = user_org {
            let role = Role::find_by_id(uo.role_id).one(&self.db).await?;
            Ok(role)
        } else {
            Ok(None)
        }
    }

    /// Assign a role to a user in an organization
    pub async fn assign_role_to_user(
        &self,
        user_id: Uuid,
        organization_id: Uuid,
        role_id: Uuid,
    ) -> Result<user_organization::Model, Box<dyn std::error::Error>> {
        // Check if user is already in organization
        let existing = UserOrganization::find()
            .filter(user_organization::Column::UserId.eq(user_id))
            .filter(user_organization::Column::OrganizationId.eq(organization_id))
            .one(&self.db)
            .await?;

        if let Some(existing) = existing {
            let mut active: user_organization::ActiveModel = existing.clone().into();
            active.role_id = ActiveValue::Set(role_id);
            let updated = active.update(&self.db).await?;
            cache_sync::invalidate(&self.db).await;
            info!(user_id = %user_id, organization_id = %organization_id, role_id = %role_id, "role updated");
            Ok(updated)
        } else {
            let new_user_org = user_organization::ActiveModel {
                id: ActiveValue::Set(Uuid::new_v4()),
                user_id: ActiveValue::Set(user_id),
                organization_id: ActiveValue::Set(organization_id),
                role_id: ActiveValue::Set(role_id),
                joined_at: ActiveValue::Set(chrono::Utc::now().naive_utc()),
            };

            let result = new_user_org.insert(&self.db).await?;
            cache_sync::invalidate(&self.db).await;
            info!(user_id = %user_id, organization_id = %organization_id, role_id = %role_id, "role assigned");
            Ok(result)
        }
    }

    /// Remove user from organization
    pub async fn remove_user_from_organization(
        &self,
        user_id: Uuid,
        organization_id: Uuid,
    ) -> Result<(), Box<dyn std::error::Error>> {
        UserOrganization::delete_many()
            .filter(user_organization::Column::UserId.eq(user_id))
            .filter(user_organization::Column::OrganizationId.eq(organization_id))
            .exec(&self.db)
            .await?;
        ResourceGroupMembers::delete_many()
            .filter(resource_group_members::Column::UserId.eq(user_id))
            .exec(&self.db)
            .await?;
        cache_sync::invalidate(&self.db).await;

        Ok(())
    }

    /// Create a new role in an organization
    pub async fn create_role(
        &self,
        organization_id: Uuid,
        name: String,
        description: Option<String>,
        is_system_role: bool,
    ) -> Result<role::Model, Box<dyn std::error::Error>> {
        let new_role = role::ActiveModel {
            id: ActiveValue::Set(Uuid::new_v4()),
            name: ActiveValue::Set(name),
            description: ActiveValue::Set(description),
            organization_id: ActiveValue::Set(organization_id),
            is_system_role: ActiveValue::Set(is_system_role),
            created_at: ActiveValue::Set(chrono::Utc::now().naive_utc()),
        };

        let result = new_role.insert(&self.db).await?;
        Ok(result)
    }

    /// Assign permissions to a role
    pub async fn assign_permissions_to_role(
        &self,
        role_id: Uuid,
        permission_ids: Vec<Uuid>,
    ) -> Result<(), Box<dyn std::error::Error>> {
        // Delete existing permissions
        RolePermission::delete_many()
            .filter(role_permission::Column::RoleId.eq(role_id))
            .exec(&self.db)
            .await?;
        cache_sync::invalidate(&self.db).await;

        // Add new permissions
        for permission_id in permission_ids {
            let role_perm = role_permission::ActiveModel {
                role_id: ActiveValue::Set(role_id),
                permission_id: ActiveValue::Set(permission_id),
            };
            role_perm.insert(&self.db).await?;
        }
        cache_sync::invalidate(&self.db).await;

        Ok(())
    }

    /// Get organization members with their roles
    pub async fn get_organization_members(
        &self,
        organization_id: Uuid,
    ) -> Result<Vec<(user_organization::Model, role::Model)>, Box<dyn std::error::Error>> {
        let members = UserOrganization::find()
            .filter(user_organization::Column::OrganizationId.eq(organization_id))
            .find_also_related(Role)
            .all(&self.db)
            .await?;

        let result = members
            .into_iter()
            .filter_map(|(uo, role)| role.map(|r| (uo, r)))
            .collect();

        Ok(result)
    }
}

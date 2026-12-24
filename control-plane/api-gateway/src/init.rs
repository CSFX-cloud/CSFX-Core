use entity::{
    organization, permission, role, role_permission, Organization, Permission, Role, RolePermission,
};
use sea_orm::{ActiveValue, ColumnTrait, DatabaseConnection, EntityTrait, QueryFilter, QueryOrder};
use uuid::Uuid;

pub async fn initialize_database(
    db: &DatabaseConnection,
) -> Result<uuid::Uuid, Box<dyn std::error::Error>> {
    tracing::info!("Initializing database with default data...");

    // 1. Create RSA key pair if not exists
    crate::auth_service::AuthService::new(db.clone())
        .get_or_create_rsa_key("main")
        .await?;

    // 2. Create default organization
    let default_org_exists = Organization::find()
        .order_by_asc(organization::Column::CreatedAt)
        .one(db)
        .await?;

    let default_org_id = if let Some(org) = default_org_exists {
        tracing::info!("Default organization already exists");
        org.id
    } else {
        tracing::info!("Creating default organization...");
        let org_id = Uuid::new_v4();
        let now = chrono::Utc::now().naive_utc();
        let new_org = organization::ActiveModel {
            id: ActiveValue::Set(org_id),
            name: ActiveValue::Set("csfx".to_string()),
            description: ActiveValue::NotSet,
            created_at: ActiveValue::Set(now),
            updated_at: ActiveValue::Set(now),
        };
        Organization::insert(new_org)
            .exec_without_returning(db)
            .await?;
        tracing::info!("Default organization created");
        org_id
    };

    // 3. Create default permissions
    let permissions_to_create = vec![
        (
            "organization.view",
            "organization",
            "view",
            "View organization details",
        ),
        (
            "organization.update",
            "organization",
            "update",
            "Update organization",
        ),
        (
            "organization.delete",
            "organization",
            "delete",
            "Delete organization",
        ),
        (
            "members.view",
            "members",
            "view",
            "View organization members",
        ),
        (
            "members.create",
            "members",
            "create",
            "Add members to organization",
        ),
        ("members.update", "members", "update", "Update member roles"),
        (
            "members.delete",
            "members",
            "delete",
            "Remove members from organization",
        ),
        ("users.view", "users", "view", "View user list and details"),
        ("users.create", "users", "create", "Create new users"),
        ("users.update", "users", "update", "Update user details"),
        ("users.delete", "users", "delete", "Delete users"),
        ("agents.view", "agents", "view", "View agents and metrics"),
        (
            "agents.manage",
            "agents",
            "manage",
            "Register and manage agents",
        ),
        ("workloads.view", "workloads", "view", "View workloads"),
        (
            "workloads.manage",
            "workloads",
            "manage",
            "Create and delete workloads",
        ),
        (
            "volumes.view",
            "volumes",
            "view",
            "View volumes and snapshots",
        ),
        (
            "volumes.manage",
            "volumes",
            "manage",
            "Create, attach, detach and delete volumes",
        ),
        (
            "networks.view",
            "networks",
            "view",
            "View networks and policies",
        ),
        (
            "networks.manage",
            "networks",
            "manage",
            "Create and manage networks",
        ),
        (
            "system.manage",
            "system",
            "manage",
            "Trigger control plane updates",
        ),
        (
            "resource_groups.view",
            "resource_groups",
            "view",
            "View resource groups and their resources",
        ),
        (
            "resource_groups.manage",
            "resource_groups",
            "manage",
            "Create, update, and delete resource groups",
        ),
        (
            "kubernetes.view",
            "kubernetes",
            "view",
            "View kubernetes clusters",
        ),
        (
            "kubernetes.manage",
            "kubernetes",
            "manage",
            "Create, scale and delete kubernetes clusters",
        ),
        (
            "databases.view",
            "databases",
            "view",
            "View managed databases, their schema and performance",
        ),
        (
            "databases.manage",
            "databases",
            "manage",
            "Create, scale, restore and delete managed databases and read their data and credentials",
        ),
        ("logs.view", "logs", "view", "View system and service logs"),
        (
            "logs.manage",
            "logs",
            "manage",
            "Manage log retention settings",
        ),
        (
            "buckets.view",
            "buckets",
            "view",
            "View buckets and access keys",
        ),
        (
            "buckets.manage",
            "buckets",
            "manage",
            "Create, update and delete buckets and access keys",
        ),
        (
            "secrets.view",
            "secrets",
            "view",
            "View vaults, secret metadata and the vault audit log",
        ),
        (
            "secrets.manage",
            "secrets",
            "manage",
            "Create, update and delete vaults, secrets and access grants",
        ),
        (
            "vaults.create",
            "vaults",
            "create",
            "Create vaults in resource groups",
        ),
        (
            "secrets.grant",
            "secrets",
            "grant",
            "Create and revoke vault access grants",
        ),
        (
            "secrets.reveal",
            "secrets",
            "reveal",
            "Reveal secret values with two factor authentication and a reason",
        ),
        (
            "roles.manage",
            "roles",
            "manage",
            "Create, update and delete roles and their permissions",
        ),
        (
            "idp.manage",
            "idp",
            "manage",
            "Manage identity providers and group mappings",
        ),
    ];

    let mut permission_map = std::collections::HashMap::new();
    let mut created_permissions = Vec::new();

    for (name, resource, action, description) in permissions_to_create {
        let perm_exists = Permission::find()
            .filter(permission::Column::Name.eq(name))
            .one(db)
            .await?;

        let perm_id = if let Some(perm) = perm_exists {
            perm.id
        } else {
            let perm_id = Uuid::new_v4();
            let new_perm = permission::ActiveModel {
                id: ActiveValue::Set(perm_id),
                name: ActiveValue::Set(name.to_string()),
                resource: ActiveValue::Set(resource.to_string()),
                action: ActiveValue::Set(action.to_string()),
                description: ActiveValue::Set(Some(description.to_string())),
            };
            Permission::insert(new_perm)
                .exec_without_returning(db)
                .await?;
            created_permissions.push(name);
            perm_id
        };

        permission_map.insert(name, perm_id);
    }

    inherit_vault_permissions(db, &permission_map, &created_permissions).await?;

    // 4. Create default roles
    let admin_role_exists = Role::find()
        .filter(role::Column::Name.eq("Admin"))
        .filter(role::Column::OrganizationId.eq(default_org_id))
        .one(db)
        .await?;

    let admin_role_id = if let Some(role) = admin_role_exists {
        tracing::info!("Admin role already exists");
        role.id
    } else {
        tracing::info!("Creating Admin role...");
        let role_id = Uuid::new_v4();
        let now = chrono::Utc::now().naive_utc();
        let new_role = role::ActiveModel {
            id: ActiveValue::Set(role_id),
            name: ActiveValue::Set("Admin".to_string()),
            description: ActiveValue::Set(Some("Full access to organization".to_string())),
            organization_id: ActiveValue::Set(default_org_id),
            is_system_role: ActiveValue::Set(true),
            restrict_resource_groups: ActiveValue::Set(false),
            created_at: ActiveValue::Set(now),
        };
        Role::insert(new_role).exec_without_returning(db).await?;
        tracing::info!("Admin role created");
        role_id
    };

    let admin_existing_perm_ids: std::collections::HashSet<Uuid> = RolePermission::find()
        .filter(role_permission::Column::RoleId.eq(admin_role_id))
        .all(db)
        .await?
        .into_iter()
        .map(|rp| rp.permission_id)
        .collect();

    let mut admin_granted = 0;
    for perm_id in permission_map.values() {
        if admin_existing_perm_ids.contains(perm_id) {
            continue;
        }
        let role_perm = role_permission::ActiveModel {
            role_id: ActiveValue::Set(admin_role_id),
            permission_id: ActiveValue::Set(*perm_id),
        };
        RolePermission::insert(role_perm)
            .exec_without_returning(db)
            .await?;
        admin_granted += 1;
    }
    if admin_granted > 0 {
        tracing::info!(
            count = admin_granted,
            "granted missing permissions to Admin role"
        );
    }

    // 4b. Create Operator role
    let operator_role_exists = Role::find()
        .filter(role::Column::Name.eq("Operator"))
        .filter(role::Column::OrganizationId.eq(default_org_id))
        .one(db)
        .await?;

    if operator_role_exists.is_none() {
        tracing::info!("Creating Operator role...");
        let role_id = Uuid::new_v4();
        let now = chrono::Utc::now().naive_utc();
        let new_role = role::ActiveModel {
            id: ActiveValue::Set(role_id),
            name: ActiveValue::Set("Operator".to_string()),
            description: ActiveValue::Set(Some("Can manage resources but not users".to_string())),
            organization_id: ActiveValue::Set(default_org_id),
            is_system_role: ActiveValue::Set(true),
            restrict_resource_groups: ActiveValue::Set(false),
            created_at: ActiveValue::Set(now),
        };
        Role::insert(new_role).exec_without_returning(db).await?;

        let operator_perms = [
            "agents.view",
            "agents.manage",
            "workloads.view",
            "workloads.manage",
            "volumes.view",
            "volumes.manage",
            "networks.view",
            "networks.manage",
            "members.view",
            "resource_groups.view",
            "resource_groups.manage",
            "logs.view",
            "buckets.view",
            "buckets.manage",
            "secrets.view",
            "secrets.manage",
            "vaults.create",
            "secrets.grant",
            "kubernetes.view",
            "kubernetes.manage",
            "databases.view",
            "databases.manage",
        ];
        for perm_name in operator_perms {
            if let Some(perm_id) = permission_map.get(perm_name) {
                let role_perm = role_permission::ActiveModel {
                    role_id: ActiveValue::Set(role_id),
                    permission_id: ActiveValue::Set(*perm_id),
                };
                RolePermission::insert(role_perm)
                    .exec_without_returning(db)
                    .await?;
            }
        }
        tracing::info!("Operator role created");
    }

    // 4c. Create Viewer role
    let viewer_role_exists = Role::find()
        .filter(role::Column::Name.eq("Viewer"))
        .filter(role::Column::OrganizationId.eq(default_org_id))
        .one(db)
        .await?;

    if viewer_role_exists.is_none() {
        tracing::info!("Creating Viewer role...");
        let role_id = Uuid::new_v4();
        let now = chrono::Utc::now().naive_utc();
        let new_role = role::ActiveModel {
            id: ActiveValue::Set(role_id),
            name: ActiveValue::Set("Viewer".to_string()),
            description: ActiveValue::Set(Some("Read-only access to resources".to_string())),
            organization_id: ActiveValue::Set(default_org_id),
            is_system_role: ActiveValue::Set(true),
            restrict_resource_groups: ActiveValue::Set(false),
            created_at: ActiveValue::Set(now),
        };
        Role::insert(new_role).exec_without_returning(db).await?;

        let viewer_perms = [
            "agents.view",
            "workloads.view",
            "volumes.view",
            "networks.view",
            "organization.view",
            "members.view",
            "resource_groups.view",
            "logs.view",
            "buckets.view",
            "secrets.view",
            "kubernetes.view",
            "databases.view",
        ];
        for perm_name in viewer_perms {
            if let Some(perm_id) = permission_map.get(perm_name) {
                let role_perm = role_permission::ActiveModel {
                    role_id: ActiveValue::Set(role_id),
                    permission_id: ActiveValue::Set(*perm_id),
                };
                RolePermission::insert(role_perm)
                    .exec_without_returning(db)
                    .await?;
            }
        }
        tracing::info!("Viewer role created");
    }

    crate::setup::reconcile_legacy(db).await?;

    tracing::info!("Database initialization completed");
    Ok(default_org_id)
}

const INHERITED_VAULT_PERMISSIONS: [&str; 2] = ["vaults.create", "secrets.grant"];

async fn inherit_vault_permissions(
    db: &DatabaseConnection,
    permission_map: &std::collections::HashMap<&str, Uuid>,
    created_permissions: &[&str],
) -> Result<(), Box<dyn std::error::Error>> {
    let Some(manage_id) = permission_map.get("secrets.manage") else {
        return Ok(());
    };
    let holders = RolePermission::find()
        .filter(role_permission::Column::PermissionId.eq(*manage_id))
        .all(db)
        .await?;
    for name in INHERITED_VAULT_PERMISSIONS {
        if !created_permissions.contains(&name) {
            continue;
        }
        let rows = holders.iter().map(|holder| role_permission::ActiveModel {
            role_id: ActiveValue::Set(holder.role_id),
            permission_id: ActiveValue::Set(permission_map[name]),
        });
        for row in rows {
            RolePermission::insert(row)
                .exec_without_returning(db)
                .await?;
        }
        tracing::info!(
            permission = name,
            roles = holders.len(),
            "granted new vault permission to roles managing secrets"
        );
    }
    Ok(())
}

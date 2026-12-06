<script lang="ts">
    import { onMount } from "svelte";
    import { Eye, Pencil, Plus, Trash2 } from "@lucide/svelte";
    import ActionMenu from "$lib/components/resource-group/action-menu.svelte";
    import type { MenuAction } from "$lib/components/resource-group/menu-action";
    import { deleteRole, listPermissions, listRoles, type Permission, type Role } from "$lib/api/roles";
    import { listResourceGroups, type ResourceGroup } from "$lib/api/resource-groups";
    import { pluralize } from "$lib/utils/format";
    import RoleDrawer from "$lib/components/settings/role-drawer.svelte";
    import SettingsPage from "$lib/components/settings/settings-page.svelte";

    let roles = $state<Role[]>([]);
    let permissions = $state<Permission[]>([]);
    let resourceGroups = $state<ResourceGroup[]>([]);
    let loading = $state(true);
    let error = $state<string | null>(null);
    let pendingDeleteId = $state<string | null>(null);
    let drawer = $state<RoleDrawer | null>(null);

    async function load() {
        try {
            [roles, permissions, resourceGroups] = await Promise.all([
                listRoles(),
                listPermissions(),
                listResourceGroups(),
            ]);
            error = null;
        } catch (e) {
            error = e instanceof Error ? e.message : "Failed to load roles";
        } finally {
            loading = false;
        }
    }

    async function remove(role: Role) {
        try {
            await deleteRole(role.id);
            pendingDeleteId = null;
            await load();
        } catch (e) {
            pendingDeleteId = null;
            error = e instanceof Error ? e.message : "Failed to delete role";
        }
    }

    function roleActions(role: Role): MenuAction[] {
        const open: MenuAction = { label: role.is_system_role ? "View" : "Edit", icon: role.is_system_role ? Eye : Pencil, onselect: () => drawer?.open(role) };
        return role.is_system_role ? [open] : [open, { label: "Delete", icon: Trash2, danger: true, onselect: () => (pendingDeleteId = role.id) }];
    }

    function scopeLabel(role: Role): string {
        return role.restrict_resource_groups ? pluralize(role.resource_group_ids.length, "resource group") : "All resource groups";
    }

    onMount(load);
</script>

<RoleDrawer bind:this={drawer} {permissions} {resourceGroups} onSaved={load} />

<SettingsPage title="Roles" description="Roles bundle permissions. Assign them to users or map them to identity provider groups." {error}>
    {#snippet actions()}
        <button class="cx-btn cx-btn--primary cx-btn--sm" type="button" onclick={() => drawer?.open(null)}>
            <Plus class="cx-i" aria-hidden="true" />
            Create role
        </button>
    {/snippet}

    {#if loading}
        <div class="db-skeleton-list" aria-hidden="true">
            {#each { length: 3 } as _, index (index)}<span class="db-skeleton db-skeleton--row"></span>{/each}
        </div>
    {:else}
        <section aria-label="Roles">
            <div class="cx-table-frame">
                <table class="cx-table cx-data-table">
                    <thead><tr><th>Role</th><th>Type</th><th>Permissions</th><th>Scope</th><th><span class="db-sr-only">Actions</span></th></tr></thead>
                    <tbody>
                        {#each roles as role (role.id)}
                            <tr>
                                <td>
                                    <span class="rs-text">
                                        <button class="rs-link" type="button" onclick={() => drawer?.open(role)}>{role.name}</button>
                                        <span>{role.description ?? "No description"}</span>
                                    </span>
                                </td>
                                <td class="cx-soft">{role.is_system_role ? "System" : "Custom"}</td>
                                <td class="cx-num">{role.permission_ids.length}</td>
                                <td class="cx-soft">{scopeLabel(role)}</td>
                                <td>
                                    <div class="db-actions st-row-actions">
                                        {#if pendingDeleteId === role.id}
                                            <button class="cx-btn cx-btn--primary cx-btn--sm nd-danger" type="button" onclick={() => remove(role)}>Delete role</button>
                                            <button class="cx-btn cx-btn--ghost cx-btn--sm" type="button" onclick={() => (pendingDeleteId = null)}>Cancel</button>
                                        {:else}
                                            <ActionMenu label="Actions for {role.name}" actions={roleActions(role)} />
                                        {/if}
                                    </div>
                                </td>
                            </tr>
                        {/each}
                    </tbody>
                </table>
            </div>
        </section>
    {/if}
</SettingsPage>

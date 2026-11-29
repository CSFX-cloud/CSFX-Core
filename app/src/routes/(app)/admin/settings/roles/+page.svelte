<script lang="ts">
    import { onMount } from "svelte";
    import { Plus } from "@lucide/svelte";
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

    function scopeLabel(role: Role): string {
        return role.restrict_resource_groups ? pluralize(role.resource_group_ids.length, "resource group") : "All resource groups";
    }

    onMount(load);
</script>

<RoleDrawer bind:this={drawer} {permissions} {resourceGroups} onSaved={load} />

<SettingsPage title="Roles" description="Roles bundle permissions. Assign them to users or map them to identity provider groups.">
    {#snippet actions()}
        <button class="cx-btn cx-btn--primary cx-btn--sm" type="button" onclick={() => drawer?.open(null)}>
            <Plus class="cx-i" aria-hidden="true" />
            Create role
        </button>
    {/snippet}

    {#if error}<p class="cx-hint cx-hint--error">{error}</p>{/if}

    {#if loading}
        <div class="db-skeleton db-skeleton--row" style="height: 96px" aria-hidden="true"></div>
    {:else}
        <section class="cx-panel st-panel" aria-label="Roles">
            <div>
                {#each roles as role (role.id)}
                    <div class="st-role">
                        <div style="min-width: 0">
                            <h3>{role.name}{#if role.is_system_role}<span class="cx-badge">System</span>{/if}</h3>
                            <p>{role.description ?? "No description"} &middot; {pluralize(role.permission_ids.length, "permission")} &middot; {scopeLabel(role)}</p>
                        </div>
                        <div class="db-actions" style="flex-shrink: 0">
                            <button class="cx-btn cx-btn--secondary cx-btn--sm" type="button" onclick={() => drawer?.open(role)}>
                                {role.is_system_role ? "View" : "Edit"}
                            </button>
                            {#if !role.is_system_role}
                                {#if pendingDeleteId === role.id}
                                    <button class="cx-btn cx-btn--primary cx-btn--sm nd-danger" type="button" onclick={() => remove(role)}>Confirm</button>
                                    <button class="cx-btn cx-btn--ghost cx-btn--sm" type="button" onclick={() => (pendingDeleteId = null)}>Cancel</button>
                                {:else}
                                    <button class="cx-btn cx-btn--ghost cx-btn--sm" type="button" onclick={() => (pendingDeleteId = role.id)}>Delete</button>
                                {/if}
                            {/if}
                        </div>
                    </div>
                {/each}
            </div>
        </section>
    {/if}
</SettingsPage>

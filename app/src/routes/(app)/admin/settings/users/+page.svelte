<script lang="ts">
    import { onMount } from "svelte";
    import { Plus, RefreshCw, Users } from "@lucide/svelte";
    import { auth } from "$lib/auth/store.svelte";
    import {
        deleteUser,
        listOrganizationRoles,
        listUsers,
        updateUserRole,
        type OrganizationRole,
        type OrganizationUser,
    } from "$lib/api/users";
    import EmptyState from "$lib/components/design-system/empty-state.svelte";
    import StatusIndicator from "$lib/components/design-system/status-indicator.svelte";
    import CreateUserDialog from "$lib/components/settings/create-user-dialog.svelte";
    import UserAvatar from "$lib/components/user-avatar.svelte";
    import SettingsPage from "$lib/components/settings/settings-page.svelte";
    import UserDrawer from "$lib/components/settings/user-drawer.svelte";

    let users = $state<OrganizationUser[]>([]);
    let roles = $state<OrganizationRole[]>([]);
    let loading = $state(true);
    let refreshing = $state(false);
    let busy = $state(false);
    let error = $state<string | null>(null);
    let selectedId = $state<string | null>(null);
    let createDialog = $state<CreateUserDialog | null>(null);

    const selected = $derived(users.find((user) => user.id === selectedId) ?? null);

    async function load() {
        refreshing = true;
        try {
            [users, roles] = await Promise.all([listUsers(), listOrganizationRoles()]);
            error = null;
        } catch (e) {
            error = e instanceof Error ? e.message : "Failed to load users";
        } finally {
            loading = false;
            refreshing = false;
        }
    }

    async function changeRole(roleId: string) {
        if (!selected || roleId === selected.role_id) return;
        busy = true;
        try {
            await updateUserRole(selected.id, roleId);
            await load();
            selectedId = null;
        } catch (e) {
            error = e instanceof Error ? e.message : "Failed to update role";
        } finally {
            busy = false;
        }
    }

    async function removeSelected() {
        if (!selected) return;
        busy = true;
        try {
            await deleteUser(selected.id);
            selectedId = null;
            await load();
        } catch (e) {
            error = e instanceof Error ? e.message : "Failed to delete user";
        } finally {
            busy = false;
        }
    }

    onMount(load);
</script>

<CreateUserDialog bind:this={createDialog} {roles} onCreated={load} />
<UserDrawer
    user={selected}
    {roles}
    isSelf={selected?.id === auth.user?.id}
    {busy}
    onClose={() => (selectedId = null)}
    onRoleChange={changeRole}
    onDelete={removeSelected}
/>

<SettingsPage title="Users" description="Manage everyone who can sign in." {error}>
    {#snippet actions()}
        <button class="cx-icon-btn" type="button" aria-label="Refresh" disabled={refreshing} onclick={load}>
            <RefreshCw class="cx-i {refreshing ? 'db-spin' : ''}" aria-hidden="true" />
        </button>
        <button class="cx-btn cx-btn--primary cx-btn--sm" type="button" onclick={() => createDialog?.open()}>
            <Plus class="cx-i" aria-hidden="true" />
            Create user
        </button>
    {/snippet}

    {#if loading}
        <div class="db-skeleton-list" aria-hidden="true">
            {#each { length: 3 } as _, index (index)}<span class="db-skeleton db-skeleton--row"></span>{/each}
        </div>
    {:else if users.length === 0}
        <EmptyState icon={Users} title="No users" description="Create a user so someone can sign in to this cluster." />
    {:else}
        <section aria-label="Users">
            <div class="cx-table-frame">
                <table class="cx-table cx-data-table">
                    <thead><tr><th>User</th><th>Email</th><th>Role</th><th>Sign-in</th><th>2FA</th><th>Joined</th></tr></thead>
                    <tbody>
                        {#each users as user (user.id)}
                            <tr>
                                <td>
                                    <div class="rs-name">
                                        <UserAvatar name={user.username} gravatarEmail={user.gravatar_email} />
                                        <button class="rs-link" type="button" onclick={() => (selectedId = user.id)}>{user.username}</button>
                                    </div>
                                </td>
                                <td class="cx-soft">{user.email ?? user.gravatar_email ?? "\u2014"}</td>
                                <td class="cx-soft">{user.role_name}</td>
                                <td class="cx-soft">{user.auth_source === "local" ? "Local" : "SSO"}</td>
                                <td><StatusIndicator tone={user.two_factor_enabled ? "success" : ""} label={user.two_factor_enabled ? "On" : "Off"} /></td>
                                <td class="cx-num">{user.joined_at.slice(0, 10)}</td>
                            </tr>
                        {/each}
                    </tbody>
                </table>
            </div>
        </section>
    {/if}
</SettingsPage>

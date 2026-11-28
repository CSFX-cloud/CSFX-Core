<script lang="ts">
    import { onMount } from "svelte";
    import { auth } from "$lib/auth/store.svelte";
    import { listOrganizationRoles, listUsers, updateUserRole, type OrganizationRole, type OrganizationUser } from "$lib/api/users";
    import UserAvatar from "$lib/components/user-avatar.svelte";

    let users = $state<OrganizationUser[]>([]);
    let roles = $state<OrganizationRole[]>([]);
    let loading = $state(true);
    let busyId = $state<string | null>(null);
    let error = $state<string | null>(null);

    async function load() {
        try {
            [users, roles] = await Promise.all([listUsers(), listOrganizationRoles()]);
            error = null;
        } catch (e) {
            error = e instanceof Error ? e.message : "Failed to load access";
        } finally {
            loading = false;
        }
    }

    async function changeRole(user: OrganizationUser, roleId: string) {
        if (roleId === user.role_id) return;
        busyId = user.id;
        try {
            await updateUserRole(user.id, roleId);
            await load();
        } catch (e) {
            error = e instanceof Error ? e.message : "Failed to update role";
        } finally {
            busyId = null;
        }
    }

    onMount(load);
</script>

<section class="cx-panel st-panel" aria-labelledby="gs-access">
    <div><h3 id="gs-access">Access</h3><p>Who can do what here. Roles apply to the whole organization, including this group.</p></div>
    {#if loading}
        <div class="db-skeleton-list" aria-hidden="true">
            {#each { length: 3 } as _, index (index)}<span class="db-skeleton db-skeleton--row"></span>{/each}
        </div>
    {:else}
        {#if error}<p class="cx-hint cx-hint--error">{error}</p>{/if}
        <div class="db-scroll">
            <table class="cx-table">
                <thead><tr><th>User</th><th>Role</th></tr></thead>
                <tbody>
                    {#each users as user (user.id)}
                        <tr>
                            <td>
                                <div class="rs-name">
                                    <UserAvatar name={user.username} gravatarEmail={user.gravatar_email} />
                                    <span>{user.username}</span>
                                </div>
                            </td>
                            <td>
                                <select
                                    class="cx-input"
                                    aria-label="Role of {user.username}"
                                    value={user.role_id}
                                    disabled={busyId !== null || user.id === auth.user?.id}
                                    onchange={(event) => changeRole(user, event.currentTarget.value)}
                                >
                                    {#each roles as role (role.id)}
                                        <option value={role.id}>{role.name}</option>
                                    {/each}
                                </select>
                            </td>
                        </tr>
                    {/each}
                </tbody>
            </table>
        </div>
        <p class="cx-hint">You cannot change your own role. Edit what a role may do under Settings, Roles.</p>
    {/if}
</section>

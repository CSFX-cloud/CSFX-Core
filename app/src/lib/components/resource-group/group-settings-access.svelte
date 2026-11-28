<script lang="ts">
    import { onMount } from "svelte";
    import { Plus, Trash2 } from "@lucide/svelte";
    import { listGroupMembers, removeGroupMember, setGroupMember, type GroupMember } from "$lib/api/resource-groups";
    import { listOrganizationRoles, listUsers, type OrganizationRole, type OrganizationUser } from "$lib/api/users";
    import UserAvatar from "$lib/components/user-avatar.svelte";

    let { groupId }: { groupId: string } = $props();

    let members = $state<GroupMember[]>([]);
    let users = $state<OrganizationUser[]>([]);
    let roles = $state<OrganizationRole[]>([]);
    let loading = $state(true);
    let busy = $state(false);
    let error = $state<string | null>(null);
    let newUserId = $state("");
    let newRoleId = $state("");

    const candidates = $derived(users.filter((user) => !members.some((member) => member.user_id === user.id)));
    const organizationRole = (userId: string) => users.find((user) => user.id === userId)?.role_name ?? "—";

    async function load() {
        try {
            members = await listGroupMembers(groupId);
            [users, roles] = await Promise.all([listUsers().catch(() => []), listOrganizationRoles().catch(() => [])]);
            error = null;
        } catch (e) {
            error = e instanceof Error ? e.message : "Failed to load members";
        } finally {
            loading = false;
        }
    }

    async function run(action: () => Promise<void>, failure: string) {
        busy = true;
        try {
            await action();
            await load();
        } catch (e) {
            error = e instanceof Error ? e.message : failure;
        } finally {
            busy = false;
        }
    }

    const changeRole = (member: GroupMember, roleId: string) =>
        roleId === member.role_id ? Promise.resolve() : run(() => setGroupMember(groupId, member.user_id, roleId), "Failed to update role");

    const remove = (member: GroupMember) => run(() => removeGroupMember(groupId, member.user_id), "Failed to remove member");

    const add = () =>
        run(async () => {
            await setGroupMember(groupId, newUserId, newRoleId);
            newUserId = "";
        }, "Failed to add member");

    onMount(load);
</script>

<section class="cx-panel st-panel" aria-labelledby="gs-access">
    <div>
        <h3 id="gs-access">Group roles</h3>
        <p>A group role adds its permissions inside this group. It never reduces what the organization role already allows.</p>
    </div>
    {#if error}<p class="cx-hint cx-hint--error">{error}</p>{/if}
    {#if loading}
        <div class="db-skeleton-list" aria-hidden="true">
            {#each { length: 2 } as _, index (index)}<span class="db-skeleton db-skeleton--row"></span>{/each}
        </div>
    {:else}
        {#if members.length === 0}
            <p class="cx-hint">No group roles yet. Everyone here currently gets access from their organization role only.</p>
        {:else}
            <div class="db-scroll">
                <table class="cx-table">
                    <thead><tr><th>User</th><th>Organization role</th><th>Group role</th><th><span class="db-sr-only">Actions</span></th></tr></thead>
                    <tbody>
                        {#each members as member (member.user_id)}
                            {@const profile = users.find((user) => user.id === member.user_id)}
                            <tr>
                                <td>
                                    <div class="rs-name">
                                        <UserAvatar name={member.username} gravatarEmail={profile?.gravatar_email ?? null} />
                                        <span>{member.username}</span>
                                    </div>
                                </td>
                                <td class="cx-soft">{organizationRole(member.user_id)}</td>
                                <td>
                                    <select class="cx-input" aria-label="Group role of {member.username}" value={member.role_id} disabled={busy} onchange={(event) => changeRole(member, event.currentTarget.value)}>
                                        {#each roles as role (role.id)}
                                            <option value={role.id}>{role.name}</option>
                                        {/each}
                                        {#if !roles.some((role) => role.id === member.role_id)}
                                            <option value={member.role_id}>{member.role_name}</option>
                                        {/if}
                                    </select>
                                </td>
                                <td>
                                    <button class="cx-icon-btn cx-icon-btn--sm nd-danger" type="button" aria-label="Remove {member.username}" title="Remove" disabled={busy} onclick={() => remove(member)}>
                                        <Trash2 class="cx-i" aria-hidden="true" />
                                    </button>
                                </td>
                            </tr>
                        {/each}
                    </tbody>
                </table>
            </div>
        {/if}
        {#if candidates.length > 0 && roles.length > 0}
            <form
                class="rd-row2"
                onsubmit={(event) => {
                    event.preventDefault();
                    add();
                }}
            >
                <select class="cx-input" aria-label="User" bind:value={newUserId}>
                    <option value="" disabled>Select a user</option>
                    {#each candidates as user (user.id)}
                        <option value={user.id}>{user.username}</option>
                    {/each}
                </select>
                <select class="cx-input" aria-label="Group role" bind:value={newRoleId}>
                    <option value="" disabled>Select a role</option>
                    {#each roles as role (role.id)}
                        <option value={role.id}>{role.name}</option>
                    {/each}
                </select>
                <button class="cx-btn cx-btn--secondary cx-btn--sm" type="submit" disabled={busy || !newUserId || !newRoleId}>
                    <Plus class="cx-i" aria-hidden="true" />
                    Add
                </button>
            </form>
        {/if}
    {/if}
</section>

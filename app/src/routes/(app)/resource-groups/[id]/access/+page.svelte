<script lang="ts">
    import GroupHeader from "$lib/components/resource-group/group-header.svelte";
    import { useResourceGroupState } from "$lib/components/resource-group/rg-state.svelte";
    import { breadcrumb } from "$lib/components/shell/breadcrumb.svelte";
    import { formatUtc } from "$lib/utils/format";

    const rg = useResourceGroupState();

    $effect(() => {
        breadcrumb.set(rg.group ? `${rg.group.name} / Access` : null);
        return () => breadcrumb.set(null);
    });
</script>

<GroupHeader />

<div class="db-content">
    <section class="cx-panel" aria-label="Access">
        <p class="cx-panel__sub">Roles are assigned per organization and apply to every resource group.</p>
        {#if rg.users.length === 0}
            <p class="cx-hint">No users available.</p>
        {:else}
            <div class="db-scroll">
                <table class="cx-table cx-data-table">
                    <thead><tr><th>User</th><th>Email</th><th>Role</th><th>Joined (UTC)</th></tr></thead>
                    <tbody>
                        {#each rg.users as user (user.id)}
                            <tr>
                                <td>{user.username}</td>
                                <td class="cx-soft">{user.email ?? "—"}</td>
                                <td class="cx-soft">{user.role_name}</td>
                                <td class="cx-num">{formatUtc(user.joined_at)}</td>
                            </tr>
                        {/each}
                    </tbody>
                </table>
            </div>
        {/if}
    </section>
</div>

<script lang="ts">
    import { untrack } from "svelte";
    import { listLogs, type LogEntry } from "$lib/api/logs";
    import { auth } from "$lib/auth/store.svelte";
    import GroupHeader from "$lib/components/resource-group/group-header.svelte";
    import { useResourceGroupState } from "$lib/components/resource-group/rg-state.svelte";
    import { breadcrumb } from "$lib/components/shell/breadcrumb.svelte";
    import { formatUtc } from "$lib/utils/format";

    const LOG_LIMIT = 200;

    const rg = useResourceGroupState();

    let entries = $state<LogEntry[]>([]);
    let loading = $state(true);
    let error = $state<string | null>(null);

    const memberIds = $derived(
        new Set([
            rg.rgId,
            ...rg.workloads.map((item) => item.id),
            ...rg.volumes.map((item) => item.id),
            ...rg.buckets.map((item) => item.id),
            ...rg.vaults.map((item) => item.id),
            ...rg.sites.map((item) => item.id),
            ...rg.registries.map((item) => item.id),
            ...rg.functions.map((item) => item.id),
            ...rg.gateways.map((item) => item.id),
        ]),
    );
    const visible = $derived(entries.filter((entry) => (entry.target_id && memberIds.has(entry.target_id)) || (entry.workload_id && memberIds.has(entry.workload_id))));
    const actorNames = $derived(new Map(rg.users.map((user) => [user.id, user.username])));

    async function load() {
        try {
            entries = (await listLogs({ kind: "user", limit: LOG_LIMIT })).entries;
        } catch (e) {
            error = e instanceof Error ? e.message : "Failed to load activity";
        } finally {
            loading = false;
        }
    }

    $effect(() => {
        if (auth.user) untrack(load);
    });

    $effect(() => {
        breadcrumb.set(rg.group ? `${rg.group.name} / Activity` : null);
        return () => breadcrumb.set(null);
    });
</script>

<GroupHeader />

<div class="db-content">
    <section class="cx-panel" aria-label="Activity">
        {#if error}
            <p class="cx-hint cx-hint--error">{error}</p>
        {:else if loading}
            <div class="db-skeleton sv-skeleton" aria-hidden="true"></div>
        {:else if visible.length === 0}
            <p class="cx-hint">No recorded activity for this resource group yet.</p>
        {:else}
            <div class="db-scroll">
                <table class="cx-table cx-data-table">
                    <thead><tr><th>Time (UTC)</th><th>Action</th><th>Actor</th><th>Target</th></tr></thead>
                    <tbody>
                        {#each visible as entry (entry.id)}
                            <tr>
                                <td class="cx-num">{formatUtc(entry.created_at)}</td>
                                <td>{entry.action ?? entry.message}</td>
                                <td class="cx-soft">{(entry.actor_user_id && actorNames.get(entry.actor_user_id)) ?? "—"}</td>
                                <td class="cx-soft">{entry.target_type ?? "—"}</td>
                            </tr>
                        {/each}
                    </tbody>
                </table>
            </div>
        {/if}
    </section>
</div>

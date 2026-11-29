<script lang="ts">
    import { untrack } from "svelte";
    import { HardDrive, Plus, RefreshCw } from "@lucide/svelte";
    import { auth } from "$lib/auth/store.svelte";
    import { listResourceGroups, listVolumes, listWorkloads, type Volume } from "$lib/api/resource-groups";
    import ServiceIcon from "$lib/components/shell/service-icon.svelte";
    import { badgeClass, statusLabel } from "$lib/utils/tone";

    const SKELETON_ROWS = 3;
    const ID_LENGTH = 8;

    let volumes = $state<Volume[]>([]);
    let groupNames = $state(new Map<string, string>());
    let workloadNames = $state(new Map<string, string>());
    let loading = $state(true);
    let refreshing = $state(false);
    let error = $state<string | null>(null);

    async function refresh() {
        if (refreshing) return;
        refreshing = true;
        try {
            const [loaded, groups, workloads] = await Promise.all([
                listVolumes(),
                listResourceGroups().catch(() => []),
                listWorkloads().catch(() => []),
            ]);
            volumes = loaded;
            groupNames = new Map(groups.map((group) => [group.id, group.name]));
            workloadNames = new Map(workloads.map((workload) => [workload.id, workload.service_name ?? workload.name]));
            error = null;
        } catch (e) {
            error = e instanceof Error ? e.message : "Failed to load volumes";
        } finally {
            refreshing = false;
            loading = false;
        }
    }

    $effect(() => {
        if (auth.user) untrack(refresh);
    });
</script>

<div class="db-content">
    <div class="db-head">
        <div>
            <h1 class="db-title">Block storage</h1>
            <p class="db-sub">Volumes across all resource groups.</p>
        </div>
        <div class="db-actions">
            <button class="cx-btn cx-btn--secondary cx-btn--sm" type="button" disabled={refreshing} aria-busy={refreshing} onclick={refresh}>
                <RefreshCw class="cx-i {refreshing ? 'db-spin' : ''}" aria-hidden="true" />
                Refresh
            </button>
        </div>
    </div>

    {#if error}
        <p class="cx-hint cx-hint--error">{error}</p>
    {:else if loading}
        <div class="db-skeleton-list" aria-hidden="true">
            {#each { length: SKELETON_ROWS } as _, index (index)}<span class="db-skeleton db-skeleton--row"></span>{/each}
        </div>
    {:else if volumes.length === 0}
        <section class="cx-stage empty bk-empty" aria-label="No volumes">
            <div class="cx-stage__canvas"></div>
            <div class="empty__in">
                <span class="glow" aria-hidden="true"><HardDrive class="cx-i" /></span>
                <h2>No volumes yet.</h2>
                <p>Volumes live inside a resource group and attach to a VM or container.</p>
                <a class="cx-btn cx-btn--primary cx-btn--sm" href="/resource-groups" style="margin-top: 8px">
                    <Plus class="cx-i" aria-hidden="true" />
                    Open resource groups
                </a>
            </div>
        </section>
    {:else}
        <section class="cx-panel" aria-label="All volumes">
            <div class="db-scroll">
                <table class="cx-table">
                    <thead>
                        <tr><th>Name</th><th>Status</th><th>Size</th><th>Attached to</th><th>Resource group</th><th>Created</th></tr>
                    </thead>
                    <tbody>
                        {#each volumes as volume (volume.id)}
                            <tr>
                                <td>
                                    <div class="rs-name">
                                        <ServiceIcon name="block-storage" />
                                        <span class="rs-text"><b>{volume.name}</b></span>
                                    </div>
                                </td>
                                <td><span class={badgeClass(volume.status)}>{statusLabel(volume.status)}</span></td>
                                <td class="cx-soft">{volume.size_gb} GB &middot; {volume.pool}</td>
                                <td class="cx-soft">{volume.attached_to_workload ? (workloadNames.get(volume.attached_to_workload) ?? volume.attached_to_workload.slice(0, ID_LENGTH)) : "—"}</td>
                                <td class="cx-soft">
                                    {#if volume.resource_group_id}
                                        <a class="cx-link rs-more" href="/resource-groups/{volume.resource_group_id}">{groupNames.get(volume.resource_group_id) ?? volume.resource_group_id.slice(0, ID_LENGTH)}</a>
                                    {:else}
                                        &mdash;
                                    {/if}
                                </td>
                                <td class="cx-num">{volume.created_at.slice(0, 10)}</td>
                            </tr>
                        {/each}
                    </tbody>
                </table>
            </div>
        </section>
    {/if}
</div>

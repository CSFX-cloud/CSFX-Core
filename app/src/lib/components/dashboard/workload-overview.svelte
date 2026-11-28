<script lang="ts">
    import { untrack, type Component } from "svelte";
    import { ChevronRight, Plus, RefreshCw } from "@lucide/svelte";
    import { auth } from "$lib/auth/store.svelte";
    import { listNodes } from "$lib/api/nodes";
    import { listResourceGroups, listWorkloads, type Workload } from "$lib/api/resource-groups";
    import ServiceIcon from "$lib/components/shell/service-icon.svelte";
    import { badgeClass, statusLabel } from "$lib/utils/tone";
    import { workloadDetails } from "$lib/utils/resource-items";

    const SKELETON_ROWS = 3;
    const NODE_ID_LENGTH = 8;

    type Props = {
        runtime: "vm" | "container";
        title: string;
        description: string;
        emptyTitle: string;
        emptyText: string;
        service: string;
        icon: Component;
    };

    let { runtime, title, description, emptyTitle, emptyText, service, icon: Icon }: Props = $props();

    let workloads = $state<Workload[]>([]);
    let groupNames = $state(new Map<string, string>());
    let nodeNames = $state(new Map<string, string>());
    let loading = $state(true);
    let refreshing = $state(false);
    let error = $state<string | null>(null);

    const visible = $derived(workloads.filter((workload) => (workload.runtime_class === "vm") === (runtime === "vm")));
    const href = (workload: Workload) =>
        workload.resource_group_id ? `/resource-groups/${workload.resource_group_id}/${runtime}/${workload.id}` : null;
    const nodeName = (agentId: string | null) => (agentId ? (nodeNames.get(agentId) ?? agentId.slice(0, NODE_ID_LENGTH)) : "—");

    async function refresh() {
        if (refreshing) return;
        refreshing = true;
        try {
            const [loaded, groups, nodes] = await Promise.all([
                listWorkloads(),
                listResourceGroups().catch(() => []),
                listNodes().catch(() => []),
            ]);
            workloads = loaded;
            groupNames = new Map(groups.map((group) => [group.id, group.name]));
            nodeNames = new Map(nodes.map((node) => [node.id, node.hostname]));
            error = null;
        } catch (e) {
            error = e instanceof Error ? e.message : `Failed to load ${title.toLowerCase()}`;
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
            <h1 class="db-title">{title}</h1>
            <p class="db-sub">{description}</p>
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
    {:else if visible.length === 0}
        <section class="cx-stage empty bk-empty" aria-label={emptyTitle}>
            <div class="cx-stage__canvas"></div>
            <div class="empty__in">
                <span class="glow" aria-hidden="true"><Icon class="cx-i" /></span>
                <h2>{emptyTitle}</h2>
                <p>{emptyText}</p>
                <a class="cx-btn cx-btn--primary cx-btn--sm" href="/resource-groups" style="margin-top: 8px">
                    <Plus class="cx-i" aria-hidden="true" />
                    Open resource groups
                </a>
            </div>
        </section>
    {:else}
        <section class="cx-panel" aria-label={title}>
            <div class="db-scroll">
                <table class="cx-table">
                    <thead>
                        <tr><th>Name</th><th>Status</th><th>Details</th><th>Resource group</th><th>Node</th><th>Created</th><th><span class="db-sr-only">Open</span></th></tr>
                    </thead>
                    <tbody>
                        {#each visible as workload (workload.id)}
                            {@const target = href(workload)}
                            <tr class="nl-row">
                                <td>
                                    <div class="rs-name">
                                        <ServiceIcon name={service} />
                                        {#if target}<a class="rs-link" href={target}>{workload.service_name ?? workload.name}</a>{:else}<span class="rs-text"><b>{workload.service_name ?? workload.name}</b></span>{/if}
                                    </div>
                                </td>
                                <td><span class={badgeClass(workload.status)}>{statusLabel(workload.status)}</span></td>
                                <td class="cx-soft">{workloadDetails(workload)}</td>
                                <td class="cx-soft">
                                    {#if workload.resource_group_id}
                                        <a class="cx-link rs-more" href="/resource-groups/{workload.resource_group_id}">{groupNames.get(workload.resource_group_id) ?? workload.resource_group_id.slice(0, NODE_ID_LENGTH)}</a>
                                    {:else}
                                        &mdash;
                                    {/if}
                                </td>
                                <td class="cx-soft">{nodeName(workload.assigned_agent_id)}</td>
                                <td class="cx-num">{workload.created_at.slice(0, 10)}</td>
                                <td><span class="nl-go"><ChevronRight class="cx-i" aria-hidden="true" /></span></td>
                            </tr>
                        {/each}
                    </tbody>
                </table>
            </div>
        </section>
    {/if}
</div>

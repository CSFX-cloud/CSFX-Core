<script lang="ts">
    import { untrack, type Component } from "svelte";
    import { ChevronRight, Plus, RefreshCw } from "@lucide/svelte";
    import { auth } from "$lib/auth/store.svelte";
    import { listResourceGroups } from "$lib/api/resource-groups";
    import ServiceIcon from "$lib/components/shell/service-icon.svelte";
    import type { OverviewLoader, OverviewRow } from "$lib/utils/global-resources";
    import { badgeClass, statusLabel } from "$lib/utils/tone";

    const SKELETON_ROWS = 3;
    const ID_LENGTH = 8;

    type Props = {
        title: string;
        description: string;
        emptyTitle: string;
        emptyText: string;
        service: string;
        icon: Component;
        load: OverviewLoader;
    };

    let { title, description, emptyTitle, emptyText, service, icon: Icon, load }: Props = $props();

    let rows = $state<OverviewRow[]>([]);
    let groupNames = $state(new Map<string, string>());
    let loading = $state(true);
    let refreshing = $state(false);
    let error = $state<string | null>(null);

    async function refresh() {
        if (refreshing) return;
        refreshing = true;
        try {
            const groups = await listResourceGroups();
            rows = await load(groups);
            groupNames = new Map(groups.map((group) => [group.id, group.name]));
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
    {:else if rows.length === 0}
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
                        <tr><th>Name</th><th>Type</th><th>Status</th><th>Details</th><th>Resource group</th><th>Created</th><th><span class="db-sr-only">Open</span></th></tr>
                    </thead>
                    <tbody>
                        {#each rows as row (row.kind + row.id)}
                            <tr class="nl-row">
                                <td>
                                    <div class="rs-name">
                                        <ServiceIcon name={service} />
                                        {#if row.href}<a class="rs-link" href={row.href}>{row.name}</a>{:else}<span class="rs-text"><b>{row.name}</b></span>{/if}
                                    </div>
                                </td>
                                <td class="cx-soft">{row.kind}</td>
                                <td>{#if row.status}<span class={badgeClass(row.status)}>{statusLabel(row.status)}</span>{:else}&mdash;{/if}</td>
                                <td class="cx-soft">{row.detail}</td>
                                <td class="cx-soft">
                                    {#if row.groupId}
                                        <a class="cx-link rs-more" href="/resource-groups/{row.groupId}">{groupNames.get(row.groupId) ?? row.groupId.slice(0, ID_LENGTH)}</a>
                                    {:else}
                                        &mdash;
                                    {/if}
                                </td>
                                <td class="cx-num">{row.createdAt.slice(0, 10)}</td>
                                <td><span class="nl-go"><ChevronRight class="cx-i" aria-hidden="true" /></span></td>
                            </tr>
                        {/each}
                    </tbody>
                </table>
            </div>
        </section>
    {/if}
</div>

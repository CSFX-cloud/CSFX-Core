<script lang="ts">
    import { FileText } from "@lucide/svelte";
    import type { LogEntry } from "$lib/api/logs";
    import EmptyState from "$lib/components/design-system/empty-state.svelte";
    import TablePager from "$lib/components/design-system/table-pager.svelte";
    import StatusIndicator from "$lib/components/design-system/status-indicator.svelte";
    import { describeAction, levelMeta } from "$lib/utils/logs";

    const SKELETON_ROWS = 6;

    type Props = {
        kind: "user" | "system";
        entries: LogEntry[];
        selectedId: string | null;
        loading: boolean;
        offset: number;
        total: number;
        pageSize: number;
        nodeLabel: (id: string | null) => string;
        actorLabel: (id: string | null) => string;
        onselect: (entry: LogEntry) => void;
        onpage: (offset: number) => void;
        onsize: (size: number) => void;
    };

    let { kind, entries, selectedId, loading, offset, total, pageSize, nodeLabel, actorLabel, onselect, onpage, onsize }: Props = $props();

    const compact = $derived(selectedId !== null);
    const time = (value: string) => value.slice(0, 19).replace("T", " ");
    const target = (entry: LogEntry) => (!entry.target_id || entry.target_id === "-" ? "-" : entry.target_id);
</script>

{#if loading}
    <div class="db-skeleton-list" aria-hidden="true">
        {#each { length: SKELETON_ROWS } as _, index (index)}<span class="db-skeleton db-skeleton--row"></span>{/each}
    </div>
{:else if entries.length === 0}
    <EmptyState icon={FileText} title="No log entries" description="Nothing matches the current filters." />
{:else}
    <div class="cx-table-frame">
        <table class="cx-table cx-data-table cx-data-table--dense" aria-label="Log events">
            <thead>
                {#if kind === "system"}
                    <tr><th>Severity</th>{#if !compact}<th>Category</th>{/if}<th>Service</th>{#if !compact}<th>Node</th>{/if}<th>Message</th><th>Time</th></tr>
                {:else}
                    <tr><th>Time</th><th>User</th><th>Event</th><th>Action</th><th>Resource</th><th>Target</th></tr>
                {/if}
            </thead>
            <tbody>
                {#each entries as entry (entry.id)}
                    {@const meta = levelMeta(entry.level)}
                    <tr aria-selected={selectedId === entry.id}>
                        {#if kind === "system"}
                            <td class="db-cell-fit"><StatusIndicator tone={meta.tone} label={meta.label} /></td>
                            {#if !compact}<td class="cx-soft db-cell-fit">{entry.classification}</td>{/if}
                            <td class="cx-soft db-cell-fit">{entry.service}</td>
                            {#if !compact}<td class="cx-soft db-cell-fit">{nodeLabel(entry.agent_id)}</td>{/if}
                            <td class="db-cell-fill" title={entry.message}>
                                <button class="cx-link" type="button" onclick={() => onselect(entry)}>{entry.message}</button>
                                {#if entry.occurrences > 1}<span class="cx-soft"> x{entry.occurrences}</span>{/if}
                            </td>
                            <td class="cx-num db-cell-fit">{time(entry.last_seen_at)}</td>
                        {:else}
                            <td class="cx-num db-cell-fit">{time(entry.created_at)}</td>
                            <td class="cx-soft db-cell-fit">{actorLabel(entry.actor_user_id)}</td>
                            <td class="db-cell-fill"><button class="cx-link" type="button" onclick={() => onselect(entry)}>{describeAction(entry)}</button></td>
                            <td class="cx-num db-cell-fit">{entry.action ?? entry.message}</td>
                            <td class="cx-soft db-cell-fit">{entry.target_type ?? "-"}</td>
                            <td class="cx-num db-cell-fit">{target(entry)}</td>
                        {/if}
                    </tr>
                {/each}
            </tbody>
        </table>
    </div>
    <TablePager {offset} {total} {pageSize} {onpage} {onsize} />
{/if}

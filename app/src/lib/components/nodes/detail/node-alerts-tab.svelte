<script lang="ts">
    import { BellOff, Check } from "@lucide/svelte";
    import type { AlertEvent } from "$lib/api/events";
    import EmptyState from "$lib/components/design-system/empty-state.svelte";
    import ErrorState from "$lib/components/design-system/error-state.svelte";
    import StatusIndicator from "$lib/components/design-system/status-indicator.svelte";
    import TablePager from "$lib/components/design-system/table-pager.svelte";
    import { alertTitle, alertTone, parseTimestamp } from "$lib/utils/dashboard";
    import { formatUtc } from "$lib/utils/format";

    const DEFAULT_PAGE_SIZE = 25;

    type Props = { alerts: AlertEvent[]; loading: boolean; error: string | null; onresolve: (id: string) => void };

    let { alerts, loading, error, onresolve }: Props = $props();

    let offset = $state(0);
    let pageSize = $state(DEFAULT_PAGE_SIZE);

    const visible = $derived(alerts.slice(offset, offset + pageSize));
    const openCount = $derived(alerts.filter((alert) => alert.status === "open").length);

    const utc = (value: string) => formatUtc(new Date(parseTimestamp(value)).toISOString());
</script>

{#if error}
    <ErrorState title="Could not load alerts" message={error} />
{:else if loading}
    <div class="db-skeleton sv-skeleton" aria-hidden="true"></div>
{:else if alerts.length === 0}
    <EmptyState icon={BellOff} title="No alerts for this node" description="Hardware, heartbeat and resource events reported by this node appear here." />
{:else}
    <section class="cx-section" aria-labelledby="nd-al">
        <div class="cx-section__head"><div><h2 id="nd-al">Alerts</h2><p>{openCount} open of {alerts.length} events reported by this node</p></div></div>
        <div class="cx-table-frame">
            <table class="cx-table cx-data-table">
                <thead><tr><th>Event</th><th>Message</th><th>Status</th><th>Raised (UTC)</th><th>Resolved (UTC)</th><th><span class="db-sr-only">Actions</span></th></tr></thead>
                <tbody>
                    {#each visible as alert (alert.id)}
                        {@const tone = alertTone(alert)}
                        <tr>
                            <td class="db-cell-fit"><StatusIndicator tone={tone === "muted" ? "" : tone} label={alertTitle(alert)} /></td>
                            <td class="cx-soft db-cell-fill" title={alert.message ?? alert.event_type}>{alert.message ?? alert.event_type}</td>
                            <td><StatusIndicator tone={alert.status === "open" ? "warning" : "success"} label={alert.status === "open" ? "Open" : "Resolved"} /></td>
                            <td class="cx-num">{utc(alert.created_at)}</td>
                            <td class="cx-num">{alert.resolved_at ? utc(alert.resolved_at) : "—"}</td>
                            <td>
                                {#if alert.status === "open"}
                                    <button class="cx-btn cx-btn--secondary cx-btn--sm" type="button" onclick={() => onresolve(alert.id)}>
                                        <Check class="cx-i" aria-hidden="true" />Resolve
                                    </button>
                                {/if}
                            </td>
                        </tr>
                    {/each}
                </tbody>
            </table>
        </div>
        {#if alerts.length > DEFAULT_PAGE_SIZE}
            <TablePager {offset} total={alerts.length} {pageSize} noun="alerts" onpage={(next) => (offset = next)} onsize={(size) => ((pageSize = size), (offset = 0))} />
        {/if}
    </section>
{/if}

<script lang="ts">
    import { BellOff, ChevronRight } from "@lucide/svelte";
    import type { AlertEvent } from "$lib/api/events";
    import EmptyState from "$lib/components/dashboard/empty-state.svelte";
    import StatusIndicator from "$lib/components/design-system/status-indicator.svelte";
    import { alertHref, alertTitle, alertTone, parseTimestamp, relativeTime } from "$lib/utils/dashboard";

    const VISIBLE_ALERTS = 3;

    type Props = { events: AlertEvent[]; now: number; loading: boolean; title?: string; subtitle?: string; onviewall?: () => void };

    let { events, now, loading, title = "Recent events", subtitle, onviewall }: Props = $props();

    const recent = $derived(
        [...events].sort((a, b) => parseTimestamp(b.created_at) - parseTimestamp(a.created_at)).slice(0, VISIBLE_ALERTS),
    );
</script>

<section class="cx-section" aria-labelledby="db-alerts-title" aria-busy={loading}>
    <div class="cx-section__head">
        <div>
            <h2 id="db-alerts-title">{title}</h2>
            <p>{loading ? "Loading events" : (subtitle ?? (recent.length ? "Latest cluster events" : "No events yet"))}</p>
        </div>
        {#if onviewall}
            <button class="cx-btn cx-btn--ghost cx-btn--sm" type="button" onclick={onviewall}>View all<ChevronRight class="cx-i cx-chev" aria-hidden="true" /></button>
        {:else}
            <a class="cx-btn cx-btn--ghost cx-btn--sm" href="/notifications">View all<ChevronRight class="cx-i cx-chev" aria-hidden="true" /></a>
        {/if}
    </div>
    {#if loading}
        <div class="db-skeleton-list cx-surface" aria-hidden="true">
            {#each { length: VISIBLE_ALERTS } as _, index (index)}<span class="db-skeleton db-skeleton--row"></span>{/each}
        </div>
    {:else if recent.length === 0}
        <div class="cx-surface"><EmptyState icon={BellOff} label="No events" /></div>
    {:else}
        <div class="cx-table-frame">
            <table class="cx-table cx-data-table">
                <thead><tr><th>Event</th><th>Message</th><th>When</th></tr></thead>
                <tbody>
                    {#each recent as event (event.id)}
                        {@const tone = alertTone(event)}
                        <tr>
                            <td class="db-cell-fit"><a class="cx-link" href={alertHref(event)}><StatusIndicator tone={tone === "muted" ? "" : tone} label={alertTitle(event)} /></a></td>
                            <td class="cx-soft db-cell-fill" title={event.message ?? event.event_type}>{event.message ?? event.event_type}</td>
                            <td class="cx-soft db-cell-fit">{relativeTime(event.created_at, now)}</td>
                        </tr>
                    {/each}
                </tbody>
            </table>
        </div>
    {/if}
</section>

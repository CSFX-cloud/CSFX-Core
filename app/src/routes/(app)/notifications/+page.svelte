<script lang="ts">
    import { onMount } from "svelte";
    import { BellOff, Search, Settings } from "@lucide/svelte";
    import { listEvents, resolveEvent, type AlertEvent } from "$lib/api/events";
    import EmptyState from "$lib/components/design-system/empty-state.svelte";
    import ErrorState from "$lib/components/design-system/error-state.svelte";
    import FilterSelect from "$lib/components/design-system/filter-select.svelte";
    import PageHeader from "$lib/components/design-system/page-header.svelte";
    import StatusIndicator from "$lib/components/design-system/status-indicator.svelte";
    import SummaryStrip, { type SummaryItem } from "$lib/components/design-system/summary-strip.svelte";
    import { notifications } from "$lib/components/shell/notifications.svelte";
    import { alertTitle, parseTimestamp } from "$lib/utils/dashboard";
    import { statusLabel } from "$lib/utils/tone";

    type Inbox = "all" | "open" | "resolved";

    const SKELETON_ROWS = 4;
    const SEVERITY_TONES = { critical: "danger", warning: "warning", info: "" } as const;
    const SEVERITY_OPTIONS = Object.entries(SEVERITY_TONES).map(([value, tone]) => ({ value, label: statusLabel(value), tone }));
    const SOURCE_OPTIONS = [
        { value: "cluster", label: "Cluster and nodes" },
        { value: "resources", label: "Resource usage" },
    ];
    const HOUR_MS = 3_600_000;
    const WHEN_OPTIONS = [
        { value: "1", label: "Last hour" },
        { value: "24", label: "Last 24 hours" },
        { value: "168", label: "Last 7 days" },
        { value: "720", label: "Last 30 days" },
    ];
    const INBOXES: { value: Inbox; label: string }[] = [
        { value: "all", label: "All" },
        { value: "open", label: "Open" },
        { value: "resolved", label: "Resolved" },
    ];

    let events = $state<AlertEvent[]>([]);
    let loading = $state(true);
    let error = $state<string | null>(null);
    let inbox = $state<Inbox>("all");
    let severities = $state<string[]>([]);
    let sources = $state<string[]>([]);
    let eventTypes = $state<string[]>([]);
    let when = $state("");
    let query = $state("");
    let selectedId = $state<string | null>(null);
    let resolving = $state(false);

    const dateFormat = new Intl.DateTimeFormat(undefined, { month: "short", day: "numeric", hour: "2-digit", minute: "2-digit" });

    const sourceOf = (event: AlertEvent) => (event.event_type.startsWith("high_") ? "resources" : "cluster");
    const textOf = (event: AlertEvent) => event.message ?? alertTitle(event);
    const toneOf = (event: AlertEvent) => SEVERITY_TONES[event.severity as keyof typeof SEVERITY_TONES] ?? "";
    const formatDate = (value: string) => dateFormat.format(new Date(value));

    function matches(event: AlertEvent): boolean {
        if (inbox !== "all" && event.status !== inbox) return false;
        if (sources.length && !sources.includes(sourceOf(event))) return false;
        if (severities.length && !severities.includes(event.severity)) return false;
        if (eventTypes.length && !eventTypes.includes(event.event_type)) return false;
        if (when && Date.now() - parseTimestamp(event.created_at) > Number(when) * HOUR_MS) return false;
        const needle = query.trim().toLowerCase();
        return !needle || textOf(event).toLowerCase().includes(needle) || alertTitle(event).toLowerCase().includes(needle);
    }

    const visible = $derived(events.filter(matches));
    const resolvable = $derived(visible.filter((event) => event.status === "open"));
    const selected = $derived(events.find((event) => event.id === selectedId) ?? null);
    const openCount = $derived(events.filter((event) => event.status === "open").length);
    const criticalCount = $derived(events.filter((event) => event.status === "open" && event.severity === "critical").length);
    const summary = $derived<SummaryItem[]>([
        { label: "Open", value: openCount, detail: "need attention" },
        { label: "Critical", value: criticalCount, detail: "open" },
        { label: "Resolved", value: events.length - openCount, detail: "of " + events.length },
    ]);
    const eventOptions = $derived(
        [...new Map(events.map((event) => [event.event_type, alertTitle(event)]))]
            .map(([value, label]) => ({ value, label }))
            .sort((a, b) => a.label.localeCompare(b.label)),
    );

    async function load() {
        try {
            events = await listEvents();
            notifications.set(events.filter((event) => event.status === "open").length);
            selectedId = selectedId ?? events[0]?.id ?? null;
            error = null;
        } catch (e) {
            error = e instanceof Error ? e.message : "failed to load notifications";
        } finally {
            loading = false;
        }
    }

    async function resolveAll(targets: AlertEvent[]) {
        resolving = true;
        try {
            await Promise.all(targets.map((event) => resolveEvent(event.id)));
        } catch (e) {
            error = e instanceof Error ? e.message : "failed to resolve notifications";
        } finally {
            await load();
            resolving = false;
        }
    }

    onMount(load);
</script>

<div class="db-content db-rail-page">
    <PageHeader title="Notifications" description={openCount ? `${openCount} open, ${criticalCount} critical` : "You are all caught up."}>
        {#snippet actions()}
            <a class="cx-btn cx-btn--ghost cx-btn--sm" href="/admin/settings/notifications">
                <Settings class="cx-i" aria-hidden="true" />
                Settings
            </a>
            <button class="cx-btn cx-btn--secondary cx-btn--sm" type="button" disabled={resolving || !resolvable.length} aria-busy={resolving} onclick={() => resolveAll(resolvable)}>
                Resolve all{resolvable.length ? ` (${resolvable.length})` : ""}
            </button>
        {/snippet}
    </PageHeader>

    {#if error}<ErrorState message={error} onretry={load} />{/if}

    {#if loading}
        <div class="db-skeleton-list" aria-hidden="true">
            {#each { length: SKELETON_ROWS } as _, index (index)}<span class="db-skeleton db-skeleton--row"></span>{/each}
        </div>
    {:else if events.length === 0 && !error}
        <EmptyState icon={BellOff} title="No notifications yet." description="Cluster and resource events show up here when something needs attention." />
    {:else if events.length > 0}
        <SummaryStrip items={summary} label="Notification counts" />

        <div class="db-rail-layout">
            <aside class="db-rail" aria-label="Filters">
                <div>
                    <h2>Inbox</h2>
                    <div class="cx-segmented" role="group" aria-label="Inbox">
                        {#each INBOXES as box (box.value)}
                            <button type="button" aria-pressed={inbox === box.value} onclick={() => (inbox = box.value)}>{box.label}</button>
                        {/each}
                    </div>
                </div>
                <FilterSelect block label="Severity" options={SEVERITY_OPTIONS} bind:values={severities} />
                <FilterSelect block label="Source" options={SOURCE_OPTIONS} bind:values={sources} />
                <FilterSelect block label="Event" options={eventOptions} bind:values={eventTypes} />
                <FilterSelect block label="When" options={WHEN_OPTIONS} allLabel="Any time" bind:value={when} />
            </aside>

            <div class="db-rail-body">
                <div class="cx-toolbar">
                    <label class="cx-search-field">
                        <Search class="cx-i" aria-hidden="true" />
                        <input type="search" placeholder="Search notifications" aria-label="Search notifications" bind:value={query} />
                    </label>
                </div>

                <div class="db-rail-split">
                    <div class="cx-table-frame">
                        <table class="cx-table cx-data-table">
                            <thead><tr><th>Severity</th><th>Event</th><th>Message</th><th>Status</th><th>When</th></tr></thead>
                            <tbody>
                                {#each visible as event (event.id)}
                                    <tr aria-selected={event.id === selectedId}>
                                        <td class="db-cell-fit"><StatusIndicator tone={toneOf(event)} label={statusLabel(event.severity)} /></td>
                                        <td class="db-cell-fit"><button class="cx-link" type="button" onclick={() => (selectedId = event.id)}>{alertTitle(event)}</button></td>
                                        <td class="cx-soft db-cell-fill" title={textOf(event)}>{textOf(event)}</td>
                                        <td class="db-cell-fit"><StatusIndicator tone={event.status === "open" ? "warning" : "success"} label={statusLabel(event.status)} /></td>
                                        <td class="cx-soft db-cell-fit">{formatDate(event.created_at)}</td>
                                    </tr>
                                {:else}
                                    <tr><td colspan="5" class="cx-soft">No notifications match these filters.</td></tr>
                                {/each}
                            </tbody>
                        </table>
                    </div>

                    {#if selected}
                        <aside class="cx-surface db-rail-detail" aria-label="Notification details">
                            <div class="cx-section">
                                <div class="cx-section__head">
                                    <div>
                                        <h2>{alertTitle(selected)}</h2>
                                        <p>{textOf(selected)}</p>
                                    </div>
                                    <StatusIndicator tone={toneOf(selected)} label={statusLabel(selected.severity)} />
                                </div>
                                <div class="db-actions">
                                    {#if selected.agent_id}<a class="cx-btn cx-btn--primary cx-btn--sm" href="/nodes/{selected.agent_id}">Open node</a>{/if}
                                    {#if selected.status === "open"}
                                        <button class="cx-btn cx-btn--secondary cx-btn--sm" type="button" disabled={resolving} aria-busy={resolving} onclick={() => resolveAll([selected])}>Resolve</button>
                                    {/if}
                                </div>
                                <dl class="nd-kv">
                                    <div><dt>Type</dt><dd class="mono">{selected.event_type}</dd></div>
                                    <div><dt>Status</dt><dd>{statusLabel(selected.status)}</dd></div>
                                    <div><dt>Affected workloads</dt><dd>{selected.affected_workloads?.length ?? 0}</dd></div>
                                    <div><dt>Raised</dt><dd>{formatDate(selected.created_at)}</dd></div>
                                    {#if selected.resolved_at}<div><dt>Resolved</dt><dd>{formatDate(selected.resolved_at)}</dd></div>{/if}
                                </dl>
                            </div>
                        </aside>
                    {/if}
                </div>
            </div>
        </div>
    {/if}
</div>

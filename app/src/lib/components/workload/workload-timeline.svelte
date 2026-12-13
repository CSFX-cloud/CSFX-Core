<script lang="ts">
    import { listWorkloadEvents, type Workload, type WorkloadEvent } from "$lib/api/resource-groups";
    import StatusIndicator from "$lib/components/design-system/status-indicator.svelte";
    import { formatUtc } from "$lib/utils/format";
    import { isTransientStatus } from "$lib/utils/tone";

    const STALL_AFTER_MS = 30_000;

    let { workload }: { workload: Workload } = $props();

    let events = $state<WorkloadEvent[]>([]);
    let error = $state<string | null>(null);

    const title = $derived(workload.service_name ?? workload.name);
    const version = $derived(`${workload.id}|${workload.status}|${workload.status_reason}`);
    const lastFailure = $derived(events.find((event) => event.status === "failed" && event.reason) ?? null);
    const silentSince = $derived.by(() => {
        const latest = events[0];
        if (!latest || workload.status_reason || !isTransientStatus(workload.status)) return null;
        return Date.now() - Date.parse(latest.created_at) > STALL_AFTER_MS ? latest.created_at : null;
    });

    async function load(id: string) {
        try {
            events = await listWorkloadEvents(id);
            error = null;
        } catch (e) {
            error = e instanceof Error ? e.message : "Failed to load events";
        }
    }

    $effect(() => {
        load(version.split("|")[0]);
    });
</script>

<section class="cx-panel" aria-label="Events of {title}">
    <div class="cx-panel__head">
        <div>
            <h2 class="cx-panel__title">{title}</h2>
            <p class="cx-panel__sub">Status changes, newest first (UTC)</p>
        </div>
    </div>
    {#if error}<p class="cx-hint cx-hint--error">{error}</p>{/if}
    {#if silentSince}
        <p class="cx-hint cx-hint--error">No progress reported by the node since {formatUtc(silentSince)} UTC.</p>
    {/if}
    {#if lastFailure}
        <p class="cx-hint cx-hint--error">Last error ({formatUtc(lastFailure.created_at)} UTC): {lastFailure.reason}</p>
    {/if}
    <div class="db-scroll">
        <table class="cx-table">
            <thead><tr><th>Time</th><th>Status</th><th>Reason</th></tr></thead>
            <tbody>
                {#each events as event, index (index)}
                    <tr>
                        <td class="cx-num">{formatUtc(event.created_at)}</td>
                        <td><StatusIndicator status={event.status} /></td>
                        <td class="cx-soft">{event.reason ?? "—"}</td>
                    </tr>
                {:else}
                    <tr><td class="cx-soft" colspan="3">No events recorded yet.</td></tr>
                {/each}
            </tbody>
        </table>
    </div>
</section>

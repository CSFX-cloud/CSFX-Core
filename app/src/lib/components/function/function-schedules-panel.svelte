<script lang="ts">
    import { Pause, Play, Plus, Trash2 } from "@lucide/svelte";
    import { auth } from "$lib/auth/store.svelte";
    import { createSchedule, deleteSchedule, listSchedules, updateSchedule, type FunctionSchedule } from "$lib/api/functions";
    import StatusIndicator from "$lib/components/design-system/status-indicator.svelte";
    import { formatUtc } from "$lib/utils/format";
    import { emptyRequest } from "$lib/utils/functions";
    import RequestFields from "./request-fields.svelte";

    let { rgId, functionId }: { rgId: string; functionId: string } = $props();

    let schedules = $state<FunctionSchedule[]>([]);
    let expression = $state("");
    let request = $state(emptyRequest());
    let busy = $state(false);
    let error = $state<string | null>(null);

    async function load() {
        try {
            schedules = await listSchedules(rgId, functionId);
        } catch (e) {
            error = e instanceof Error ? e.message : "Failed to load schedules";
        }
    }

    async function change(action: () => Promise<unknown>, failure: string) {
        busy = true;
        error = null;
        try {
            await action();
            await load();
        } catch (e) {
            error = e instanceof Error ? e.message : failure;
        } finally {
            busy = false;
        }
    }

    async function create() {
        await createSchedule(rgId, functionId, { ...request, expression: expression.trim(), enabled: true });
        expression = "";
        request = emptyRequest();
    }

    function toggle({ id, expression, method, path, headers, body, enabled }: FunctionSchedule) {
        return updateSchedule(rgId, functionId, id, { expression, method, path, headers, body, enabled: !enabled });
    }

    function remove(schedule: FunctionSchedule) {
        if (confirm(`Delete the schedule ${schedule.expression}?`)) change(() => deleteSchedule(rgId, functionId, schedule.id), "Failed to delete the schedule");
    }

    $effect(() => {
        if (auth.user) load();
    });
</script>

<section class="cx-section" aria-labelledby="fn-schedules">
    <div class="cx-section__head"><div><h2 id="fn-schedules">Schedules</h2><p>Queues a call at fixed times. Times are in UTC.</p></div></div>
    <form
        class="cx-form"
        onsubmit={(event) => {
            event.preventDefault();
            change(create, "Failed to create the schedule");
        }}
    >
        <div class="cx-form__row">
            <div><label for="fn-cron">Cron expression</label><p>Minute, hour, day, month, weekday. "0 6 * * 1-5" is 06:00 on weekdays.</p></div>
            <div class="cx-form__fields"><input class="cx-control cx-mono" id="fn-cron" placeholder="0 6 * * 1-5" autocomplete="off" required bind:value={expression} /></div>
        </div>
        <RequestFields idPrefix="fn-cron" bind:request />
        <div class="cx-form__foot">
            <button class="cx-btn cx-btn--primary cx-btn--sm" type="submit" disabled={busy || !expression.trim()} aria-busy={busy}>
                <Plus class="cx-i" aria-hidden="true" />
                Add schedule
            </button>
        </div>
    </form>
    {#if error}<p class="cx-hint cx-hint--error" role="alert">{error}</p>{/if}
    <div class="cx-table-frame">
        <table class="cx-table cx-data-table">
            <thead><tr><th>Schedule</th><th>Status</th><th>Request</th><th>Next run (UTC)</th><th>Last run (UTC)</th><th><span class="db-sr-only">Actions</span></th></tr></thead>
            <tbody>
                {#each schedules as schedule (schedule.id)}
                    <tr>
                        <td><code>{schedule.expression}</code></td>
                        <td><StatusIndicator tone={schedule.enabled ? "success" : ""} label={schedule.enabled ? "Active" : "Paused"} /></td>
                        <td><code>{schedule.method} {schedule.path}</code></td>
                        <td class="cx-num">{schedule.next_run_at ? formatUtc(schedule.next_run_at) : "-"}</td>
                        <td class="cx-num">{schedule.last_run_at ? formatUtc(schedule.last_run_at) : "-"}</td>
                        <td>
                            <div class="db-actions">
                                <button class="cx-icon-btn cx-icon-btn--sm" type="button" disabled={busy} aria-label="{schedule.enabled ? 'Pause' : 'Resume'} {schedule.expression}" title={schedule.enabled ? "Pause" : "Resume"} onclick={() => change(() => toggle(schedule), "Failed to change the schedule")}>
                                    {#if schedule.enabled}<Pause class="cx-i" aria-hidden="true" />{:else}<Play class="cx-i" aria-hidden="true" />{/if}
                                </button>
                                <button class="cx-icon-btn cx-icon-btn--sm nd-danger" type="button" disabled={busy} aria-label="Delete {schedule.expression}" title="Delete" onclick={() => remove(schedule)}>
                                    <Trash2 class="cx-i" aria-hidden="true" />
                                </button>
                            </div>
                        </td>
                    </tr>
                {:else}
                    <tr><td colspan="6" class="cx-soft">No schedules yet.</td></tr>
                {/each}
            </tbody>
        </table>
    </div>
</section>

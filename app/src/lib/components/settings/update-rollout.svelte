<script lang="ts">
    import { Pause, Play, Undo2 } from "@lucide/svelte";
    import type { RolloutView } from "$lib/api/system";
    import StatusIndicator from "$lib/components/design-system/status-indicator.svelte";
    import SummaryStrip, { type SummaryItem } from "$lib/components/design-system/summary-strip.svelte";
    import SettingsSection from "$lib/components/settings/settings-section.svelte";
    import { formatAge } from "$lib/utils/format";
    import { HOST_STATE_LABELS, HOST_STATE_TONES, hostState, previousVersion, rolloutWaves } from "$lib/utils/update-rollout";

    const MS_PER_SECOND = 1000;
    const SHORT_ID_LENGTH = 8;
    const STATUS = {
        running: { status: "starting", tone: undefined, label: "Rolling out" },
        halted: { status: undefined, tone: "danger", label: "Halted" },
        complete: { status: undefined, tone: "success", label: "Complete" },
    } as const;

    type Props = {
        rollout: RolloutView;
        nodeNames: Map<string, string>;
        paused: boolean;
        busy: boolean;
        fallbackVersion: string | null;
        onpause: () => void;
        onresume: () => void;
        onrollback: (version: string) => void;
    };

    let { rollout, nodeNames, paused, busy, fallbackVersion, onpause, onresume, onrollback }: Props = $props();

    let confirmingRollback = $state(false);

    const rollbackTarget = $derived(previousVersion(rollout) ?? fallbackVersion);

    const waves = $derived(rolloutWaves(rollout));
    const states = $derived(new Map(rollout.hosts.map((host) => [host.id, hostState(rollout, host)])));
    const updated = $derived([...states.values()].filter((state) => state === "updated").length);
    const failed = $derived([...states.values()].filter((state) => state === "failed").length);
    const current = $derived(STATUS[rollout.status]);
    const summary = $derived<SummaryItem[]>([
        { label: "Nodes updated", value: updated, detail: `of ${rollout.hosts.length}`, usage: rollout.hosts.length ? updated / rollout.hosts.length : null },
        { label: "Wave", value: Math.min(rollout.wave + 1, waves.length), detail: `of ${waves.length}` },
        { label: "Wave started", value: formatAge(new Date(rollout.wave_started * MS_PER_SECOND).toISOString()), detail: "ago" },
        { label: "Failed", value: failed, detail: failed === 1 ? "node" : "nodes" },
    ]);

    const nameOf = (id: string) => nodeNames.get(id) ?? id.slice(0, SHORT_ID_LENGTH);
</script>

<SettingsSection
    id="st-rollout"
    title="Cluster rollout"
    description="Version {rollout.version} rolls out to the worker nodes in waves. A wave has to stay healthy before the next one starts."
    flush
>
    {#snippet actions()}
        <StatusIndicator status={paused ? undefined : current.status} tone={paused ? "warning" : current.tone} label={paused && rollout.status === "running" ? "Paused" : current.label} />
        {#if rollout.status === "running"}
            {#if paused}
                <button class="cx-btn cx-btn--secondary cx-btn--sm" type="button" disabled={busy} onclick={onresume}><Play class="cx-i" aria-hidden="true" />Resume</button>
            {:else}
                <button class="cx-btn cx-btn--secondary cx-btn--sm" type="button" disabled={busy} onclick={onpause}><Pause class="cx-i" aria-hidden="true" />Pause</button>
            {/if}
        {/if}
        {#if rollbackTarget && rollout.status !== "complete" && !confirmingRollback}
            <button class="cx-btn cx-btn--ghost cx-btn--sm nd-danger" type="button" disabled={busy} onclick={() => (confirmingRollback = true)}><Undo2 class="cx-i" aria-hidden="true" />Roll back</button>
        {/if}
    {/snippet}
    {#if rollout.status === "halted" && !confirmingRollback}
        <div class="cx-error" role="alert">
            <div class="cx-error__text">
                <b>Rollout halted in wave {rollout.wave + 1}</b>
                <p>{failed} {failed === 1 ? "node" : "nodes"} did not come back healthy on {rollout.version}. The remaining nodes stay on their current version{rollbackTarget ? `. Roll back to ${rollbackTarget} to undo the updated nodes.` : "."}</p>
            </div>
        </div>
    {/if}
    {#if confirmingRollback && rollbackTarget}
        <div class="cx-error ur-confirm" role="alertdialog" aria-labelledby="ur-confirm-title">
            <div class="cx-error__text">
                <b id="ur-confirm-title">Roll back to {rollbackTarget}?</b>
                <p>{updated} updated {updated === 1 ? "node goes" : "nodes go"} back to {rollbackTarget}, again wave by wave.</p>
            </div>
            <div class="db-actions">
                <button class="cx-btn cx-btn--ghost cx-btn--sm" type="button" onclick={() => (confirmingRollback = false)}>Cancel</button>
                <button class="cx-btn cx-btn--primary cx-btn--sm nd-danger" type="button" disabled={busy} onclick={() => ((confirmingRollback = false), onrollback(rollbackTarget))}>Roll back</button>
            </div>
        </div>
    {/if}
    <SummaryStrip items={summary} label="Rollout progress" />
    <ol class="ur-waves" aria-label="Rollout waves">
        {#each waves as wave (wave.index)}
            <li class="ur-wave" data-state={wave.state}>
                <div class="ur-wave__head">
                    <span class="ur-wave__step" aria-hidden="true">{wave.index + 1}</span>
                    <b>{wave.label}</b>
                    <span class="cx-num">{wave.updated}/{wave.hosts.length}</span>
                </div>
                <span class="ur-bar" role="meter" aria-label="{wave.label} updated" aria-valuemin="0" aria-valuemax={wave.hosts.length} aria-valuenow={wave.updated}>
                    <span style="width: {(wave.updated / wave.hosts.length) * 100}%"></span>
                </span>
                <ul class="ur-hosts">
                    {#each wave.hosts as host (host.id)}
                        {@const state = states.get(host.id) ?? "waiting"}
                        <li title={HOST_STATE_LABELS[state]}>
                            <StatusIndicator status={state === "updating" ? "starting" : undefined} tone={HOST_STATE_TONES[state]} label={nameOf(host.id)} />
                            <span class="cx-num cx-soft">{host.reported_version ?? "—"}</span>
                        </li>
                    {/each}
                </ul>
            </li>
        {/each}
    </ol>
</SettingsSection>

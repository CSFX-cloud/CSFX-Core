<script lang="ts">
    import { Undo2, ArrowUpFromLine, FileText, PackageSearch, Pause, Play } from "@lucide/svelte";
    import { onMount, onDestroy } from "svelte";
    import EmptyState from "$lib/components/design-system/empty-state.svelte";
    import StatusIndicator from "$lib/components/design-system/status-indicator.svelte";
    import SummaryStrip, { type SummaryItem } from "$lib/components/design-system/summary-strip.svelte";
    import type { MenuAction } from "$lib/components/resource-group/menu-action";
    import ReleaseTable from "$lib/components/settings/release-table.svelte";
    import SettingsPage from "$lib/components/settings/settings-page.svelte";
    import SettingsSection from "$lib/components/settings/settings-section.svelte";
    import UpdateRollout from "$lib/components/settings/update-rollout.svelte";
    import { listNodes } from "$lib/api/nodes";
    import ReleaseNotesDrawer from "$lib/components/shell/release-notes-drawer.svelte";
    import Switch from "$lib/components/shell/switch.svelte";
    import {
        getUpdateStatus,
        getReleases,
        getReleaseNotes,
        triggerUpdate,
        pauseUpdate,
        resumeUpdate,
        type UpdateStatus,
        type ReleasesResponse,
        type ReleaseEntry,
        type ReleaseNotes,
    } from "$lib/api/system";
    import type { Tone } from "$lib/utils/dashboard";
    import { statusLabel } from "$lib/utils/tone";

    let status = $state<UpdateStatus | null>(null);
    let releases = $state<ReleasesResponse | null>(null);
    let statusLoading = $state(true);
    let releasesLoading = $state(true);
    let error = $state<string | null>(null);
    let actionLoading = $state(false);
    let includePre = $state(false);
    let notesRelease = $state<ReleaseEntry | null>(null);
    let notes = $state<ReleaseNotes | null>(null);
    let notesLoading = $state(false);
    let pollInterval: ReturnType<typeof setInterval> | null = null;
    let nodeNames = $state(new Map<string, string>());
    let namesRequested = false;

    async function loadNodeNames() {
        namesRequested = true;
        try {
            nodeNames = new Map((await listNodes()).map((node) => [node.id, node.name]));
        } catch (e) {
            error = e instanceof Error ? e.message : "failed to load node names";
        }
    }

    $effect(() => {
        if (status?.rollout && !namesRequested) loadNodeNames();
    });

    async function fetchStatus() {
        try {
            status = await getUpdateStatus();
            error = null;
        } catch (e) {
            error = e instanceof Error ? e.message : "failed to fetch update status";
        } finally {
            statusLoading = false;
        }
    }

    async function fetchReleases() {
        releasesLoading = true;
        try {
            releases = await getReleases(includePre);
        } catch (e) {
            error = e instanceof Error ? e.message : "failed to fetch releases";
        } finally {
            releasesLoading = false;
        }
    }

    onMount(() => {
        fetchStatus();
        fetchReleases();
        pollInterval = setInterval(fetchStatus, 5000);
    });

    onDestroy(() => {
        if (pollInterval) clearInterval(pollInterval);
    });

    async function handleTrigger(version: string) {
        actionLoading = true;
        try {
            await triggerUpdate(version);
            await fetchStatus();
        } catch (e) {
            error = e instanceof Error ? e.message : "trigger update failed";
        } finally {
            actionLoading = false;
        }
    }

    async function openNotes(release: ReleaseEntry) {
        notesRelease = release;
        notes = null;
        notesLoading = true;
        try {
            notes = await getReleaseNotes(release.version);
        } catch {
            notes = null;
        } finally {
            notesLoading = false;
        }
    }

    async function handlePause() {
        actionLoading = true;
        try {
            await pauseUpdate();
            await fetchStatus();
        } catch (e) {
            error = e instanceof Error ? e.message : "pause failed";
        } finally {
            actionLoading = false;
        }
    }

    async function handleResume() {
        actionLoading = true;
        try {
            await resumeUpdate();
            await fetchStatus();
        } catch (e) {
            error = e instanceof Error ? e.message : "resume failed";
        } finally {
            actionLoading = false;
        }
    }

    function buildStatusLabel(value: string | null): string {
        return value ? statusLabel(value) : "Idle";
    }

    function releaseState(release: ReleaseEntry): { tone: Tone | ""; label: string } {
        if (release.is_current) return { tone: "success", label: "Installed" };
        return release.is_newer ? { tone: "warning", label: "Update available" } : { tone: "", label: "Older" };
    }

    function releaseActions(release: ReleaseEntry): MenuAction[] {
        const notesAction: MenuAction = { label: "Patch notes", icon: FileText, onselect: () => openNotes(release) };
        if (release.is_current) return [notesAction];
        const move: MenuAction = release.is_newer
            ? { label: `Update to ${release.version}`, icon: ArrowUpFromLine, onselect: () => handleTrigger(release.version), disabled: actionLoading }
            : { label: `Downgrade to ${release.version}`, icon: Undo2, onselect: () => handleTrigger(release.version), disabled: actionLoading, danger: true };
        return [notesAction, move];
    }

    const summary = $derived<SummaryItem[]>(
        status
            ? [
                  { label: "Installed", value: status.current_version, detail: "", mono: true },
                  status.desired_version && status.desired_version !== status.current_version
                      ? { label: "Target", value: status.desired_version, detail: "scheduled", mono: true }
                      : { label: "Target", value: "Up to date", detail: "" },
                  { label: "Build", value: buildStatusLabel(status.build_status), detail: "" },
                  { label: "Last result", value: buildStatusLabel(status.last_result), detail: "" },
                  { label: "Updates", value: status.paused ? "Paused" : "Active", detail: status.paused ? "no automatic upgrades" : "checked automatically" },
              ]
            : [],
    );
</script>

<SettingsPage title="Update" description="The installed version and the releases you can move to." {error}>
    <SettingsSection id="st-version" title="System version" description="Current installation and update state." flush>
        {#snippet actions()}
            {#if status?.paused}
                <button class="cx-btn cx-btn--primary cx-btn--sm" type="button" disabled={actionLoading} onclick={handleResume}><Play class="cx-i" aria-hidden="true" />Resume updates</button>
            {:else if status}
                <button class="cx-btn cx-btn--secondary cx-btn--sm" type="button" disabled={actionLoading} onclick={handlePause}><Pause class="cx-i" aria-hidden="true" />Pause updates</button>
            {/if}
        {/snippet}
        {#if statusLoading}
            <div class="db-skeleton db-skeleton--row" aria-hidden="true"></div>
        {:else if status}
            <SummaryStrip items={summary} label="System version" />
        {/if}
    </SettingsSection>

    {#if status?.rollout}
        <UpdateRollout
            rollout={status.rollout}
            {nodeNames}
            paused={status.paused}
            busy={actionLoading}
            fallbackVersion={status.current_version === status.rollout.version ? null : status.current_version}
            onpause={handlePause}
            onresume={handleResume}
            onrollback={handleTrigger}
        />
    {/if}

    <SettingsSection id="st-releases" title="Available releases" description="Select a version to update or downgrade." flush>
        {#snippet actions()}
            <label class="cx-check" for="include-pre">
                <Switch
                    checked={includePre}
                    label="Include pre-releases"
                    onchange={(value) => {
                        includePre = value;
                        fetchReleases();
                    }}
                />
                Pre-releases
            </label>
        {/snippet}
        {#if releasesLoading}
            <div class="db-skeleton-list" aria-hidden="true">
                {#each { length: 3 } as _, index (index)}<span class="db-skeleton db-skeleton--row"></span>{/each}
            </div>
        {:else if releases && releases.releases.length > 0}
            <ReleaseTable releases={releases.releases} actions={releaseActions}>
                {#snippet state(release)}
                    {@const current = releaseState(release)}
                    <StatusIndicator tone={current.tone} label={current.label} />
                {/snippet}
                {#snippet primary(release)}
                    {#if release.is_newer}
                        <button class="cx-btn cx-btn--ghost cx-btn--sm ur-update" type="button" disabled={actionLoading} onclick={() => handleTrigger(release.version)}>
                            <ArrowUpFromLine class="cx-i" aria-hidden="true" />Update
                        </button>
                    {/if}
                {/snippet}
            </ReleaseTable>
        {:else}
            <EmptyState icon={PackageSearch} title="No releases found" description="No releases are published for this channel yet." />
        {/if}
    </SettingsSection>
</SettingsPage>

{#if notesRelease}
    <ReleaseNotesDrawer
        open
        version={notesRelease.version}
        prerelease={notesRelease.prerelease}
        htmlUrl={notesRelease.html_url}
        {notes}
        loading={notesLoading}
        onclose={() => (notesRelease = null)}
    />
{/if}

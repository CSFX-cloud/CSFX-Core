<script lang="ts">
    import { onDestroy, onMount } from "svelte";
    import { Archive, HardDrive, ListTree, PlugZap, Plus, RotateCcw, Trash2 } from "@lucide/svelte";
    import ActionMenu from "$lib/components/resource-group/action-menu.svelte";
    import type { MenuAction } from "$lib/components/resource-group/menu-action";
    import EmptyState from "$lib/components/design-system/empty-state.svelte";
    import StatusIndicator from "$lib/components/design-system/status-indicator.svelte";
    import SettingsSection from "$lib/components/settings/settings-section.svelte";
    import { statusLabel } from "$lib/utils/tone";
    import {
        deleteExportTarget,
        listExports,
        listExportTargets,
        testExportTarget,
        type ExportRecord,
        type ExportTarget,
    } from "$lib/api/exports";
    import { formatBytes, pluralize } from "$lib/utils/format";
    import { backupKindLabel, exportTone, RESTORABLE_SCOPES, scopeLabel } from "$lib/utils/exports";
    import ExportDialog from "$lib/components/settings/export-dialog.svelte";
    import ExportTargetDialog from "$lib/components/settings/export-target-dialog.svelte";
    import RestoreDialog from "$lib/components/settings/restore-dialog.svelte";
    import SettingsPage from "$lib/components/settings/settings-page.svelte";

    const POLL_INTERVAL_MS = 2000;

    let targets = $state<ExportTarget[]>([]);
    let exports = $state<ExportRecord[]>([]);
    let loading = $state(true);
    let error = $state<string | null>(null);
    let notice = $state<string | null>(null);
    let pendingDelete = $state<string | null>(null);
    let testing = $state<string | null>(null);
    let expanded = $state<string | null>(null);
    let timer: ReturnType<typeof setTimeout> | null = null;

    let targetDialog = $state<ExportTargetDialog | null>(null);
    let exportDialog = $state<ExportDialog | null>(null);
    let restoreDialog = $state<RestoreDialog | null>(null);

    const hasRunning = $derived(exports.some((record) => record.status === "running"));

    function targetActions(name: string): MenuAction[] {
        return [
            { label: "Test connection", icon: PlugZap, onselect: () => test(name), disabled: testing === name },
            { label: "Remove", icon: Trash2, danger: true, onselect: () => (pendingDelete = name) },
        ];
    }

    function exportActions(record: ExportRecord): MenuAction[] {
        const restorable = record.status === "completed" && RESTORABLE_SCOPES.includes(record.scope_kind);
        return [
            ...(record.manifest ? [{ label: expanded === record.id ? "Hide details" : "Show details", icon: ListTree, onselect: () => (expanded = expanded === record.id ? null : record.id) }] : []),
            ...(restorable ? [{ label: "Restore", icon: RotateCcw, onselect: () => restoreDialog?.open(record) }] : []),
        ];
    }

    function message(e: unknown, fallback: string): string {
        return e instanceof Error ? e.message : fallback;
    }

    async function loadTargets() {
        try {
            targets = await listExportTargets();
            error = null;
        } catch (e) {
            error = message(e, "Failed to load export targets");
        }
    }

    async function loadExports() {
        try {
            exports = await listExports();
            error = null;
        } catch (e) {
            error = message(e, "Failed to load exports");
        }
    }

    function schedule() {
        if (timer) clearTimeout(timer);
        if (!hasRunning) return;
        timer = setTimeout(async () => {
            await loadExports();
            schedule();
        }, POLL_INTERVAL_MS);
    }

    async function reloadExports() {
        await loadExports();
        schedule();
    }

    async function removeTarget(name: string) {
        try {
            await deleteExportTarget(name);
            pendingDelete = null;
            await loadTargets();
        } catch (e) {
            pendingDelete = null;
            error = message(e, "Failed to remove export target");
        }
    }

    async function test(name: string) {
        testing = name;
        notice = null;
        try {
            await testExportTarget(name);
            error = null;
            notice = `Target ${name} works`;
        } catch (e) {
            error = message(e, "Target test failed");
        } finally {
            testing = null;
        }
    }

    function formatDate(value: string | null): string {
        return value ? new Date(value).toLocaleString() : "-";
    }

    function totalBytes(record: ExportRecord): number {
        return record.manifest?.artifacts.reduce((sum, artifact) => sum + (artifact.base_export ? 0 : artifact.bytes), 0) ?? 0;
    }

    onMount(async () => {
        await Promise.all([loadTargets(), loadExports()]);
        loading = false;
        schedule();
    });

    onDestroy(() => {
        if (timer) clearTimeout(timer);
    });

    $effect(() => {
        if (hasRunning) schedule();
    });
</script>

<ExportTargetDialog bind:this={targetDialog} onSaved={loadTargets} />
<ExportDialog bind:this={exportDialog} {targets} onCreated={reloadExports} onaddtarget={() => targetDialog?.open()} />
<RestoreDialog bind:this={restoreDialog} {targets} />

<SettingsPage title="Backups" description="Export the platform configuration and tenant data to a local path or S3 compatible storage, and restore from it." {error}>
    {#snippet actions()}
        <button class="cx-btn cx-btn--secondary cx-btn--sm" type="button" onclick={() => targetDialog?.open()}>
            <Plus class="cx-i" aria-hidden="true" />
            Add target
        </button>
        <button class="cx-btn cx-btn--primary cx-btn--sm" type="button" onclick={() => exportDialog?.open(null)}>
            <Plus class="cx-i" aria-hidden="true" />
            New export
        </button>
    {/snippet}

    {#if notice}<StatusIndicator tone="success" label={notice} />{/if}

    {#if loading}
        <div class="db-skeleton-list" aria-hidden="true">
            {#each { length: 3 } as _, index (index)}<span class="db-skeleton db-skeleton--row"></span>{/each}
        </div>
    {:else}
        <SettingsSection id="bk-targets" title="Targets" description="Exports are written by the API gateway to a target. Encrypted targets protect exports before they leave the gateway." flush>
            {#if targets.length === 0}
                <EmptyState icon={HardDrive} title="No target yet" description="Add a local path or an S3 compatible bucket to start exporting.">
                    <button class="cx-btn cx-btn--primary cx-btn--sm" type="button" onclick={() => targetDialog?.open()}><Plus class="cx-i" aria-hidden="true" />Add target</button>
                </EmptyState>
            {:else}
                <div class="cx-table-frame">
                    <table class="cx-table cx-data-table">
                        <thead><tr><th>Target</th><th>Type</th><th>Encryption</th><th><span class="db-sr-only">Actions</span></th></tr></thead>
                        <tbody>
                            {#each targets as target (target.name)}
                                <tr>
                                    <td>
                                        <span class="rs-text">
                                            <b>{target.name}{#if target.default}<span class="cx-soft"> &middot; default</span>{/if}</b>
                                            <span style="overflow-wrap: anywhere">{target.location}</span>
                                        </span>
                                    </td>
                                    <td class="cx-soft">{target.kind === "s3" ? "S3" : "Path"}</td>
                                    <td><StatusIndicator tone={target.encrypted ? "success" : ""} label={target.encrypted ? "Encrypted" : "Plain"} /></td>
                                    <td>
                                        <div class="db-actions st-row-actions">
                                            {#if pendingDelete === target.name}
                                                <button class="cx-btn cx-btn--primary cx-btn--sm nd-danger" type="button" onclick={() => removeTarget(target.name)}>Remove target</button>
                                                <button class="cx-btn cx-btn--ghost cx-btn--sm" type="button" onclick={() => (pendingDelete = null)}>Cancel</button>
                                            {:else}
                                                {#if testing === target.name}<StatusIndicator status="pending" label="Testing" />{/if}
                                                <ActionMenu label="Actions for {target.name}" actions={targetActions(target.name)} />
                                            {/if}
                                        </div>
                                    </td>
                                </tr>
                            {/each}
                        </tbody>
                    </table>
                </div>
            {/if}
        </SettingsSection>

        <SettingsSection id="bk-exports" title="Exports" description="Removing a target does not delete exports that were already written to it." flush>
            {#if exports.length === 0}
                <EmptyState icon={Archive} title="No exports yet" description="Start an export to back up the configuration or tenant data." />
            {:else}
                <div class="cx-table-frame">
                    <table class="cx-table cx-data-table">
                        <thead><tr><th>Export</th><th>Status</th><th>Created</th><th>Size</th><th><span class="db-sr-only">Actions</span></th></tr></thead>
                        <tbody>
                            {#each exports as record (record.id)}
                                <tr>
                                    <td>
                                        <span class="rs-text">
                                            <b>{scopeLabel(record.scope_kind)}<span class="cx-soft"> &middot; {backupKindLabel(record.kind)}</span>{#if record.manifest?.encryption}<span class="cx-soft"> &middot; encrypted</span>{/if}</b>
                                            <span class="cx-num">{record.id.slice(0, 8)}</span>
                                        </span>
                                    </td>
                                    <td><StatusIndicator tone={exportTone(record.status)} label={statusLabel(record.status)} title={record.error ?? undefined} /></td>
                                    <td class="cx-num">{formatDate(record.created_at)}</td>
                                    <td class="cx-soft">{record.manifest ? `${formatBytes(totalBytes(record))} · ${pluralize(record.manifest.artifacts.length, "artifact")}` : "—"}</td>
                                    <td>
                                        <div class="db-actions st-row-actions">
                                            {#if exportActions(record).length}<ActionMenu label="Actions for export {record.id.slice(0, 8)}" actions={exportActions(record)} />{/if}
                                        </div>
                                    </td>
                                </tr>
                                {#if record.error}
                                    <tr><td colspan="5"><p class="cx-hint cx-hint--error">{record.error}</p></td></tr>
                                {/if}
                                {#if expanded === record.id && record.manifest}
                                    <tr>
                                        <td colspan="5">
                                            <div class="st-note" style="display: grid; gap: 4px">
                                                <span>CSFX {record.manifest.csfx_version} &middot; {record.manifest.consistency} consistency{#if record.manifest.parent_export_id} &middot; base {record.manifest.parent_export_id.slice(0, 8)}{/if}</span>
                                                {#each record.manifest.artifacts as artifact (artifact.name)}
                                                    <span class="cx-mono" style="overflow-wrap: anywhere">{artifact.name} &middot; {formatBytes(artifact.bytes)}{#if artifact.base_export} &middot; unchanged, stored in {artifact.base_export.slice(0, 8)}{/if}</span>
                                                {/each}
                                            </div>
                                        </td>
                                    </tr>
                                {/if}
                            {/each}
                        </tbody>
                    </table>
                </div>
            {/if}
        </SettingsSection>
    {/if}
</SettingsPage>

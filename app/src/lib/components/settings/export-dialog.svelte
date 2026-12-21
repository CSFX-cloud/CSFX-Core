<script lang="ts">
    import { createExport, listScopeResources, type BackupKind, type ExportTarget, type ScopeKind, type ScopeResource } from "$lib/api/exports";
    import { Select } from "$lib/components/ui/select";
    import FormDrawer from "$lib/components/design-system/form-drawer.svelte";
    import { BACKUP_KINDS, SCOPES } from "$lib/utils/exports";

    type Preset = { kind: ScopeKind; id: string; name: string };

    let { targets, onCreated, onaddtarget }: { targets: ExportTarget[]; onCreated: () => Promise<void>; onaddtarget?: () => void } = $props();

    let dialog = $state<FormDrawer | null>(null);
    let kind = $state<ScopeKind>("config");
    let backupKind = $state<BackupKind>("full");
    let preset = $state<Preset | null>(null);
    let resources = $state<ScopeResource[]>([]);
    let resourceId = $state("");
    let targetName = $state("");
    let loadingResources = $state(false);
    let saving = $state(false);
    let error = $state<string | null>(null);

    const scope = $derived(SCOPES.find((item) => item.kind === kind) ?? SCOPES[0]);
    const ready = $derived(targets.length > 0 && (!scope.needsResource || resourceId !== ""));

    const backupDescription = $derived(BACKUP_KINDS.find((item) => item.kind === backupKind)?.description ?? "");

    export function open(next: Preset | null = null) {
        preset = next;
        kind = next?.kind ?? "config";
        backupKind = "full";
        resources = [];
        resourceId = next?.id ?? "";
        targetName = targets.find((target) => target.default)?.name ?? targets[0]?.name ?? "";
        error = null;
        dialog?.open();
    }

    async function selectKind(next: ScopeKind) {
        kind = next;
        resourceId = "";
        resources = [];
        if (!SCOPES.find((item) => item.kind === next)?.needsResource) return;
        loadingResources = true;
        try {
            resources = await listScopeResources(next);
            error = null;
        } catch (e) {
            error = e instanceof Error ? e.message : "Failed to load resources";
        } finally {
            loadingResources = false;
        }
    }

    async function submit() {
        if (!ready) return;
        saving = true;
        error = null;
        try {
            await createExport({ kind, id: scope.needsResource ? resourceId : null }, backupKind, targetName === "" ? null : targetName);
            dialog?.close();
            await onCreated();
        } catch (e) {
            error = e instanceof Error ? e.message : "Failed to start export";
        } finally {
            saving = false;
        }
    }
</script>

<FormDrawer bind:this={dialog} title={preset ? `Back up ${preset.name}` : "New export"} subtitle={preset ? scope.description : "Choose what to export and where to write it"} wide onclose={() => (error = null)}>
    {#snippet footer()}
        <button class="cx-btn cx-btn--ghost cx-btn--sm" type="button" onclick={() => dialog?.close()}>Cancel</button>
        <button class="cx-btn cx-btn--primary cx-btn--sm" type="submit" form="export-form" disabled={saving || !ready} aria-busy={saving}>
            {saving ? "Starting" : "Start export"}
        </button>
    {/snippet}

    <form
        id="export-form"
        class="md__fields"
        onsubmit={(event) => {
            event.preventDefault();
            submit();
        }}
    >
        {#if targets.length === 0}
            <div class="st-note st-split">
                <span>Exports need a target to be written to.</span>
                {#if onaddtarget}
                    <button class="cx-btn cx-btn--secondary cx-btn--sm" type="button" onclick={() => (dialog?.close(), onaddtarget())}>Add target</button>
                {:else}
                    <a class="cx-btn cx-btn--secondary cx-btn--sm" href="/admin/settings/backups">Add target</a>
                {/if}
            </div>
        {/if}
        {#if !preset}
        <div class="cx-field">
            <label class="cx-label" for="export-scope">Scope</label>
            <Select id="export-scope" value={kind} options={SCOPES.map((item) => ({ value: item.kind, label: item.label }))} onchange={selectKind} />
            <p class="cx-hint">{scope.description}</p>
        </div>
        {/if}
        {#if scope.needsResource && !preset}
            <div class="cx-field">
                <label class="cx-label" for="export-resource">{scope.label}</label>
                <Select id="export-resource" bind:value={resourceId} options={resources.map((resource) => ({ value: resource.id, label: resource.name }))} placeholder={loadingResources ? "Loading" : "Select"} disabled={loadingResources} />
            </div>
        {/if}
        <div class="cx-field">
            <label class="cx-label" for="export-kind">Backup type</label>
            <Select id="export-kind" bind:value={backupKind} options={BACKUP_KINDS.map((item) => ({ value: item.kind, label: item.label }))} />
            <p class="cx-hint">{backupDescription}</p>
        </div>
        <div class="cx-field">
            <label class="cx-label" for="export-target">Target</label>
            <Select id="export-target" bind:value={targetName} options={targets.map((target) => ({ value: target.name, label: `${target.name}${target.default ? " (default)" : ""}${target.encrypted ? ", encrypted" : ""}` }))} disabled={targets.length === 0} />
        </div>
        {#if error}<p class="cx-hint cx-hint--error">{error}</p>{/if}
    </form>
</FormDrawer>

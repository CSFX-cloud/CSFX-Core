<script lang="ts">
    import { deleteDatabase, type ManagedDatabase } from "$lib/api/databases";
    import ModalDialog from "$lib/components/resource-group/modal-dialog.svelte";

    let { groupId, database, ondeleted }: { groupId: string; database: ManagedDatabase; ondeleted: () => Promise<unknown> } = $props();

    let dialog = $state<ModalDialog | null>(null);
    let typed = $state("");
    let keep = $state(true);
    let days = $state(30);
    let busy = $state(false);
    let error = $state<string | null>(null);

    const canKeep = $derived(database.backup_retention_days > 0 && !database.retirement && database.status !== "provisioning");

    export function open() {
        typed = "";
        error = null;
        dialog?.open();
    }

    async function remove() {
        busy = true;
        error = null;
        try {
            await deleteDatabase(groupId, database.id, canKeep && keep ? days : undefined);
            dialog?.close();
            await ondeleted();
        } catch (e) {
            error = e instanceof Error ? e.message : "Failed to delete the database";
        } finally {
            busy = false;
        }
    }
</script>

<ModalDialog bind:this={dialog} title="Delete {database.name}">
    <form
        class="md__fields"
        onsubmit={(event) => {
            event.preventDefault();
            remove();
        }}
    >
        {#if canKeep}
            <label class="cx-check"><input type="checkbox" bind:checked={keep} />Take a final backup and keep the backups</label>
        {/if}
        {#if canKeep && keep}
            <div class="cx-field">
                <label class="cx-label" for="delete-days">Keep them for (days)</label>
                <input class="cx-input" id="delete-days" type="number" min="1" max="365" bind:value={days} />
                <p class="cx-hint">The nodes and disks are removed after the backup. You can restore until then.</p>
            </div>
        {:else}
            <p class="cx-hint cx-hint--error">All data and all backups are deleted for good.</p>
        {/if}
        <div class="cx-field">
            <label class="cx-label" for="delete-name">Type {database.name} to confirm</label>
            <input class="cx-input" id="delete-name" autocomplete="off" bind:value={typed} />
        </div>
        {#if error}<p class="cx-hint cx-hint--error">{error}</p>{/if}
        <div class="md__foot">
            <button class="cx-btn cx-btn--ghost cx-btn--sm" type="button" onclick={() => dialog?.close()}>Cancel</button>
            <button class="cx-btn cx-btn--primary cx-btn--sm nd-danger" type="submit" disabled={busy || typed !== database.name} aria-busy={busy}>{busy ? "Deleting" : "Delete database"}</button>
        </div>
    </form>
</ModalDialog>

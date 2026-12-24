<script lang="ts">
    import { Archive } from "@lucide/svelte";
    import { goto } from "$app/navigation";
    import { createDatabase, startDatabaseBackup, type DatabaseStatus, type ManagedDatabase } from "$lib/api/databases";
    import EmptyState from "$lib/components/design-system/empty-state.svelte";
    import ModalDialog from "$lib/components/resource-group/modal-dialog.svelte";
    import StatusIndicator from "$lib/components/design-system/status-indicator.svelte";
    import { restoreWindowStart, toLocalInput } from "$lib/utils/databases";
    import { formatBytes, formatUtc } from "$lib/utils/format";

    type Props = { groupId: string; database: ManagedDatabase; status: DatabaseStatus | null; onchanged: () => Promise<unknown> };

    let { groupId, database, status, onchanged }: Props = $props();

    let dialog = $state<ModalDialog | null>(null);
    let name = $state("");
    let target = $state("");
    let busy = $state(false);
    let error = $state<string | null>(null);

    const backups = $derived(status?.backups ?? null);
    const items = $derived([...(backups?.items ?? [])].sort((a, b) => b.finished_at.localeCompare(a.finished_at)));
    const windowStart = $derived(restoreWindowStart(status));
    const restorable = $derived(database.status === "archived" || windowStart !== null);

    async function backUp() {
        busy = true;
        error = null;
        try {
            await startDatabaseBackup(groupId, database.id);
            await onchanged();
        } catch (e) {
            error = e instanceof Error ? e.message : "Failed to start the backup";
        } finally {
            busy = false;
        }
    }

    function openRestore() {
        name = `${database.name}-restored`.slice(0, 30);
        target = toLocalInput(database.retirement ? new Date(`${database.retirement.requested_at}Z`) : new Date());
        error = null;
        dialog?.open();
    }

    async function restore() {
        busy = true;
        error = null;
        const { tier, replicas, cpu_millicores, memory_bytes, disk_gb, synchronous, pooler, backup_retention_days } = database;
        try {
            const created = await createDatabase(groupId, {
                name: name.trim(),
                tier,
                replicas,
                cpu_millicores,
                memory_bytes,
                disk_gb,
                synchronous,
                pooler,
                backup_retention_days,
                restore: { source_id: database.id, target_time: new Date(target).toISOString() },
            });
            dialog?.close();
            await goto(`/resource-groups/${groupId}/databases/${created.id}`);
        } catch (e) {
            error = e instanceof Error ? e.message : "Failed to restore the database";
        } finally {
            busy = false;
        }
    }
</script>

{#if database.backup_retention_days === 0}
    <EmptyState icon={Archive} title="Backups are off." description="This database was created without backups. Create a new one to turn them on." />
{:else}
    <section class="cx-section" aria-labelledby="database-backups">
        <div class="cx-section__head">
            <div>
                <h2 id="database-backups">Backups</h2>
                <p>
                    Daily, encrypted and kept for {database.backup_retention_days} days.
                    {#if windowStart}You can restore any moment since {formatUtc(windowStart)}.{/if}
                </p>
            </div>
            <div>
                <button class="cx-btn cx-btn--secondary cx-btn--sm" type="button" disabled={!restorable} onclick={openRestore}>Restore to a point in time</button>
                <button class="cx-btn cx-btn--primary cx-btn--sm" type="button" disabled={busy || !backups || backups.running} onclick={backUp}>
                    {backups?.running ? "Backup is running" : "Back up now"}
                </button>
            </div>
        </div>
        {#if error}<p class="cx-hint cx-hint--error">{error}</p>{/if}
        {#if backups?.error}<p class="cx-hint cx-hint--error">The last backup failed: {backups.error}</p>{/if}
        {#if status?.database?.archive_failing}<p class="cx-hint cx-hint--error">Changes since the last backup are not being archived right now, so they cannot be restored yet.</p>{/if}
        {#if items.length === 0}
            <p class="cx-hint">{database.status === "archived" ? "The database is gone, its backups are still there." : "The first backup starts on its own shortly after the database is ready."}</p>
        {:else}
            <div class="db-scroll">
                <table class="cx-table cx-data-table">
                    <thead><tr><th>Finished</th><th>Type</th><th>State</th><th>Database size</th><th>Stored</th></tr></thead>
                    <tbody>
                        {#each items as backup (backup.label)}
                            <tr>
                                <td>{formatUtc(backup.finished_at)}</td>
                                <td>{backup.type === "full" ? "Full" : "Changes since the last full backup"}</td>
                                <td><StatusIndicator tone={backup.failed ? "danger" : "success"} label={backup.failed ? "Failed" : "Complete"} /></td>
                                <td>{formatBytes(backup.database_bytes)}</td>
                                <td>{formatBytes(backup.stored_bytes)}</td>
                            </tr>
                        {/each}
                    </tbody>
                </table>
            </div>
        {/if}
    </section>
{/if}

<ModalDialog bind:this={dialog} title="Restore to a point in time">
    <form
        class="md__fields"
        onsubmit={(event) => {
            event.preventDefault();
            restore();
        }}
    >
        <p class="cx-hint">This creates a new database with the same size. {database.name} is not changed.</p>
        <div class="cx-field">
            <label class="cx-label" for="restore-time">Point in time (your local time)</label>
            <input class="cx-input" id="restore-time" type="datetime-local" step="1" bind:value={target} />
        </div>
        <div class="cx-field">
            <label class="cx-label" for="restore-name">Name of the new database</label>
            <input class="cx-input" id="restore-name" autocomplete="off" maxlength="30" bind:value={name} />
        </div>
        {#if error}<p class="cx-hint cx-hint--error">{error}</p>{/if}
        <div class="md__foot">
            <button class="cx-btn cx-btn--ghost cx-btn--sm" type="button" onclick={() => dialog?.close()}>Cancel</button>
            <button class="cx-btn cx-btn--primary cx-btn--sm" type="submit" disabled={busy || !name.trim() || !target} aria-busy={busy}>{busy ? "Creating" : "Restore"}</button>
        </div>
    </form>
</ModalDialog>

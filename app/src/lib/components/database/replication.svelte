<script lang="ts">
    import { switchOverDatabase, type DatabaseStatus, type ManagedDatabase } from "$lib/api/databases";
    import StatusIndicator from "$lib/components/design-system/status-indicator.svelte";
    import ModalDialog from "$lib/components/resource-group/modal-dialog.svelte";
    import { formatBytes } from "$lib/utils/format";

    type Props = { groupId: string; database: ManagedDatabase; status: DatabaseStatus; onchanged: () => Promise<unknown> };

    let { groupId, database, status, onchanged }: Props = $props();

    let candidate = $state<string | null>(null);
    let dialog = $state<ModalDialog | null>(null);
    let busy = $state(false);
    let error = $state<string | null>(null);

    async function confirm() {
        if (!candidate) return;
        busy = true;
        error = null;
        try {
            await switchOverDatabase(groupId, database.id, candidate);
            dialog?.close();
            await onchanged();
        } catch (e) {
            error = e instanceof Error ? e.message : "Failed to change the leader";
        } finally {
            busy = false;
        }
    }
</script>

<section class="cx-section" aria-labelledby="database-members">
    <div class="cx-section__head">
        <div>
            <h2 id="database-members">Members</h2>
            <p>
                {#if database.tier === "single"}
                    One node without automatic failover.
                {:else if status.synchronous}
                    Synchronous: a write is confirmed after a replica has it, so a failover loses no confirmed data.
                {:else}
                    Asynchronous: a failover can lose the writes of the last moments.
                {/if}
            </p>
        </div>
    </div>
    <div class="db-scroll">
        <table class="cx-table cx-data-table">
            <thead><tr><th>Node</th><th>Role</th><th>State</th><th>Lag</th><th>Timeline</th><th></th></tr></thead>
            <tbody>
                {#each status.members as member (member.name)}
                    {@const leads = member.name === status.leader}
                    <tr>
                        <td class="cx-mono">{member.name}</td>
                        <td>{leads ? "Leader" : member.role === "sync_standby" ? "Synchronous replica" : "Replica"}</td>
                        <td><StatusIndicator status={member.state} /></td>
                        <td>{leads ? "-" : member.lag_bytes === null ? "unknown" : formatBytes(member.lag_bytes)}</td>
                        <td>{member.timeline ?? "-"}</td>
                        <td>
                            {#if !leads}
                                <button
                                    class="cx-btn cx-btn--secondary cx-btn--sm"
                                    type="button"
                                    onclick={() => {
                                        candidate = member.name;
                                        dialog?.open();
                                    }}>Make leader</button
                                >
                            {/if}
                        </td>
                    </tr>
                {/each}
            </tbody>
        </table>
    </div>
</section>

<ModalDialog bind:this={dialog} title="Make {candidate} the leader" onclose={() => (error = null)}>
    <p>Open connections are closed and writes stop for a few seconds. Applications have to reconnect.</p>
    {#if error}<p class="cx-hint cx-hint--error">{error}</p>{/if}
    <div class="md__foot">
        <button class="cx-btn cx-btn--ghost cx-btn--sm" type="button" onclick={() => dialog?.close()}>Cancel</button>
        <button class="cx-btn cx-btn--primary cx-btn--sm" type="button" disabled={busy} aria-busy={busy} onclick={confirm}>{busy ? "Switching" : "Make leader"}</button>
    </div>
</ModalDialog>

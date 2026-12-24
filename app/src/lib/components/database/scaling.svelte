<script lang="ts">
    import { untrack } from "svelte";
    import { updateDatabase, type ManagedDatabase } from "$lib/api/databases";
    import { BYTES_PER_GB } from "$lib/utils/format";

    let { groupId, database, onchanged }: { groupId: string; database: ManagedDatabase; onchanged: () => Promise<unknown> } = $props();

    let replicas = $state(untrack(() => database.replicas));
    let cpu = $state(untrack(() => database.cpu_millicores / 1000));
    let memory = $state(untrack(() => database.memory_bytes / BYTES_PER_GB));
    let disk = $state(untrack(() => database.disk_gb));
    let synchronous = $state(untrack(() => database.synchronous));
    let busy = $state(false);
    let error = $state<string | null>(null);

    const resized = $derived(cpu * 1000 !== database.cpu_millicores || memory * BYTES_PER_GB !== database.memory_bytes || disk !== database.disk_gb);
    const changed = $derived(resized || replicas !== database.replicas || synchronous !== database.synchronous);

    async function save() {
        busy = true;
        error = null;
        try {
            await updateDatabase(groupId, database.id, { replicas, cpu_millicores: cpu * 1000, memory_bytes: memory * BYTES_PER_GB, disk_gb: disk, synchronous });
            await onchanged();
        } catch (e) {
            error = e instanceof Error ? e.message : "Failed to change the database";
        } finally {
            busy = false;
        }
    }
</script>

<section class="cx-surface" aria-label="Size and replication">
    <form
        class="md__fields"
        onsubmit={(event) => {
            event.preventDefault();
            save();
        }}
    >
        {#if database.tier === "ha"}
            <div class="cx-field">
                <label class="cx-label" for="scale-replicas">Replicas</label>
                <input class="cx-input" id="scale-replicas" type="number" min="2" max="4" bind:value={replicas} />
            </div>
            <label class="cx-check"><input type="checkbox" bind:checked={synchronous} />Confirm writes only after a replica has them</label>
        {/if}
        <div class="cx-field">
            <label class="cx-label" for="scale-cpu">vCPU per node</label>
            <input class="cx-input" id="scale-cpu" type="number" min="1" bind:value={cpu} />
        </div>
        <div class="cx-field">
            <label class="cx-label" for="scale-memory">Memory per node (GiB)</label>
            <input class="cx-input" id="scale-memory" type="number" min="1" bind:value={memory} />
        </div>
        <div class="cx-field">
            <label class="cx-label" for="scale-disk">Disk per node (GB)</label>
            <input class="cx-input" id="scale-disk" type="number" min={database.disk_gb} max="2048" bind:value={disk} />
            <p class="cx-hint">Storage can grow but not shrink.</p>
        </div>
        {#if resized}
            <p class="cx-hint">
                {database.tier === "ha"
                    ? "Nodes are replaced one after another, the leader last. Applications have to reconnect once."
                    : "The database restarts and is not reachable for a few minutes."}
            </p>
        {/if}
        {#if error}<p class="cx-hint cx-hint--error">{error}</p>{/if}
        <div class="md__foot">
            <button class="cx-btn cx-btn--primary cx-btn--sm" type="submit" disabled={busy || !changed} aria-busy={busy}>{busy ? "Saving" : "Save changes"}</button>
        </div>
    </form>
</section>

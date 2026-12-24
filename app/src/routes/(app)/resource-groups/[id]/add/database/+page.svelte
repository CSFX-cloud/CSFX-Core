<script lang="ts">
    import { goto } from "$app/navigation";
    import { createDatabase, listDatabaseVersions, type DatabaseTier } from "$lib/api/databases";
    import AddPage from "$lib/components/resource-group/add-page.svelte";
    import { useResourceGroupState } from "$lib/components/resource-group/rg-state.svelte";
    import { BYTES_PER_GB } from "$lib/utils/format";

    const rg = useResourceGroupState();

    let name = $state("postgres");
    let version = $state("");
    let versions = $state<string[] | null>(null);
    let tier = $state<DatabaseTier>("ha");
    let replicas = $state(2);
    let synchronous = $state(false);
    let pooler = $state(false);
    let database = $state("app");
    let retention = $state(7);
    let cpu = $state(1);
    let memory = $state(2);
    let disk = $state(20);
    let creating = $state(false);
    let error = $state<string | null>(null);

    const highlyAvailable = $derived(tier === "ha");
    const nodes = $derived(highlyAvailable ? replicas + 1 : 1);

    $effect(() => {
        listDatabaseVersions(rg.rgId)
            .then((offered) => {
                versions = offered;
                version = offered.at(-1) ?? "";
            })
            .catch((e) => (error = e instanceof Error ? e.message : "Failed to load versions"));
    });

    async function submit() {
        creating = true;
        error = null;
        try {
            const created = await createDatabase(rg.rgId, {
                name: name.trim(),
                version,
                tier,
                replicas: nodes - 1,
                cpu_millicores: cpu * 1000,
                memory_bytes: memory * BYTES_PER_GB,
                disk_gb: disk,
                synchronous: highlyAvailable && synchronous,
                pooler,
                backup_retention_days: retention,
                database: database.trim(),
            });
            await rg.load();
            await goto(`/resource-groups/${rg.rgId}/databases/${created.id}`);
        } catch (e) {
            error = e instanceof Error ? e.message : "Failed to create the database";
        } finally {
            creating = false;
        }
    }
</script>

<AddPage type="database" title="Create a PostgreSQL database">
    <form
        class="md__fields"
        onsubmit={(event) => {
            event.preventDefault();
            submit();
        }}
    >
        <div class="cx-field">
            <label class="cx-label" for="database-name">Name</label>
            <input class="cx-input" id="database-name" autocomplete="off" maxlength="30" bind:value={name} />
            <p class="cx-hint">Lowercase letters, digits and hyphens. It is also the host name in this resource group.</p>
        </div>
        <div class="cx-field">
            <label class="cx-label" for="database-tier">Availability</label>
            <select class="cx-input" id="database-tier" bind:value={tier}>
                <option value="ha">Highly available, with replicas on separate nodes</option>
                <option value="single">Single node, for development</option>
            </select>
        </div>
        <p class="cx-hint">Everything below has a working default. {nodes} {nodes === 1 ? "node" : "nodes"} with {cpu} vCPU, {memory} GiB memory and {disk} GB disk each.</p>
        <details class="dbs-advanced">
            <summary>Version, size, replication and backups</summary>
            <div class="md__fields">
                <div class="cx-field">
                    <label class="cx-label" for="database-version">PostgreSQL version</label>
                    <select class="cx-input" id="database-version" bind:value={version} disabled={!versions?.length}>
                        {#each versions ?? [] as option (option)}<option value={option}>{option}</option>{/each}
                    </select>
                </div>
                {#if highlyAvailable}
                    <div class="cx-field">
                        <label class="cx-label" for="database-replicas">Replicas</label>
                        <input class="cx-input" id="database-replicas" type="number" min="2" max="4" bind:value={replicas} />
                    </div>
                    <label class="cx-check"><input type="checkbox" bind:checked={synchronous} />Confirm writes only after a replica has them</label>
                {/if}
                <label class="cx-check"><input type="checkbox" bind:checked={pooler} />Pool connections with PgBouncer</label>
                <p class="cx-hint">Pooling is per transaction, so session settings, LISTEN and advisory locks do not carry over. It cannot be changed later.</p>
                <div class="cx-field">
                    <label class="cx-label" for="database-cpu">vCPU per node</label>
                    <input class="cx-input" id="database-cpu" type="number" min="1" bind:value={cpu} />
                </div>
                <div class="cx-field">
                    <label class="cx-label" for="database-memory">Memory per node (GiB)</label>
                    <input class="cx-input" id="database-memory" type="number" min="1" bind:value={memory} />
                </div>
                <div class="cx-field">
                    <label class="cx-label" for="database-disk">Disk per node (GB)</label>
                    <input class="cx-input" id="database-disk" type="number" min="10" max="2048" bind:value={disk} />
                </div>
                <div class="cx-field">
                    <label class="cx-label" for="database-retention">Keep backups for (days)</label>
                    <input class="cx-input" id="database-retention" type="number" min="0" max="35" bind:value={retention} />
                    <p class="cx-hint">0 turns backups off. This cannot be changed later.</p>
                </div>
                <div class="cx-field">
                    <label class="cx-label" for="database-initial">Database name</label>
                    <input class="cx-input" id="database-initial" autocomplete="off" maxlength="40" bind:value={database} />
                </div>
            </div>
        </details>
        {#if versions?.length === 0}<p class="cx-hint cx-hint--error">No PostgreSQL images are configured on this platform.</p>{/if}
        {#if error}<p class="cx-hint cx-hint--error">{error}</p>{/if}
        <div class="md__foot">
            <a class="cx-btn cx-btn--ghost cx-btn--sm" href="/resource-groups/{rg.rgId}/add">Cancel</a>
            <button class="cx-btn cx-btn--primary cx-btn--sm" type="submit" disabled={creating || !name.trim() || !version} aria-busy={creating}>
                {creating ? "Creating" : "Create database"}
            </button>
        </div>
    </form>
</AddPage>

<script lang="ts">
    import { goto } from "$app/navigation";
    import { createCluster, listClusterVersions, type ClusterMode } from "$lib/api/kubernetes";
    import AddPage from "$lib/components/resource-group/add-page.svelte";
    import { useResourceGroupState } from "$lib/components/resource-group/rg-state.svelte";

    const GIB = 1024 ** 3;
    const MODES: { id: ClusterMode; label: string; hints: string[] }[] = [
        {
            id: "managed",
            label: "Managed",
            hints: [
                "CSFX creates the control plane and creates missing nodes again.",
                "You can scale node pools and see pods in the dashboard.",
                "You run the workloads inside the cluster.",
            ],
        },
        {
            id: "unmanaged",
            label: "Unmanaged",
            hints: [
                "CSFX creates the nodes and starts RKE2 once, then leaves the cluster alone.",
                "You get the kubeconfig and a shell on every node.",
                "Repair, scaling, upgrades and backups are your job.",
            ],
        },
    ];

    const rg = useResourceGroupState();

    let name = $state("");
    let mode = $state<ClusterMode>("managed");
    let version = $state("");
    let versions = $state<string[]>([]);
    let controlPlane = $state(3);
    let workers = $state(2);
    let cpu = $state(2);
    let memory = $state(4);
    let disk = $state(40);
    let creating = $state(false);
    let error = $state<string | null>(null);

    $effect(() => {
        listClusterVersions(rg.rgId)
            .then((response) => {
                versions = response.versions;
                version = response.versions.at(-1) ?? "";
            })
            .catch((e) => (error = e instanceof Error ? e.message : "Failed to load versions"));
    });

    async function submit() {
        creating = true;
        error = null;
        const size = { cpu_millicores: cpu * 1000, memory_bytes: memory * GIB, disk_gb: disk };
        try {
            const created = await createCluster(rg.rgId, {
                name: name.trim(),
                mode,
                version,
                control_plane: controlPlane,
                control_plane_size: size,
                pools: workers > 0 ? [{ name: "workers", count: workers, ...size }] : [],
            });
            await rg.load();
            await goto(`/resource-groups/${rg.rgId}/kubernetes/${created.id}`);
        } catch (e) {
            error = e instanceof Error ? e.message : "Failed to create the cluster";
        } finally {
            creating = false;
        }
    }
</script>

<AddPage type="kubernetes" title="Create a Kubernetes cluster">
    <form
        class="md__fields"
        onsubmit={(event) => {
            event.preventDefault();
            submit();
        }}
    >
        <div class="cx-field">
            <label class="cx-label" for="cluster-name">Name</label>
            <input class="cx-input" id="cluster-name" autocomplete="off" maxlength="30" bind:value={name} />
            <p class="cx-hint">Lowercase letters, digits and hyphens.</p>
        </div>
        <div class="cx-field">
            <label class="cx-label" for="cluster-mode">Mode</label>
            <select class="cx-input" id="cluster-mode" bind:value={mode}>
                {#each MODES as option (option.id)}<option value={option.id}>{option.label}</option>{/each}
            </select>
            <ul class="cx-hint">
                {#each MODES.find((option) => option.id === mode)?.hints ?? [] as hint (hint)}<li>{hint}</li>{/each}
            </ul>
        </div>
        <div class="cx-field">
            <label class="cx-label" for="cluster-version">Version</label>
            <select class="cx-input" id="cluster-version" bind:value={version} disabled={versions.length === 0}>
                {#each versions as option (option)}<option value={option}>{option}</option>{/each}
            </select>
            {#if versions.length === 0}<p class="cx-hint">No node images are configured on this platform.</p>{/if}
        </div>
        <div class="cx-field">
            <label class="cx-label" for="cluster-control-plane">Control plane servers</label>
            <select class="cx-input" id="cluster-control-plane" bind:value={controlPlane}>
                <option value={1}>1</option>
                <option value={3}>3 (highly available)</option>
            </select>
        </div>
        <div class="cx-field">
            <label class="cx-label" for="cluster-workers">Worker nodes</label>
            <input class="cx-input" id="cluster-workers" type="number" min="0" max="32" bind:value={workers} />
        </div>
        <div class="cx-field">
            <label class="cx-label" for="cluster-cpu">vCPU per node</label>
            <input class="cx-input" id="cluster-cpu" type="number" min="1" bind:value={cpu} />
        </div>
        <div class="cx-field">
            <label class="cx-label" for="cluster-memory">Memory per node (GiB)</label>
            <input class="cx-input" id="cluster-memory" type="number" min="4" bind:value={memory} />
        </div>
        <div class="cx-field">
            <label class="cx-label" for="cluster-disk">Data disk per node (GB)</label>
            <input class="cx-input" id="cluster-disk" type="number" min="10" max="2048" bind:value={disk} />
        </div>
        {#if error}<p class="cx-hint cx-hint--error">{error}</p>{/if}
        <div class="md__foot">
            <a class="cx-btn cx-btn--ghost cx-btn--sm" href="/resource-groups/{rg.rgId}/add">Cancel</a>
            <button class="cx-btn cx-btn--primary cx-btn--sm" type="submit" disabled={creating || !name.trim() || !version} aria-busy={creating}>
                {creating ? "Creating" : "Create cluster"}
            </button>
        </div>
    </form>
</AddPage>

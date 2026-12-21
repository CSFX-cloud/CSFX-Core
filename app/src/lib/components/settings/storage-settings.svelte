<script lang="ts">
    import { onMount } from "svelte";
    import SettingsPage from "$lib/components/settings/settings-page.svelte";
    import SettingsSection from "$lib/components/settings/settings-section.svelte";
    import StatusIndicator from "$lib/components/design-system/status-indicator.svelte";
    import type { Tone } from "$lib/utils/dashboard";
    import { formatBytes } from "$lib/utils/format";
    import { getCephSettings, getCephStatus, updateCephSettings, type CephNode, type CephStatus } from "$lib/api/storage";

    const MIN_LIMIT_GB = 10;
    const PHASES: Record<string, { tone: Tone | ""; label: string }> = {
        inactive: { tone: "", label: "Local volumes, Ceph starts once three nodes have storage" },
        bootstrapping: { tone: "warning", label: "Ceph is starting" },
        active: { tone: "success", label: "Ceph is active" },
    };
    const HEALTH_TONES: Record<string, Tone> = { HEALTH_OK: "success", HEALTH_WARN: "warning", HEALTH_ERR: "danger" };

    let cluster = $state<CephStatus | null>(null);
    let limit = $state("");
    let storedLimit = $state("");
    let loading = $state(true);
    let saving = $state(false);
    let saved = $state(false);
    let error = $state<string | null>(null);

    const phase = $derived(PHASES[cluster?.phase ?? "inactive"]);
    const health = $derived(cluster?.status ?? null);

    function backing(node: CephNode): string {
        if (node.osd_id === null) return "No OSD";
        if (node.osd_device) return `Disk ${node.osd_device}`;
        return `Image file, up to ${formatBytes(node.osd_file_bytes ?? 0)}`;
    }

    async function load() {
        try {
            const [status, settings] = await Promise.all([getCephStatus(), getCephSettings()]);
            cluster = status;
            storedLimit = limit = settings.osd_file_max_gb === null ? "" : String(settings.osd_file_max_gb);
            error = null;
        } catch (e) {
            error = e instanceof Error ? e.message : "failed to load storage";
        } finally {
            loading = false;
        }
    }

    async function save() {
        const value = limit.trim() === "" ? null : Number(limit);
        if (value !== null && (!Number.isInteger(value) || value < MIN_LIMIT_GB)) {
            error = `the limit must be a whole number of at least ${MIN_LIMIT_GB} GB`;
            return;
        }
        saving = true;
        saved = false;
        try {
            const settings = await updateCephSettings({ osd_file_max_gb: value });
            storedLimit = limit = settings.osd_file_max_gb === null ? "" : String(settings.osd_file_max_gb);
            error = null;
            saved = true;
        } catch (e) {
            error = e instanceof Error ? e.message : "failed to save the osd limit";
        } finally {
            saving = false;
        }
    }

    onMount(load);
</script>

<SettingsPage title="Storage" description="Block storage for volumes." {error}>
    <SettingsSection
        id="st-ceph"
        title="Ceph cluster"
        description="Volumes live on the node that first uses them until three nodes have storage. Then the nodes form a Ceph cluster with three copies of every block, and new volumes are created there. Nodes use an empty extra disk when they have one, otherwise an image file on their data partition."
    >
        {#if loading}
            <div class="db-skeleton db-skeleton--row" style="width: 280px" aria-hidden="true"></div>
        {:else if cluster}
            <div class="st-split">
                <StatusIndicator tone={phase.tone} label={phase.label} />
                {#if health}
                    <StatusIndicator tone={HEALTH_TONES[health.health.status] ?? "warning"} label={health.health.status} />
                {/if}
            </div>
            {#if health}
                <p class="cx-soft">
                    {health.osdmap.num_up_osds} of {health.osdmap.num_osds} OSDs up, {health.quorum_names.length} monitors in quorum,
                    {formatBytes(health.pgmap.bytes_used)} of {formatBytes(health.pgmap.bytes_total)} used
                </p>
            {/if}
            {#if cluster.nodes.length > 0}
                <div class="cx-table-frame">
                    <table class="cx-table cx-data-table">
                        <thead><tr><th>Node</th><th>Roles</th><th>Storage</th><th>Free on data partition</th></tr></thead>
                        <tbody>
                            {#each cluster.nodes as node (node.agent_id)}
                                <tr>
                                    <td class="cx-num">{node.agent_id.slice(0, 8)}</td>
                                    <td>{[node.mon ? "Monitor" : null, node.osd_id !== null ? `OSD ${node.osd_id}` : null].filter(Boolean).join(", ") || "None"}</td>
                                    <td>
                                        {backing(node)}
                                        {#if node.osd_out}<StatusIndicator tone="warning" label="Out" />{/if}
                                    </td>
                                    <td class="cx-num">{formatBytes(node.data_free_bytes)}</td>
                                </tr>
                            {/each}
                        </tbody>
                    </table>
                </div>
            {/if}
        {/if}
    </SettingsSection>
    <SettingsSection
        id="st-osd-limit"
        title="Image file limit"
        description="Upper bound for the image file of an OSD on nodes without an extra disk. Files are sparse and only use what Ceph writes. Leave empty to use half of the free space on the data partition. A larger limit takes effect within a minute. A smaller limit drains the OSD and creates it again, which needs a fourth OSD to hold the data meanwhile."
    >
        {#if !loading}
            <form
                class="cx-field"
                style="max-width: 420px"
                onsubmit={(event) => {
                    event.preventDefault();
                    save();
                }}
            >
                <label class="cx-label" for="osd-file-limit">Limit in GB</label>
                <div class="st-row">
                    <input class="cx-input" id="osd-file-limit" type="text" inputmode="numeric" placeholder="Automatic" bind:value={limit} />
                    <button class="cx-btn cx-btn--secondary cx-btn--sm" type="submit" style="height: 44px" disabled={saving || limit === storedLimit} aria-busy={saving}>
                        {saving ? "Saving" : "Save"}
                    </button>
                </div>
                {#if saved && !saving}<StatusIndicator tone="success" label="Saved" />{/if}
            </form>
        {/if}
    </SettingsSection>
</SettingsPage>

<script lang="ts">
    import { Download, Search } from "@lucide/svelte";
    import SideDrawer from "$lib/components/shell/side-drawer.svelte";
    import { getReleaseSbom, type ReleaseSbom } from "$lib/api/system";
    import { saveBlob } from "$lib/utils/download";

    type Props = { version: string; onclose: () => void };

    let { version, onclose }: Props = $props();

    const MAX_ROWS = 500;

    let query = $state("");
    const request = $derived(getReleaseSbom(version));

    function matching(sbom: ReleaseSbom) {
        const needle = query.trim().toLowerCase();
        if (!needle) return sbom.packages;
        return sbom.packages.filter((entry) => `${entry.name} ${entry.license ?? ""}`.toLowerCase().includes(needle));
    }
</script>

<SideDrawer open wide title="SBOM" subtitle={`v${version}`} {onclose}>
    {#await request}
        <div class="db-skeleton-list" aria-hidden="true">
            {#each { length: 6 } as _, index (index)}<span class="db-skeleton db-skeleton--row"></span>{/each}
        </div>
    {:then sbom}
        {#if sbom}
            {@const packages = matching(sbom)}
            <div class="cx-toolbar">
                <label class="cx-search-field">
                    <Search class="cx-i" aria-hidden="true" />
                    <input type="search" placeholder="Filter by package or license" aria-label="Filter packages" bind:value={query} />
                </label>
            </div>
            <p class="cx-hint" role="status">
                {packages.length} of {sbom.packages.length} packages{packages.length > MAX_ROWS ? `, showing the first ${MAX_ROWS}. Filter or download the file to see the rest.` : ""}
            </p>
            <div class="cx-table-frame">
                <table class="cx-table cx-data-table">
                    <thead><tr><th>Package</th><th>Version</th><th>License</th></tr></thead>
                    <tbody>
                        {#each packages.slice(0, MAX_ROWS) as entry (entry.id)}
                            <tr>
                                <td style="overflow-wrap: anywhere">{entry.name}</td>
                                <td class="cx-num">{entry.version ?? "—"}</td>
                                <td class="cx-soft">{entry.license ?? "—"}</td>
                            </tr>
                        {/each}
                    </tbody>
                </table>
            </div>
        {:else}
            <p class="st-note">No SBOM is available for this release.</p>
        {/if}
    {:catch error}
        <p class="st-note" role="alert">The SBOM could not be loaded: {error instanceof Error ? error.message : "unknown error"}</p>
    {/await}

    {#snippet footer()}
        {#await request then sbom}
            {#if sbom}
                <button class="cx-btn cx-btn--primary cx-btn--sm" type="button" onclick={() => saveBlob(sbom.file, `csfx-${version}-sbom.spdx.json`)}>
                    <Download class="cx-i" aria-hidden="true" />Download SPDX JSON
                </button>
            {/if}
        {:catch}
            <span></span>
        {/await}
    {/snippet}
</SideDrawer>

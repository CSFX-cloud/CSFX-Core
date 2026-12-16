<script lang="ts">
    import { FileText, Package } from "@lucide/svelte";
    import SbomDrawer from "$lib/components/settings/sbom-drawer.svelte";
    import StatusIndicator from "$lib/components/design-system/status-indicator.svelte";
    import ReleaseTable from "$lib/components/settings/release-table.svelte";
    import SettingsSection from "$lib/components/settings/settings-section.svelte";
    import { onMount } from "svelte";
    import SettingsPage from "$lib/components/settings/settings-page.svelte";
    import ReleaseNotesDrawer from "$lib/components/shell/release-notes-drawer.svelte";
    import Switch from "$lib/components/shell/switch.svelte";
    import { getReleases, getReleaseNotes, type ReleaseEntry, type ReleaseNotes, type ReleasesResponse } from "$lib/api/system";

    let releases = $state<ReleasesResponse | null>(null);
    let releasesLoading = $state(true);
    let error = $state<string | null>(null);
    let includePre = $state(true);
    let selected = $state<ReleaseEntry | null>(null);
    let notes = $state<ReleaseNotes | null>(null);
    let notesLoading = $state(false);
    let sbomVersion = $state<string | null>(null);

    async function loadReleases() {
        releasesLoading = true;
        try {
            releases = await getReleases(includePre);
            error = null;
        } catch (e) {
            error = e instanceof Error ? e.message : "failed to fetch releases";
        } finally {
            releasesLoading = false;
        }
    }

    async function openNotes(release: ReleaseEntry) {
        selected = release;
        notes = null;
        notesLoading = true;
        try {
            notes = await getReleaseNotes(release.version);
        } catch {
            notes = null;
        } finally {
            notesLoading = false;
        }
    }

    onMount(loadReleases);
</script>

<SettingsPage title="Patch notes" description="What changed in each release." {error}>
    <SettingsSection id="pn-releases" title="Releases" description="Open a release to read its patch notes or inspect its software bill of materials." flush>
        {#snippet actions()}
            <label class="cx-check" for="include-pre">
                <Switch
                    checked={includePre}
                    label="Include pre-releases"
                    onchange={(value) => {
                        includePre = value;
                        loadReleases();
                    }}
                />
                Pre-releases
            </label>
        {/snippet}
        {#if releasesLoading}
            <div class="db-skeleton-list" aria-hidden="true">
                {#each { length: 3 } as _, index (index)}<span class="db-skeleton db-skeleton--row"></span>{/each}
            </div>
        {:else}
            <ReleaseTable releases={releases?.releases ?? []}>
                {#snippet state(release)}
                    {#if release.is_current}<StatusIndicator tone="success" label="Installed" />{:else}<span class="cx-soft">&mdash;</span>{/if}
                {/snippet}
                {#snippet primary(release)}
                    <button class="cx-btn cx-btn--ghost cx-btn--sm" type="button" onclick={() => openNotes(release)}><FileText class="cx-i" aria-hidden="true" />Patch notes</button>
                    <button class="cx-btn cx-btn--ghost cx-btn--sm" type="button" onclick={() => (sbomVersion = release.version)}><Package class="cx-i" aria-hidden="true" />SBOM</button>
                {/snippet}
            </ReleaseTable>
        {/if}
    </SettingsSection>
</SettingsPage>

{#if selected}
    <ReleaseNotesDrawer open version={selected.version} prerelease={selected.prerelease} htmlUrl={selected.html_url} {notes} loading={notesLoading} onclose={() => (selected = null)} />
{/if}

{#if sbomVersion}
    <SbomDrawer version={sbomVersion} onclose={() => (sbomVersion = null)} />
{/if}

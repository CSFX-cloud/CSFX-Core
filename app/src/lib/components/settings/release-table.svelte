<script lang="ts">
    import type { Snippet } from "svelte";
    import type { ReleaseEntry } from "$lib/api/system";
    import ActionMenu from "$lib/components/resource-group/action-menu.svelte";
    import type { MenuAction } from "$lib/components/resource-group/menu-action";

    type Props = { releases: ReleaseEntry[]; state: Snippet<[ReleaseEntry]>; primary?: Snippet<[ReleaseEntry]>; actions?: (release: ReleaseEntry) => MenuAction[] };

    let { releases, state, primary, actions }: Props = $props();
</script>

<div class="cx-table-frame">
    <table class="cx-table cx-data-table">
        <thead><tr><th>Version</th><th>Status</th><th>Channel</th><th><span class="db-sr-only">Actions</span></th></tr></thead>
        <tbody>
            {#each releases as release (release.tag)}
                <tr>
                    <td>
                        <span class="rs-text">
                            <b class="cx-num">{release.version}</b>
                            {#if release.name}<span>{release.name}</span>{/if}
                        </span>
                    </td>
                    <td>{@render state(release)}</td>
                    <td class="cx-soft">{release.prerelease ? "Pre-release" : "Stable"}</td>
                    <td>
                        <div class="db-actions st-row-actions">
                            {@render primary?.(release)}
                            {#if actions}<ActionMenu label="Actions for {release.version}" actions={actions(release)} />{/if}
                        </div>
                    </td>
                </tr>
            {/each}
        </tbody>
    </table>
</div>

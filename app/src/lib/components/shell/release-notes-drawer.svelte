<script lang="ts">
    import StatusIndicator from "$lib/components/design-system/status-indicator.svelte";
    import SideDrawer from "$lib/components/shell/side-drawer.svelte";
    import type { NoteCategory, ReleaseNotes } from "$lib/api/system";

    type Props = {
        open: boolean;
        version: string;
        prerelease: boolean;
        htmlUrl: string;
        notes: ReleaseNotes | null;
        loading?: boolean;
        onclose: () => void;
    };

    let { open, version, prerelease, htmlUrl, notes, loading = false, onclose }: Props = $props();

    const CATEGORIES: { key: NoteCategory; label: string }[] = [
        { key: "new", label: "New" },
        { key: "improved", label: "Improved" },
        { key: "fixed", label: "Fixed" },
        { key: "security", label: "Security" },
    ];

    const sections = $derived(
        CATEGORIES.map((category) => ({ ...category, blocks: notes?.sections[category.key] ?? [] })).filter((section) => section.blocks.length > 0),
    );
</script>

<SideDrawer {open} wide title={`v${version}`} subtitle={notes?.date} {onclose}>
    <div class="rn-meta">
        <StatusIndicator tone={prerelease ? "warning" : "success"} label={prerelease ? "Pre-release" : "Stable"} />
    </div>

    {#if loading}
        <div class="db-skeleton-list" aria-hidden="true">
            {#each { length: 4 } as _, index (index)}<span class="db-skeleton db-skeleton--row"></span>{/each}
        </div>
    {:else if notes}
        {#if notes.breaking.length > 0}
            <section class="rn-section rn-breaking" role="alert">
                <h3 class="rn-section__head"><StatusIndicator tone="danger" label="Breaking changes" /></h3>
                <ul class="rn-list">
                    {#each notes.breaking as entry, entryIndex (entryIndex)}<li>{entry}</li>{/each}
                </ul>
            </section>
        {/if}
        <div class="rn-sections">
            {#each sections as section (section.key)}
                <section class="rn-section">
                    <h3 class="rn-section__head">{section.label}</h3>
                    <div class="rn-blocks">
                        {#each section.blocks as block, index (index)}
                            {#if block.type === "heading"}
                                <h4 class="rn-title">{block.text}</h4>
                            {:else if block.type === "paragraph"}
                                <p class="rn-text">{block.text}</p>
                            {:else if block.type === "list"}
                                <ul class="rn-list">
                                    {#each block.items as item, itemIndex (itemIndex)}<li>{item}</li>{/each}
                                </ul>
                            {:else}
                                <figure class="rn-figure">
                                    <img src={block.src} alt={block.alt} loading="lazy" />
                                    <figcaption class="cx-hint">{block.alt}</figcaption>
                                </figure>
                            {/if}
                        {/each}
                    </div>
                </section>
            {/each}
        </div>
    {:else}
        <p class="st-note">No patch notes are available for this release.</p>
    {/if}

    {#snippet footer()}
        <a class="cx-btn cx-btn--secondary cx-btn--sm" href={htmlUrl} target="_blank" rel="noreferrer">View on GitHub</a>
        <a class="cx-btn cx-btn--primary cx-btn--sm" href="/admin/settings">Update settings</a>
    {/snippet}
</SideDrawer>

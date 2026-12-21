<script lang="ts">
    import { NumberInput } from "$lib/components/ui/number-input";
    import { resizeVolume } from "$lib/api/resource-groups";
    import SideDrawer from "$lib/components/shell/side-drawer.svelte";
    import { BYTES_PER_GB, formatBytes } from "$lib/utils/format";
    import { usedPercent, type StorageRow } from "$lib/utils/storage";

    type Props = { onResized: () => Promise<unknown> };

    let { onResized }: Props = $props();

    let opened = $state(false);
    let row = $state<StorageRow | null>(null);
    let sizeGb = $state("");
    let busy = $state(false);
    let error = $state<string | null>(null);

    const size = $derived(Number.parseInt(sizeGb, 10));
    const volume = $derived(row?.volume ?? null);
    const percent = $derived(row ? usedPercent(row.usedBytes, row.totalBytes) : null);
    const valid = $derived(volume !== null && Number.isInteger(size) && size > volume.size_gb);

    export function open(target: StorageRow) {
        row = target;
        sizeGb = String(target.volume.size_gb * 2);
        opened = true;
    }

    async function submit() {
        if (!volume || !valid) return;
        busy = true;
        error = null;
        try {
            await resizeVolume(volume.id, size);
            opened = false;
            await onResized();
        } catch (e) {
            error = e instanceof Error ? e.message : "Failed to resize volume";
        } finally {
            busy = false;
        }
    }
</script>

<SideDrawer open={opened} title="Grow volume" subtitle={volume?.name} onclose={() => ((opened = false), (error = null))}>
    <form
        id="rv-form"
        class="md__fields"
        onsubmit={(event) => {
            event.preventDefault();
            submit();
        }}
    >
        {#if row && percent !== null && row.usedBytes !== null}
            <div class="cx-field">
                <div class="cx-meter" role="meter" aria-label="Volume used" aria-valuemin="0" aria-valuemax="100" aria-valuenow={Math.round(percent)}><span style="width: {percent}%"></span></div>
                <p class="cx-hint">{formatBytes(row.usedBytes)} of {formatBytes(row.totalBytes)} used &middot; {formatBytes(row.totalBytes - row.usedBytes)} free</p>
            </div>
        {/if}
        <dl class="nd-kv">
            <div><dt>Current size</dt><dd class="mono">{volume?.size_gb} GB</dd></div>
            <div><dt>New size</dt><dd class="mono">{valid ? `${size} GB` : "-"}</dd></div>
            {#if valid && row && row.usedBytes !== null}
                <div><dt>Free after growing</dt><dd class="mono">{formatBytes(size * BYTES_PER_GB - row.usedBytes)}</dd></div>
            {/if}
        </dl>
        <div class="cx-field">
            <label class="cx-label" for="rv-size">New size (GB)</label>
            <NumberInput class="cx-control" id="rv-size" min={(volume?.size_gb ?? 0) + 1} bind:value={sizeGb} />
            <p class="cx-hint">Volumes can only grow. The container restarts to use the new space.</p>
        </div>
        {#if error}<p class="cx-hint cx-hint--error">{error}</p>{/if}
    </form>
    {#snippet footer()}
        <button class="cx-btn cx-btn--ghost cx-btn--sm" type="button" onclick={() => (opened = false)}>Cancel</button>
        <button class="cx-btn cx-btn--primary cx-btn--sm" type="submit" form="rv-form" disabled={busy || !valid} aria-busy={busy}>{busy ? "Growing" : "Grow"}</button>
    {/snippet}
</SideDrawer>

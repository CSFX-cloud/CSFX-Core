<script lang="ts">
    import { Select } from "$lib/components/ui/select";
    import { NumberInput } from "$lib/components/ui/number-input";
    import { createVolume, updateWorkload, type Volume, type Workload } from "$lib/api/resource-groups";
    import SideDrawer from "$lib/components/shell/side-drawer.svelte";

    const NEW_VOLUME = "new";
    const DEFAULT_SIZE_GB = "10";

    type Props = { workload: Workload; rgId: string; available: Volume[]; onAttached: () => Promise<unknown> };

    let { workload, rgId, available, onAttached }: Props = $props();

    let opened = $state(false);
    let choice = $state(NEW_VOLUME);
    let name = $state("");
    let sizeGb = $state(DEFAULT_SIZE_GB);
    let mountPath = $state("/data");
    let busy = $state(false);
    let error = $state<string | null>(null);

    const size = $derived(Number.parseInt(sizeGb, 10));
    const creating = $derived(choice === NEW_VOLUME);
    const usedPaths = $derived((workload.volume_mounts ?? []).map((mount) => mount.mount_path));
    const pathValid = $derived(mountPath.startsWith("/") && mountPath.length > 1 && !usedPaths.includes(mountPath));
    const volumeValid = $derived(!creating || (name.trim().length > 0 && Number.isInteger(size) && size > 0));
    const valid = $derived(pathValid && volumeValid);

    export function open() {
        opened = true;
    }

    async function resolveVolumeId(): Promise<string> {
        if (!creating) return choice;
        const created = await createVolume({ name: name.trim(), size_gb: size, resource_group_id: rgId });
        return created.id;
    }

    async function submit() {
        if (!valid) return;
        busy = true;
        error = null;
        try {
            const volumeId = await resolveVolumeId();
            const mounts = [...(workload.volume_mounts ?? []), { volume_id: volumeId, mount_path: mountPath }];
            await updateWorkload(workload.id, { volume_mounts: mounts });
            opened = false;
            await onAttached();
        } catch (e) {
            error = e instanceof Error ? e.message : "Failed to add volume";
        } finally {
            busy = false;
        }
    }
</script>

<SideDrawer open={opened} title="Add volume" subtitle={workload.service_name ?? workload.name} onclose={() => ((opened = false), (error = null))}>
    <form
        id="av-form"
        class="md__fields"
        onsubmit={(event) => {
            event.preventDefault();
            submit();
        }}
    >
        <div class="cx-field">
            <label class="cx-label" for="av-choice">Volume</label>
            <Select class="cx-control" id="av-choice" bind:value={choice} options={[{ value: NEW_VOLUME, label: "Create new volume" }, ...available.map((volume) => ({ value: volume.id, label: `${volume.name} (${volume.size_gb} GB)` }))]} />
        </div>
        {#if creating}
            <div class="cx-field">
                <label class="cx-label" for="av-name">Name</label>
                <input class="cx-control" id="av-name" placeholder="postgres-data" autocomplete="off" bind:value={name} />
            </div>
            <div class="cx-field">
                <label class="cx-label" for="av-size">Size (GB)</label>
                <NumberInput class="cx-control" id="av-size" min={1} bind:value={sizeGb} />
            </div>
        {/if}
        <div class="cx-field">
            <label class="cx-label" for="av-path">Mount path</label>
            <input class="cx-control cx-mono" id="av-path" autocomplete="off" bind:value={mountPath} />
            <p class="cx-hint">The container restarts to mount the volume.</p>
        </div>
        {#if error}<p class="cx-hint cx-hint--error">{error}</p>{/if}
    </form>
    {#snippet footer()}
        <button class="cx-btn cx-btn--ghost cx-btn--sm" type="button" onclick={() => (opened = false)}>Cancel</button>
        <button class="cx-btn cx-btn--primary cx-btn--sm" type="submit" form="av-form" disabled={busy || !valid} aria-busy={busy}>{busy ? "Adding" : "Add"}</button>
    {/snippet}
</SideDrawer>

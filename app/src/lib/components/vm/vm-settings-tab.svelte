<script lang="ts">
    import { Select } from "$lib/components/ui/select";
    import { NumberInput } from "$lib/components/ui/number-input";
    import { untrack } from "svelte";
    import { Plus, Trash2 } from "@lucide/svelte";
    import VmAddStorageDialog from "./vm-add-storage-dialog.svelte";
    import { updateWorkload, type Volume, type Workload } from "$lib/api/resource-groups";
    import { BYTES_PER_GIB, guestAddressError, MAX_EXTRA_NICS, NIC_MODELS } from "$lib/utils/vm-options";
    import { currentAddresses, initialForm, vmUpdateRequest, type VmEditForm } from "./vm-edit";

    type Props = { workload: Workload; rgId: string; volumes: Volume[]; cidr: string; usedIps: string[]; onSaved: () => Promise<unknown> };

    let { workload, rgId, volumes, cidr, usedIps, onSaved }: Props = $props();

    let storageDialog = $state<VmAddStorageDialog | null>(null);
    let form = $state<VmEditForm>(untrack(() => initialForm(workload)));
    let busy = $state(false);
    let error = $state<string | null>(null);

    const stopped = $derived(workload.desired_state === "stopped" || workload.status === "stopped");
    const request = $derived(vmUpdateRequest(workload, form));
    const changed = $derived(Object.keys(request).length > 0);
    const currentDiskGb = $derived(workload.disk_bytes / BYTES_PER_GIB);
    const ownIps = $derived(currentAddresses(workload));
    const taken = $derived(usedIps.filter((ip) => !ownIps.includes(ip)));
    const filled = $derived(form.addresses.map((ip) => ip.trim()).filter((ip) => ip !== ""));
    const addressError = $derived(guestAddressError(cidr, taken, filled));
    const computeValid = $derived(Number.isInteger(form.vcpus) && form.vcpus >= 1 && form.memoryGb >= 0.5);
    const valid = $derived(changed && computeValid && form.diskGb >= currentDiskGb && addressError === null);
    const attached = $derived(volumes.filter((volume) => form.volumeIds.includes(volume.id)));
    const free = $derived(volumes.filter((volume) => volume.attached_to_workload === null && !form.volumeIds.includes(volume.id)));
    const selectedModel = $derived(NIC_MODELS.find((model) => model.id === form.nicModel));

    function toggleVolume(volumeId: string) {
        form.volumeIds = form.volumeIds.includes(volumeId) ? form.volumeIds.filter((id) => id !== volumeId) : [...form.volumeIds, volumeId];
    }

    function reset() {
        form = initialForm(workload);
        error = null;
    }

    async function save() {
        if (!valid) return;
        busy = true;
        error = null;
        try {
            await updateWorkload(workload.id, request);
            await onSaved();
            reset();
        } catch (e) {
            error = e instanceof Error ? e.message : "Failed to save VM settings";
        } finally {
            busy = false;
        }
    }
</script>

<section class="cx-section" aria-labelledby="vms-title">
    <div class="cx-section__head">
        <div><h2 id="vms-title">Configuration</h2><p>{stopped ? "Changes apply the next time the VM starts." : "Saving restarts the VM to apply the changes."}</p></div>
    </div>
    <form
        class="cx-form"
        onsubmit={(event) => {
            event.preventDefault();
            save();
        }}
    >
        <div class="cx-form__row">
            <div><label for="vms-vcpus">CPU and memory</label><p>Virtual CPUs and memory assigned to the guest.</p></div>
            <div class="cx-form__fields vm-settings__pair">
                <NumberInput id="vms-vcpus" min={1} step={1} class="cx-control" aria-label="vCPUs" bind:value={form.vcpus} />
                <NumberInput id="vms-mem" min={0.5} step={0.5} class="cx-control" aria-label="Memory in GB" bind:value={form.memoryGb} />
            </div>
        </div>
        <div class="cx-form__row">
            <div><label for="vms-disk">Disk (GB)</label><p>The disk can only grow. Extend the partition inside the guest to use the new space.</p></div>
            <div class="cx-form__fields">
                <NumberInput id="vms-disk" min={currentDiskGb} step={1} class="cx-control" bind:value={form.diskGb} />
            </div>
        </div>
        <div class="cx-form__row">
            <div><label for="vms-add-storage">Block storage</label><p>Attached volumes show up in the guest as additional VirtIO block devices (vdb, vdc, and so on).</p></div>
            <div class="cx-form__fields">
                {#each attached as volume (volume.id)}
                    <div class="vm-settings__line">
                        <span>{volume.name} <span class="cx-hint">{volume.size_gb} GB, {volume.pool}</span></span>
                        <button class="cx-icon-btn cx-icon-btn--sm nd-danger" type="button" aria-label="Detach {volume.name}" title="Detach" onclick={() => toggleVolume(volume.id)}>
                            <Trash2 class="cx-i" aria-hidden="true" />
                        </button>
                    </div>
                {/each}
                <div>
                    <button id="vms-add-storage" class="cx-btn cx-btn--secondary cx-btn--sm" type="button" onclick={() => storageDialog?.open()}>
                        <Plus class="cx-i" aria-hidden="true" />Add block storage
                    </button>
                </div>
            </div>
        </div>
        <div class="cx-form__row">
            <div><label for="vms-ip-0">Addresses</label><p>Leave an address empty to pick the next free one in {cidr}.</p></div>
            <div class="cx-form__fields">
                {#each form.addresses as _, index (index)}
                    <div class="vm-settings__line">
                        <input
                            id="vms-ip-{index}"
                            class="cx-control cx-mono"
                            placeholder="Automatic"
                            autocomplete="off"
                            aria-label={index === 0 ? "Primary address" : `Additional address ${index}`}
                            aria-invalid={addressError !== null}
                            bind:value={form.addresses[index]}
                        />
                        {#if index > 0}
                            <button class="cx-icon-btn cx-icon-btn--sm nd-danger" type="button" aria-label="Remove address {index}" title="Remove" onclick={() => (form.addresses = form.addresses.filter((_, position) => position !== index))}>
                                <Trash2 class="cx-i" aria-hidden="true" />
                            </button>
                        {/if}
                    </div>
                {/each}
                {#if addressError}<p class="cx-hint cx-hint--error">{addressError}</p>{/if}
                <div>
                    <button class="cx-btn cx-btn--secondary cx-btn--sm" type="button" disabled={form.addresses.length > MAX_EXTRA_NICS} onclick={() => (form.addresses = [...form.addresses, ""])}>
                        <Plus class="cx-i" aria-hidden="true" />Add network adapter
                    </button>
                </div>
            </div>
        </div>
        <div class="cx-form__row">
            <div><label for="vms-nic">Adapter model</label><p>{selectedModel?.detail ?? "Emulated network device."}</p></div>
            <div class="cx-form__fields">
                <Select class="cx-control" id="vms-nic" bind:value={form.nicModel} options={NIC_MODELS.map((model) => ({ value: model.id, label: model.label }))} />
            </div>
        </div>
        {#if error}<p class="cx-hint cx-hint--error" style="padding: 0 16px">{error}</p>{/if}
        <div class="cx-form__foot">
            <p>{changed ? "Unsaved changes." : "No changes."}</p>
            <div class="vm-settings__line">
                <button class="cx-btn cx-btn--ghost cx-btn--sm" type="button" disabled={busy || !changed} onclick={reset}>Discard</button>
                <button class="cx-btn cx-btn--primary cx-btn--sm" type="submit" disabled={busy || !valid} aria-busy={busy}>{busy ? "Saving" : "Save"}</button>
            </div>
        </div>
    </form>
</section>

<VmAddStorageDialog bind:this={storageDialog} {rgId} {free} onPick={toggleVolume} onVolumeCreated={onSaved} />

<script lang="ts">
    import { DateInput } from "$lib/components/ui/date-input";
    import { Select } from "$lib/components/ui/select";
    import { NumberInput } from "$lib/components/ui/number-input";
    import { untrack } from "svelte";
    import { Trash2 } from "@lucide/svelte";
    import { auth } from "$lib/auth/store.svelte";
    import {
        createBucketKey,
        deleteBucketKey,
        listBucketKeys,
        updateBucket,
        type Bucket,
        type BucketAccessKey,
        type BucketAccessKeyCreated,
    } from "$lib/api/resource-groups";
    import { createClipboard } from "$lib/utils/clipboard.svelte";

    const BYTES_PER_GIB = 1024 ** 3;

    let { bucket, onUpdated }: { bucket: Bucket; onUpdated: (bucket: Bucket) => void } = $props();

    const clipboard = createClipboard();
    const initial = untrack(() => bucket);

    let keys = $state<BucketAccessKey[]>([]);
    let error = $state<string | null>(null);
    let newKeyName = $state("");
    let newKeyExpiry = $state("");
    let creating = $state(false);
    let createdKey = $state<BucketAccessKeyCreated | null>(null);
    const EXPOSURES: { value: "internal" | "external"; label: string }[] = [
        { value: "internal", label: "Internal (resource group only)" },
        { value: "external", label: "External (public endpoint)" },
    ];

    let exposure = $state<"internal" | "external">(initial.exposure === "external" ? "external" : "internal");
    let quotaGib = $state(initial.quota_max_size ? String(initial.quota_max_size / BYTES_PER_GIB) : "");
    let maxObjects = $state(initial.quota_max_objects ? String(initial.quota_max_objects) : "");
    let saving = $state(false);
    let saved = $state(false);

    async function loadKeys() {
        try {
            keys = await listBucketKeys(bucket.id);
        } catch (e) {
            error = e instanceof Error ? e.message : "Failed to load access keys";
        }
    }

    async function createKey() {
        if (!newKeyName) return;
        creating = true;
        error = null;
        try {
            createdKey = await createBucketKey(bucket.id, {
                name: newKeyName,
                ...(newKeyExpiry && { expires_at: `${newKeyExpiry}T23:59:59` }),
            });
            newKeyName = "";
            newKeyExpiry = "";
            await loadKeys();
        } catch (e) {
            error = e instanceof Error ? e.message : "Failed to create access key";
        } finally {
            creating = false;
        }
    }

    async function removeKey(key: BucketAccessKey) {
        if (!confirm(`Delete access key ${key.name}?`)) return;
        error = null;
        try {
            await deleteBucketKey(bucket.id, key.id);
            keys = keys.filter((entry) => entry.id !== key.id);
        } catch (e) {
            error = e instanceof Error ? e.message : "Failed to delete access key";
        }
    }

    async function saveSettings() {
        saving = true;
        saved = false;
        error = null;
        try {
            onUpdated(
                await updateBucket(bucket.id, {
                    exposure,
                    ...(quotaGib && { quota_max_size: Math.round(Number(quotaGib) * BYTES_PER_GIB) }),
                    ...(maxObjects && { quota_max_objects: Number(maxObjects) }),
                }),
            );
            saved = true;
        } catch (e) {
            error = e instanceof Error ? e.message : "Failed to update bucket";
        } finally {
            saving = false;
        }
    }

    $effect(() => {
        if (auth.user) untrack(loadKeys);
    });
</script>

<div class="cx-sections">
{#if error}<p class="cx-hint cx-hint--error">{error}</p>{/if}

<section class="cx-section" aria-labelledby="bs-keys">
    <div class="cx-section__head"><div><h2 id="bs-keys">Access keys</h2><p>Keys grant S3 access to this bucket.</p></div></div>
    {#if keys.length === 0}
        <p class="cx-hint cx-surface" style="text-align: center">No access keys yet.</p>
    {:else}
        <div class="cx-table-frame">
            <table class="cx-table cx-data-table">
                <thead><tr><th>Name</th><th>Key ID</th><th>Permissions</th><th>Expires</th><th><span class="db-sr-only">Actions</span></th></tr></thead>
                <tbody>
                    {#each keys as key (key.id)}
                        <tr>
                            <td>{key.name}</td>
                            <td class="cx-num">{key.garage_key_id}</td>
                            <td class="cx-soft">{key.permissions}</td>
                            <td class="cx-soft">{key.expires_at ? key.expires_at.slice(0, 10) : "Never"}</td>
                            <td>
                                <div class="db-actions" style="justify-content: flex-end">
                                    <button class="cx-icon-btn cx-icon-btn--sm nd-danger" type="button" aria-label="Delete {key.name}" title="Delete" onclick={() => removeKey(key)}>
                                        <Trash2 class="cx-i" aria-hidden="true" />
                                    </button>
                                </div>
                            </td>
                        </tr>
                    {/each}
                </tbody>
            </table>
        </div>
    {/if}

    {#if createdKey}
        <div class="bk-secret">
            <p style="margin: 0; font-weight: 500">Secret access key created</p>
            <p class="cx-mono" style="margin: 0; font-size: 12px; word-break: break-all">{createdKey.secret_access_key}</p>
            <p class="cx-hint cx-hint--error">This will not be shown again, copy it now.</p>
            <button class="cx-btn cx-btn--secondary cx-btn--sm" type="button" style="justify-self: start" onclick={() => clipboard.copy(createdKey?.secret_access_key ?? "", "bucket-secret")}>
                {clipboard.copiedKey === "bucket-secret" ? "Copied" : "Copy"}
            </button>
        </div>
    {/if}

    <form
        class="cx-form"
        onsubmit={(event) => {
            event.preventDefault();
            createKey();
        }}
    >
        <div class="cx-form__row">
            <div><label for="bs-key-name">New key</label><p>The expiry date is optional.</p></div>
            <div class="cx-form__fields">
                <input class="cx-control" id="bs-key-name" placeholder="Key name" autocomplete="off" bind:value={newKeyName} />
                <DateInput class="cx-control" aria-label="Expiry date (optional)" bind:value={newKeyExpiry} />
            </div>
        </div>
        <div class="cx-form__foot">
            <p>The secret is shown once, right after the key is created.</p>
            <button class="cx-btn cx-btn--primary cx-btn--sm" type="submit" disabled={creating || !newKeyName} aria-busy={creating}>
                {creating ? "Creating" : "Create key"}
            </button>
        </div>
    </form>
</section>

<section class="cx-section" aria-labelledby="bs-config">
    <div class="cx-section__head"><div><h2 id="bs-config">Configuration</h2><p>Exposure and storage limits.</p></div></div>
    <form
        class="cx-form"
        onsubmit={(event) => {
            event.preventDefault();
            saveSettings();
        }}
    >
        <div class="cx-form__row">
            <div><label for="bs-exposure">Exposure</label><p>Who can reach the S3 endpoint.</p></div>
            <div class="cx-form__fields">
                <Select class="cx-control" id="bs-exposure" bind:value={exposure} options={EXPOSURES} />
            </div>
        </div>
        <div class="cx-form__row">
            <div><label for="bs-quota">Size quota (GiB)</label><p>Maximum total size of all objects.</p></div>
            <div class="cx-form__fields">
                <NumberInput class="cx-control" id="bs-quota" min={0} step="any" placeholder="Unlimited" bind:value={quotaGib} />
            </div>
        </div>
        <div class="cx-form__row">
            <div><label for="bs-objects">Object quota</label><p>Maximum number of objects.</p></div>
            <div class="cx-form__fields">
                <NumberInput class="cx-control" id="bs-objects" min={0} step={1} placeholder="Unlimited" bind:value={maxObjects} />
            </div>
        </div>
        <div class="cx-form__foot">
            <p>{saved ? "Saved" : "Quotas cannot be reset to unlimited once set."}</p>
            <button class="cx-btn cx-btn--primary cx-btn--sm" type="submit" disabled={saving} aria-busy={saving}>
                {saving ? "Saving" : "Save settings"}
            </button>
        </div>
    </form>
</section>
</div>

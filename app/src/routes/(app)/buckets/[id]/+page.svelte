<script lang="ts">
    import { untrack } from "svelte";
    import { Archive, Download, File, Folder, FolderOpen, Trash2, Upload } from "@lucide/svelte";
    import { page } from "$app/state";
    import { auth } from "$lib/auth/store.svelte";
    import {
        deleteBucketObject,
        getBucket,
        listBucketObjects,
        presignObjectDownload,
        presignObjectUpload,
        uploadObjectToPresignedUrl,
        type Bucket,
        type ObjectEntry,
    } from "$lib/api/resource-groups";
    import ScopeBackup from "$lib/components/settings/scope-backup.svelte";
    import EmptyState from "$lib/components/design-system/empty-state.svelte";
    import PageTabs from "$lib/components/design-system/page-tabs.svelte";
    import SummaryStrip from "$lib/components/design-system/summary-strip.svelte";
    import ServiceIcon from "$lib/components/shell/service-icon.svelte";
    import WorkloadHero, { type MetaItem } from "$lib/components/workload/workload-hero.svelte";
    import BucketIntegrationTab from "$lib/components/resource-group/bucket-integration-tab.svelte";
    import BucketSettingsTab from "$lib/components/resource-group/bucket-settings-tab.svelte";
    import { breadcrumb } from "$lib/components/shell/breadcrumb.svelte";
    import { formatBytes } from "$lib/utils/format";
    import { folderName, objectName, prefixCrumbs } from "$lib/utils/bucket-objects";

    type Tab = "objects" | "integration" | "settings";

    const TABS: { id: Tab; label: string }[] = [
        { id: "objects", label: "Objects" },
        { id: "integration", label: "Integration" },
        { id: "settings", label: "Settings" },
    ];

    const SKELETON_ROWS = 3;

    const bucketId: string = page.params.id ?? "";

    const requestedTab = page.url.searchParams.get("tab");

    let tab = $state<Tab>(TABS.find((entry) => entry.id === requestedTab)?.id ?? "objects");
    let bucket = $state<Bucket | null>(null);
    let objects = $state<ObjectEntry[]>([]);
    let folders = $state<string[]>([]);
    let currentPrefix = $state("");
    let loading = $state(true);
    let error = $state<string | null>(null);
    let uploading = $state(false);
    let fileInput = $state<HTMLInputElement | null>(null);
    let scopeBackup = $state<ScopeBackup | null>(null);

    const crumbs = $derived(prefixCrumbs(currentPrefix));
    const empty = $derived(folders.length === 0 && objects.length === 0);
    const meta = $derived<MetaItem[]>([
        { label: "Alias", text: bucket?.global_alias ?? "" },
        ...(bucket?.resource_group_id
            ? [{ label: "Group", text: bucket.resource_group_id.slice(0, 8), href: `/resource-groups/${bucket.resource_group_id}` }]
            : []),
    ]);
    const summary = $derived([
        { label: "Exposure", value: bucket?.exposure ?? "", detail: "" },
        { label: "Size quota", value: bucket?.quota_max_size ? formatBytes(bucket.quota_max_size) : "Unlimited", detail: "" },
        { label: "Object quota", value: bucket?.quota_max_objects ?? "Unlimited", detail: "" },
    ]);

    async function loadObjects() {
        const result = await listBucketObjects(bucketId, currentPrefix);
        objects = result.objects;
        folders = result.folders;
    }

    async function load() {
        try {
            await Promise.all([getBucket(bucketId).then((loaded) => (bucket = loaded)), loadObjects()]);
        } catch (e) {
            error = e instanceof Error ? e.message : "Failed to load bucket";
        } finally {
            loading = false;
        }
    }

    function openFolder(prefix: string) {
        currentPrefix = prefix;
        loadObjects().catch((e) => (error = e instanceof Error ? e.message : "Failed to load objects"));
    }

    async function handleUpload(event: Event) {
        const file = (event.target as HTMLInputElement).files?.[0];
        if (!auth.user || !file) return;
        uploading = true;
        error = null;
        try {
            const presigned = await presignObjectUpload(bucketId, `${currentPrefix}${file.name}`);
            await uploadObjectToPresignedUrl(presigned.url, file);
            await loadObjects();
        } catch (e) {
            error = e instanceof Error ? e.message : "Failed to upload file";
        } finally {
            uploading = false;
            if (fileInput) fileInput.value = "";
        }
    }

    async function handleDownload(key: string) {
        try {
            window.open((await presignObjectDownload(bucketId, key)).url, "_blank");
        } catch (e) {
            error = e instanceof Error ? e.message : "Failed to download file";
        }
    }

    async function handleDelete(key: string) {
        if (!confirm(`Delete ${objectName(key)}?`)) return;
        try {
            await deleteBucketObject(bucketId, key);
            objects = objects.filter((object) => object.key !== key);
        } catch (e) {
            error = e instanceof Error ? e.message : "Failed to delete object";
        }
    }

    $effect(() => {
        if (auth.user) untrack(load);
    });

    $effect(() => {
        breadcrumb.set(bucket?.name ?? bucketId.slice(0, 8));
        return () => breadcrumb.set(null);
    });
</script>

<ScopeBackup bind:this={scopeBackup} />

<div class="db-content">
    {#if loading}
        <div class="db-skeleton sv-skeleton" aria-hidden="true"></div>
    {:else if !bucket}
        <p class="cx-hint cx-hint--error">{error ?? "Bucket not found"}</p>
    {:else}
        <WorkloadHero kind="Bucket" title={bucket.name} id={bucket.id} status={bucket.status} {meta}>
            {#snippet lead()}
                <ServiceIcon name="object-storage" plain />
            {/snippet}
            {#snippet actions()}
                <input bind:this={fileInput} type="file" class="db-sr-only" aria-label="Choose a file to upload" onchange={handleUpload} />
                <button class="cx-btn cx-btn--secondary cx-btn--sm" type="button" onclick={() => scopeBackup?.open("bucket", bucket!.id, bucket!.name)}>
                    <Archive class="cx-i" aria-hidden="true" />
                    Back up
                </button>
                <button class="cx-btn cx-btn--primary cx-btn--sm" type="button" disabled={uploading} aria-busy={uploading} onclick={() => fileInput?.click()}>
                    <Upload class="cx-i" aria-hidden="true" />
                    {uploading ? "Uploading" : "Upload file"}
                </button>
            {/snippet}
            <PageTabs tabs={TABS} active={tab} label="Bucket sections" onselect={(id) => (tab = id)} />
        </WorkloadHero>

        {#if error}<p class="cx-hint cx-hint--error">{error}</p>{/if}

        {#if tab === "integration"}
            <BucketIntegrationTab {bucket} />
        {:else if tab === "settings"}
            <BucketSettingsTab {bucket} onUpdated={(updated) => (bucket = updated)} />
        {:else}
        <SummaryStrip items={summary} label="Bucket summary" />
        <section class="cx-section" aria-label="Objects">
            <nav class="bk-crumbs" style="margin-bottom: 0" aria-label="Folder path">
                <button class="bk-crumb" type="button" onclick={() => openFolder("")}>{bucket.name}</button>
                {#each crumbs as crumb (crumb.prefix)}
                    <span class="bk-crumbs__separator">/</span>
                    <button class="bk-crumb" type="button" onclick={() => openFolder(crumb.prefix)}>{crumb.name}</button>
                {/each}
            </nav>

            {#if empty}
                <EmptyState icon={FolderOpen} title="This folder is empty" description="Upload a file to add the first object here." />
            {:else}
                <div class="cx-table-frame">
                    <table class="cx-table cx-data-table">
                        <thead><tr><th>Name</th><th>Size</th><th>Last modified</th><th><span class="db-sr-only">Actions</span></th></tr></thead>
                        <tbody>
                            {#each folders as folder (folder)}
                                <tr class="nl-row">
                                    <td>
                                        <div class="rs-name">
                                            <span class="cx-tile-plain nl-tile" aria-hidden="true"><Folder class="cx-i" /></span>
                                            <button class="rs-link" type="button" onclick={() => openFolder(folder)}>{folderName(folder)}</button>
                                        </div>
                                    </td>
                                    <td class="cx-soft">&mdash;</td>
                                    <td class="cx-soft">&mdash;</td>
                                    <td></td>
                                </tr>
                            {/each}
                            {#each objects as object (object.key)}
                                <tr>
                                    <td>
                                        <div class="rs-name">
                                            <span class="cx-tile-plain nl-tile" aria-hidden="true"><File class="cx-i" /></span>
                                            <span>{objectName(object.key)}</span>
                                        </div>
                                    </td>
                                    <td class="cx-num">{formatBytes(object.size)}</td>
                                    <td class="cx-num">{object.last_modified}</td>
                                    <td>
                                        <div class="db-actions" style="justify-content: flex-end">
                                            <button class="cx-icon-btn cx-icon-btn--sm" type="button" aria-label="Download {objectName(object.key)}" title="Download" onclick={() => handleDownload(object.key)}>
                                                <Download class="cx-i" aria-hidden="true" />
                                            </button>
                                            <button class="cx-icon-btn cx-icon-btn--sm nd-danger" type="button" aria-label="Delete {objectName(object.key)}" title="Delete" onclick={() => handleDelete(object.key)}>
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
        </section>
        {/if}
    {/if}
</div>

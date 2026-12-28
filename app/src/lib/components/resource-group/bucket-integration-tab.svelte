<script lang="ts">
    import { onMount } from "svelte";
    import { getDnsZone } from "$lib/api/ingress";
    import type { Bucket } from "$lib/api/resource-groups";
    import PageTabs from "$lib/components/design-system/page-tabs.svelte";
    import { bucketEndpoint, bucketSnippets } from "$lib/utils/bucket-snippets";
    import CodeBlock from "./code-block.svelte";

    let { bucket }: { bucket: Bucket } = $props();

    let active = $state("aws-cli");
    let storageHost = $state("s3.<zone>");
    let zoneError = $state<string | null>(null);

    onMount(async () => {
        try {
            storageHost = (await getDnsZone()).storage_host;
        } catch (e) {
            zoneError = e instanceof Error ? e.message : "Failed to load the platform zone";
        }
    });

    const snippets = $derived(bucketSnippets(bucket, storageHost));
    const current = $derived(snippets.find((snippet) => snippet.id === active) ?? snippets[0]);
    const endpoint = $derived(bucketEndpoint(bucket, storageHost));
</script>

<div class="cx-sections">
<section class="cx-section" aria-labelledby="bi-endpoint">
    <div class="cx-section__head"><div>
        <h2 id="bi-endpoint">Endpoint</h2>
        <p>
            {bucket.exposure === "external"
                ? "Public S3 endpoint for this bucket."
                : "Reachable from workloads inside the resource group. Set exposure to external in Settings for public access."}
        </p>
    </div></div>
    <p class="cx-mono cx-surface" style="margin: 0; word-break: break-all">{endpoint}</p>
    {#if zoneError && bucket.exposure === "external"}<p class="cx-hint cx-hint--error">{zoneError}</p>{/if}
    <p class="cx-hint">Create an access key in Settings and replace the placeholders below.</p>
</section>

<PageTabs tabs={snippets} {active} label="Integration examples" onselect={(id) => (active = id)} />

{#key current.id}
    <CodeBlock filename={current.filename} tag={current.tag} language={current.language} code={current.code} />
{/key}
</div>

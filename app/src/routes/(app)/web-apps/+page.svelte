<script lang="ts">
    import { AppWindow } from "@lucide/svelte";
    import ResourceOverview from "$lib/components/dashboard/resource-overview.svelte";
    import { loadSites } from "$lib/utils/global-resources";
</script>

<ResourceOverview
    title="Web apps"
    description="Sites built and hosted across all resource groups."
    emptyTitle="No web apps yet."
    emptyText="Web apps live inside a resource group and deploy from a Git repository."
    service="web-apps"
    icon={AppWindow}
    load={loadSites}
/>

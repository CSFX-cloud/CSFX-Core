<script lang="ts">
    import { Layers } from "@lucide/svelte";
    import ResourceOverview from "$lib/components/dashboard/resource-overview.svelte";
    import { loadAllResources } from "$lib/utils/global-resources";
</script>

<ResourceOverview
    title="All resources"
    description="Every resource across all resource groups."
    emptyTitle="No resources yet."
    emptyText="Resources live inside a resource group and join its private network."
    service="virtual-machines"
    icon={Layers}
    load={loadAllResources}
/>

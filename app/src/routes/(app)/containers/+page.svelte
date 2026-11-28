<script lang="ts">
    import { Box } from "@lucide/svelte";
    import WorkloadOverview from "$lib/components/dashboard/workload-overview.svelte";
</script>

<WorkloadOverview
    runtime="container"
    title="Containers"
    description="Containers across all resource groups."
    emptyTitle="No containers yet."
    emptyText="Containers live inside a resource group and join its private network."
    service="docker-containers"
    icon={Box}
/>

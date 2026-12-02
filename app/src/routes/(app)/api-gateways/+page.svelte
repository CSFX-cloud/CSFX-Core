<script lang="ts">
    import { Route } from "@lucide/svelte";
    import ResourceOverview from "$lib/components/dashboard/resource-overview.svelte";
    import { loadGateways } from "$lib/utils/global-resources";
</script>

<ResourceOverview
    title="API gateway"
    description="Gateways across all resource groups."
    emptyTitle="No API gateways yet."
    emptyText="Gateways live inside a resource group and publish services under local or public domains."
    service="api-gateway"
    icon={Route}
    load={loadGateways}
/>

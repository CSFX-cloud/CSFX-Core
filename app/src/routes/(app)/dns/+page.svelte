<script lang="ts">
    import { Globe } from "@lucide/svelte";
    import ResourceOverview from "$lib/components/dashboard/resource-overview.svelte";
    import { loadDnsRecords } from "$lib/utils/global-resources";
</script>

<ResourceOverview
    title="DNS"
    description="DNS records across all resource groups."
    emptyTitle="No DNS records yet."
    emptyText="DNS records are managed per resource group, next to its API gateway."
    service="dns"
    icon={Globe}
    load={loadDnsRecords}
/>

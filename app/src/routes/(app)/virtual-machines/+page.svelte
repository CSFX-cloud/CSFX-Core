<script lang="ts">
    import { Cpu } from "@lucide/svelte";
    import WorkloadOverview from "$lib/components/dashboard/workload-overview.svelte";
</script>

<WorkloadOverview
    runtime="vm"
    title="Virtual machines"
    description="Virtual machines across all resource groups."
    emptyTitle="No virtual machines yet."
    emptyText="Virtual machines live inside a resource group and boot from an ISO image."
    service="virtual-machines"
    icon={Cpu}
/>

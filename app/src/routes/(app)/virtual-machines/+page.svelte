<script lang="ts">
    import AllResourcesPage from "$lib/components/all-resources/all-resources-page.svelte";
    import { RESOURCE_SCOPES } from "$lib/components/all-resources/resource-scopes";
</script>

<AllResourcesPage scope={RESOURCE_SCOPES.virtualMachines} />

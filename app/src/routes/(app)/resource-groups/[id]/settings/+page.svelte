<script lang="ts">
    import { onMount } from "svelte";
    import { goto } from "$app/navigation";
    import { page } from "$app/state";

    onMount(() => {
        goto(`/resource-groups/${page.params.id}/settings/general`, { replaceState: true });
    });
</script>

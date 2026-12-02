<script lang="ts">
    const INITIALS_LENGTH = 2;

    let { name }: { name?: string } = $props();
</script>

<td>
    {#if name}
        <span class="rg-own"><i>{name.slice(0, INITIALS_LENGTH).toUpperCase()}</i>{name}</span>
    {:else}
        <span class="cx-soft">&mdash;</span>
    {/if}
</td>

<script lang="ts">
    import type { Snippet } from "svelte";
    import CopyableId from "$lib/components/design-system/copyable-id.svelte";
    import PageHeader from "$lib/components/design-system/page-header.svelte";
    import StatusIndicator from "$lib/components/design-system/status-indicator.svelte";
    import { statusLabel } from "$lib/utils/tone";

    export interface MetaItem {
        label: string;
        text: string;
        href?: string;
        newline?: boolean;
    }

    type Props = {
        kind: string;
        title: string;
        status: string;
        statusText?: string;
        id?: string;
        reason?: string | null;
        meta: MetaItem[];
        lead: Snippet;
        actions: Snippet;
        children?: Snippet;
    };

    let { kind, title, status: state, statusText, id, reason, meta: items, lead, actions, children }: Props = $props();
</script>

<PageHeader {kind} {title} icon={lead} {actions}>
    {#snippet status()}
        <StatusIndicator status={state} label={statusText ?? statusLabel(state)} title={reason ?? undefined} />
    {/snippet}
    {#snippet meta()}
        {#if id}<CopyableId {id} />{/if}
        {#each items as item (item.label)}
            {#if item.newline}<span class="cx-page-header__break"></span>{/if}
            <span>{item.label} <b>{#if item.href}<a href={item.href}>{item.text}</a>{:else}{item.text}{/if}</b></span>
        {/each}
    {/snippet}
    {#if reason}<p class="cx-hint cx-hint--error rd-reason">{reason}</p>{/if}
    {@render children?.()}
</PageHeader>

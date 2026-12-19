<script lang="ts">
    import { X } from "@lucide/svelte";
    import type { Span } from "$lib/api/telemetry";
    import CopyableId from "$lib/components/design-system/copyable-id.svelte";
    import StatusIndicator from "$lib/components/design-system/status-indicator.svelte";
    import { attributeRows, formatDuration, isRedacted, spanOperation } from "$lib/utils/telemetry";

    const INDENT_PX = 14;

    let { span, onclose }: { span: Span; onclose: () => void } = $props();

    const rows = $derived(attributeRows(span.attributes));
</script>

<aside class="tl-span-detail" aria-label="Span details">
    <div class="cx-section__head">
        <div>
            <h2>{span.name}</h2>
            <p><CopyableId id={span.span_id} label="Copy span ID" /></p>
        </div>
        <button class="cx-icon-btn cx-icon-btn--sm" type="button" aria-label="Close span" onclick={onclose}>
            <X class="cx-i" aria-hidden="true" />
        </button>
    </div>
    <dl class="nd-kv">
        <div><dt>Status</dt><dd><StatusIndicator tone={span.error ? "danger" : "success"} label={span.error ? "Error" : "OK"} /></dd></div>
        <div><dt>Operation</dt><dd class="mono">{spanOperation(span)}</dd></div>
        <div><dt>Service</dt><dd>{span.service}</dd></div>
        <div><dt>Kind</dt><dd>{span.kind}</dd></div>
        <div><dt>Start</dt><dd class="mono">+{formatDuration(span.offset_ms)}</dd></div>
        <div><dt>Duration</dt><dd class="mono">{formatDuration(span.duration_ms)}</dd></div>
    </dl>
    {#if rows.length}
        <h3>Attributes</h3>
        <dl class="tl-attributes">
            {#each rows as row (row.key)}
                <div style="padding-left: {row.depth * INDENT_PX}px">
                    <dt>{row.label}</dt>
                    {#if row.value !== null}<dd class:tl-redacted={isRedacted(row.value)}>{row.value}</dd>{/if}
                </div>
            {/each}
        </dl>
    {/if}
</aside>

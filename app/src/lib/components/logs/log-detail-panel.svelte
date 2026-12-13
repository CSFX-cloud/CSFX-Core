<script lang="ts">
    import { Check, Copy, X } from "@lucide/svelte";
    import type { LogEntry } from "$lib/api/logs";
    import StatusIndicator from "$lib/components/design-system/status-indicator.svelte";
    import { createClipboard } from "$lib/utils/clipboard.svelte";
    import { describeAction, levelMeta } from "$lib/utils/logs";
    import { statusLabel } from "$lib/utils/tone";

    type Props = {
        entry: LogEntry;
        nodeLabel: (id: string | null) => string;
        actorLabel: (id: string | null) => string;
        onclose: () => void;
    };

    let { entry, nodeLabel, actorLabel, onclose }: Props = $props();

    const meta = $derived(levelMeta(entry.level));
    const rows = $derived(
        [
            ["Service", entry.service],
            ["Category", entry.classification],
            ["Node", entry.agent_id ? nodeLabel(entry.agent_id) : null],
            ["User", entry.actor_user_id ? actorLabel(entry.actor_user_id) : null],
            ["Action", entry.action],
            ["Resource", entry.target_type],
            ["Target", entry.target_id && entry.target_id !== "-" ? entry.target_id : null],
            ["Workload", entry.workload_id],
            ["Occurrences", entry.occurrences > 1 ? String(entry.occurrences) : null],
            ["Last seen", entry.occurrences > 1 ? new Date(entry.last_seen_at).toLocaleString() : null],
        ].filter((row): row is [string, string] => row[1] !== null && row[1] !== undefined),
    );
    const fieldRows = $derived(Object.entries(entry.fields ?? {}));
    const description = $derived(entry.kind === "user" ? `${actorLabel(entry.actor_user_id)} ${describeAction(entry)}` : entry.message);

    const clipboard = createClipboard();
    const copied = $derived(clipboard.copiedKey === entry.cef);
</script>

<aside class="cx-surface db-rail-detail db-rail-detail--sticky" aria-label="Log entry">
    <div class="cx-section">
        <div class="cx-section__head">
            <div>
                <h2>Log entry</h2>
                <p>{new Date(entry.created_at).toLocaleString()}</p>
            </div>
            <button class="cx-icon-btn" type="button" aria-label="Close" onclick={onclose}>
                <X class="cx-i" aria-hidden="true" />
            </button>
        </div>
        <p class="lg-detail__text">{description}</p>
        <dl class="nd-kv">
            <div><dt>Severity</dt><dd><StatusIndicator tone={meta.tone} label={meta.label} /></dd></div>
            {#each rows as [label, value] (label)}
                <div><dt>{label}</dt><dd>{value}</dd></div>
            {/each}
            {#each fieldRows as [key, value] (key)}
                <div><dt>{statusLabel(key)}</dt><dd class="mono">{String(value)}</dd></div>
            {/each}
        </dl>
    </div>

    <div class="cx-section">
        <div class="cx-section__head">
            <div><h2>CEF log</h2></div>
            <button class="cx-icon-btn" type="button" aria-label={copied ? "Copied" : "Copy CEF log"} onclick={() => clipboard.copy(entry.cef, entry.cef)}>
                {#if copied}<Check class="cx-i" aria-hidden="true" />{:else}<Copy class="cx-i" aria-hidden="true" />{/if}
            </button>
        </div>
        <pre class="lg-detail__raw">{entry.cef}</pre>
    </div>
</aside>

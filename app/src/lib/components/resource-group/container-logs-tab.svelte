<script lang="ts">
    import { saveBlob } from "$lib/utils/download";
    import { onMount, tick } from "svelte";
    import { Download, FileText, Search } from "@lucide/svelte";
    import { streamWorkloadLogs } from "$lib/api/resource-groups";

    let { workloadId, running }: { workloadId: string; running: boolean } = $props();

    let lines = $state<string[]>([]);
    let error = $state<string | null>(null);
    let filter = $state("");
    let follow = $state(true);
    let terminal = $state<HTMLDivElement | null>(null);

    const visible = $derived(filter.trim() ? lines.filter((line) => line.toLowerCase().includes(filter.trim().toLowerCase())) : lines);

    async function stream(signal: AbortSignal) {
        const decoder = new TextDecoder();
        try {
            const reader = (await streamWorkloadLogs(workloadId, signal)).getReader();
            while (true) {
                const { done, value } = await reader.read();
                if (done) break;
                const chunk = decoder.decode(value, { stream: true });
                if (chunk) lines = [...lines, ...chunk.split("\n").filter((line) => line.length > 0)];
            }
        } catch (e) {
            if (e instanceof Error && e.name !== "AbortError") error = e.message;
        }
    }

    function tone(line: string): string {
        const lowered = line.toLowerCase();
        if (/\b(error|fatal|panic)\b/.test(lowered)) return "color: var(--danger)";
        return /\b(warn|warning)\b/.test(lowered) ? "color: var(--warning)" : "";
    }

    function download() {
        saveBlob(new Blob([lines.join("\n")], { type: "text/plain" }), `${workloadId.slice(0, 8)}-logs.txt`);
    }

    $effect(() => {
        visible.length;
        if (follow && terminal) tick().then(() => terminal && (terminal.scrollTop = terminal.scrollHeight));
    });

    onMount(() => {
        const controller = new AbortController();
        stream(controller.signal);
        return () => controller.abort();
    });
</script>

<section aria-label="Logs" style="display: grid; gap: 12px">
    <div class="cx-toolbar">
        <label class="cx-search-field">
            <Search class="cx-i" aria-hidden="true" />
            <input type="search" placeholder="Filter log lines" aria-label="Filter log lines" bind:value={filter} />
        </label>
        <div class="cx-segmented" role="group" aria-label="Log options">
            <button type="button" aria-pressed={follow} onclick={() => (follow = !follow)}>Follow</button>
        </div>
        <button class="cx-icon-btn cx-toolbar__icon" type="button" aria-label="Download logs" title="Download logs" disabled={lines.length === 0} onclick={download}>
            <Download class="cx-i" aria-hidden="true" />
        </button>
    </div>
    <div class="term" role="log" aria-label="Container output" bind:this={terminal}>
        {#if !running}
            <div class="term__note"><FileText class="cx-i" aria-hidden="true" />The container is stopped. Showing output from its last run.</div>
        {/if}
        {#if error}<div class="term__line" style="color: var(--danger)">{error}</div>{/if}
        {#each visible as line, index (index)}
            <div class="term__line" style={tone(line)}>{line}</div>
        {/each}
        {#if running}<div class="term__line"><span class="term__cursor"></span></div>{/if}
    </div>
</section>

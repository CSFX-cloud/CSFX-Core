<script lang="ts">
    type Props = {
        value: string;
        label: string;
        highlight: (code: string) => string;
        placeholder?: string;
        indent?: string;
    };

    let { value = $bindable(), label, highlight, placeholder = "", indent = "    " }: Props = $props();

    const hintId = $props.id();

    let gutter = $state<HTMLDivElement | null>(null);
    let layer = $state<HTMLPreElement | null>(null);
    let textarea = $state<HTMLTextAreaElement | null>(null);

    const lineCount = $derived(value.split("\n").length);
    const highlighted = $derived(highlight(value));

    function syncScroll() {
        if (!textarea) return;
        if (gutter) gutter.scrollTop = textarea.scrollTop;
        if (layer) {
            layer.scrollTop = textarea.scrollTop;
            layer.scrollLeft = textarea.scrollLeft;
        }
    }

    function insert(event: KeyboardEvent, text: string) {
        event.preventDefault();
        document.execCommand("insertText", false, text);
    }

    function indentCode(event: KeyboardEvent) {
        if (!textarea || event.shiftKey || event.ctrlKey || event.metaKey || event.altKey || event.isComposing) return;
        if (event.key === "Tab") insert(event, indent);
        if (event.key !== "Enter") return;
        const before = value.slice(0, textarea.selectionStart);
        const line = before.slice(before.lastIndexOf("\n") + 1);
        insert(event, `\n${line.match(/^[ \t]*/)?.[0] ?? ""}`);
    }
</script>

<div class="cp-code">
    <div class="cp-code__nums" bind:this={gutter} aria-hidden="true">
        {#each { length: lineCount } as _, index (index)}<div>{index + 1}</div>{/each}
    </div>
    <pre class="cp-code__layer" bind:this={layer}>{@html highlighted}</pre>
    <textarea
        class="cp-code__input"
        aria-label={label}
        aria-describedby={hintId}
        spellcheck="false"
        autocapitalize="off"
        {placeholder}
        bind:this={textarea}
        onscroll={syncScroll}
        onkeydown={indentCode}
        bind:value
    ></textarea>
    <span class="db-sr-only" id={hintId}>Tab indents, Shift and Tab leaves the editor.</span>
</div>

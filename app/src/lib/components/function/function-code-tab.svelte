<script lang="ts">
    import { untrack } from "svelte";
    import { FilePlus, Rocket, Trash2 } from "@lucide/svelte";
    import { beforeNavigate } from "$app/navigation";
    import { auth } from "$lib/auth/store.svelte";
    import { deployFunction, getFunctionSource, type ServerlessFunction, type SourceChanges, type SourceFile } from "$lib/api/functions";
    import CodeEditor from "$lib/components/design-system/code-editor.svelte";
    import { highlightCode, languageOf } from "$lib/utils/code-highlight";
    import { sourceChanges, starterFile } from "$lib/utils/functions";

    let { rgId, fn, onChanged }: { rgId: string; fn: ServerlessFunction; onChanged: () => Promise<unknown> } = $props();

    let baseVersion = $state<string | null>(null);
    let stored = $state.raw<SourceFile[]>([]);
    let opened = $state.raw<SourceFile[]>([]);
    let files = $state<SourceFile[]>([]);
    let otherFiles = $state(0);
    let selected = $state("");
    let newPath = $state("");
    let ready = $state(false);
    let busy = $state(false);
    let deployed = $state(false);
    let error = $state<string | null>(null);

    const current = $derived(files.find((file) => file.path === selected));
    const changes = $derived(sourceChanges(baseVersion, stored, files));
    const dirty = $derived(hasChanges(changes));
    const edited = $derived(hasChanges(sourceChanges(baseVersion, opened, files)));
    const outdated = $derived(ready && baseVersion !== fn.current_version_id);
    const status = $derived(outdated && edited ? "Another version is active now." : deployed ? "Deployed. Try it in the Test tab." : dirty ? "Not deployed yet." : "");
    const canAdd = $derived(newPath.trim() !== "" && !files.some((file) => file.path === newPath.trim()));

    function hasChanges({ files, removed }: SourceChanges): boolean {
        return files.length > 0 || removed.length > 0;
    }

    function show(next: SourceFile[], preferred: string) {
        files = next.map((file) => ({ ...file }));
        selected = files.some((file) => file.path === preferred) ? preferred : (files[0]?.path ?? "");
    }

    function entryFile(candidates: SourceFile[]): string {
        const module = fn.handler?.slice(0, fn.handler.lastIndexOf(".")) ?? "";
        return candidates.find((file) => file.path.slice(0, file.path.lastIndexOf(".")) === module)?.path ?? "";
    }

    async function load() {
        const version = fn.current_version_id;
        error = null;
        try {
            const source = version ? await getFunctionSource(rgId, fn.id, version) : { files: [], other_files: 0 };
            stored = source.files;
            otherFiles = source.other_files;
            baseVersion = version;
            const next = version ? source.files : [starterFile(fn.runtime, fn.handler ?? "")];
            opened = next;
            show(next, selected || entryFile(next));
            ready = true;
        } catch (e) {
            error = e instanceof Error ? e.message : "Failed to load the code";
        }
    }

    async function deploy() {
        busy = true;
        error = null;
        try {
            const sent = $state.snapshot(files);
            const result = await deployFunction(rgId, fn.id, { source: $state.snapshot(changes) });
            stored = sent;
            opened = sent;
            baseVersion = result.current_version_id;
            deployed = true;
            await onChanged();
        } catch (e) {
            error = e instanceof Error ? e.message : "Failed to deploy";
        } finally {
            busy = false;
        }
    }

    function addFile() {
        if (!canAdd) return;
        const path = newPath.trim();
        files.push({ path, content: "" });
        selected = path;
        newPath = "";
    }

    function removeFile() {
        show(files.filter((file) => file.path !== selected), "");
    }

    $effect(() => {
        const version = fn.current_version_id;
        if (!auth.user) return;
        untrack(() => {
            if (!ready || (!edited && version !== baseVersion)) load();
        });
    });

    $effect(() => {
        if (dirty) deployed = false;
    });

    beforeNavigate((navigation) => {
        if (!edited || busy) return;
        if (navigation.type === "leave") navigation.cancel();
        else if (!confirm("Leave without deploying your changes?")) navigation.cancel();
    });
</script>

<section class="cx-section" aria-labelledby="fn-code">
    <div class="cx-section__head">
        <div><h2 id="fn-code">Code</h2><p>Runs <code>{fn.handler}</code>. Deploying creates a new version that takes over right away.</p></div>
    </div>
    {#if ready}
        <div class="cx-surface cp-editor">
            <div class="cp-editor__bar">
                <b>{selected || "No file"}</b>
                <div class="db-actions">
                    <button class="cx-btn cx-btn--ghost cx-btn--sm" type="button" disabled={!current} aria-label="Delete {selected}" onclick={removeFile}>
                        <Trash2 class="cx-i" aria-hidden="true" />
                        Delete file
                    </button>
                    <button class="cx-btn cx-btn--primary cx-btn--sm" type="button" disabled={busy || !dirty || files.length + otherFiles === 0} aria-busy={busy} onclick={deploy}>
                        <Rocket class="cx-i" aria-hidden="true" />
                        {busy ? "Deploying" : "Deploy"}
                    </button>
                </div>
            </div>
            <div class="fn-code">
                <div class="fn-code__files">
                    <nav aria-label="Files">
                        {#each files as file (file.path)}
                            <button type="button" aria-current={file.path === selected ? "true" : undefined} title={file.path} onclick={() => (selected = file.path)}>{file.path}</button>
                        {/each}
                    </nav>
                    <form
                        onsubmit={(event) => {
                            event.preventDefault();
                            addFile();
                        }}
                    >
                        <input class="cx-control cx-mono" aria-label="New file name" placeholder="lib/mail.js" autocomplete="off" bind:value={newPath} />
                        <button class="cx-icon-btn cx-toolbar__icon" type="submit" disabled={!canAdd} aria-label="Add file" title="Add file"><FilePlus class="cx-i" aria-hidden="true" /></button>
                    </form>
                    {#if otherFiles > 0}<p class="cx-hint">{otherFiles} more {otherFiles === 1 ? "file stays" : "files stay"} as they are, such as dependencies and binary files.</p>{/if}
                </div>
                {#if current}
                    {#key current.path}
                        <CodeEditor bind:value={current.content} label="Code of {current.path}" highlight={(code) => highlightCode(code, languageOf(current.path))} />
                    {/key}
                {:else}
                    <p class="cx-hint fn-code__empty">Add a file to start.</p>
                {/if}
            </div>
            {#if status}
                <div class="cx-form__foot" role="status">
                    <p>{status}</p>
                    {#if outdated && edited}<button class="cx-btn cx-btn--secondary cx-btn--sm" type="button" onclick={load}>Discard my changes and load it</button>{/if}
                </div>
            {/if}
        </div>
    {/if}
    {#if error}<p class="cx-hint cx-hint--error" role="alert">{error}</p>{/if}
</section>

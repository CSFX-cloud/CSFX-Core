<script lang="ts">
    import { Rocket, Undo2 } from "@lucide/svelte";
    import { auth } from "$lib/auth/store.svelte";
    import { deployFunction, listFunctionVersions, promoteFunctionVersion, type FunctionVersion, type ServerlessFunction } from "$lib/api/functions";
    import StatusIndicator from "$lib/components/design-system/status-indicator.svelte";
    import { formatBytes, formatUtc } from "$lib/utils/format";
    import { readBase64 } from "$lib/utils/functions";

    const MAX_ARCHIVE_BYTES = 10 * 1024 * 1024;

    let { rgId, fn, onChanged }: { rgId: string; fn: ServerlessFunction; onChanged: () => Promise<unknown> } = $props();

    let versions = $state<FunctionVersion[]>([]);
    let files = $state<FileList | null>(null);
    let image = $state("");
    let busy = $state(false);
    let error = $state<string | null>(null);

    const fromImage = $derived(fn.runtime === "image");
    const archive = $derived(files?.[0] ?? null);
    const ready = $derived(fromImage ? image.trim() !== "" : archive !== null);

    async function load() {
        try {
            versions = await listFunctionVersions(rgId, fn.id);
        } catch (e) {
            error = e instanceof Error ? e.message : "Failed to load versions";
        }
    }

    async function change(action: () => Promise<unknown>, failure: string) {
        busy = true;
        error = null;
        try {
            await action();
            await Promise.all([load(), onChanged()]);
        } catch (e) {
            error = e instanceof Error ? e.message : failure;
        } finally {
            busy = false;
        }
    }

    async function deploy() {
        if (fromImage) {
            await deployFunction(rgId, fn.id, { image: image.trim() });
            return;
        }
        if (!archive) return;
        if (archive.size > MAX_ARCHIVE_BYTES) throw new Error(`The archive is larger than ${formatBytes(MAX_ARCHIVE_BYTES)}`);
        await deployFunction(rgId, fn.id, { code_base64: await readBase64(archive) });
        files = null;
    }

    $effect(() => {
        if (auth.user) load();
    });
</script>

<div class="cx-sections">
    <section class="cx-section" aria-labelledby="fn-deploy">
        <div class="cx-section__head"><div><h2 id="fn-deploy">Deploy a version</h2><p>The new version takes over right away. The last ten versions are kept.</p></div></div>
        <form
            class="cx-form"
            onsubmit={(event) => {
                event.preventDefault();
                change(deploy, "Failed to deploy");
            }}
        >
            <div class="cx-form__row">
                {#if fromImage}
                    <div><label for="fn-image">Image</label><p>Serves HTTP on the port in the PORT variable.</p></div>
                    <div class="cx-form__fields">
                        <input class="cx-control cx-mono" id="fn-image" placeholder="registry.example.com/team/app:1.0" autocomplete="off" bind:value={image} />
                    </div>
                {:else}
                    <div><label for="fn-archive">Code</label><p>A ZIP archive with {fn.handler?.split(".")[0]} at the top level, dependencies included, up to 10 MB.</p></div>
                    <div class="cx-form__fields">
                        <input class="cx-control" id="fn-archive" type="file" accept=".zip,application/zip" bind:files />
                    </div>
                {/if}
            </div>
            <div class="cx-form__foot">
                <button class="cx-btn cx-btn--primary cx-btn--sm" type="submit" disabled={busy || !ready} aria-busy={busy}>
                    <Rocket class="cx-i" aria-hidden="true" />
                    {busy ? "Deploying" : "Deploy"}
                </button>
            </div>
        </form>
    </section>
    {#if error}<p class="cx-hint cx-hint--error" role="alert">{error}</p>{/if}
    <section class="cx-section" aria-labelledby="fn-versions">
        <div class="cx-section__head"><div><h2 id="fn-versions">Versions</h2></div></div>
        <div class="cx-table-frame">
            <table class="cx-table cx-data-table">
                <thead><tr><th>Version</th><th>Status</th><th>Source</th><th>Deployed (UTC)</th><th><span class="db-sr-only">Actions</span></th></tr></thead>
                <tbody>
                    {#each versions as version (version.id)}
                        <tr>
                            <td>{version.number}</td>
                            <td><StatusIndicator tone={version.active ? "success" : ""} label={version.active ? "Active" : "Inactive"} /></td>
                            <td class="cx-soft">{fromImage ? version.image : formatBytes(version.size_bytes)}</td>
                            <td class="cx-num">{formatUtc(version.created_at)}</td>
                            <td>
                                {#if !version.active}
                                    <button class="cx-btn cx-btn--secondary cx-btn--sm" type="button" disabled={busy} aria-label="Activate version {version.number}" onclick={() => change(() => promoteFunctionVersion(rgId, fn.id, version.id), "Failed to activate the version")}>
                                        <Undo2 class="cx-i" aria-hidden="true" />
                                        Activate
                                    </button>
                                {/if}
                            </td>
                        </tr>
                    {:else}
                        <tr><td colspan="5" class="cx-soft">No version deployed yet.</td></tr>
                    {/each}
                </tbody>
            </table>
        </div>
    </section>
</div>

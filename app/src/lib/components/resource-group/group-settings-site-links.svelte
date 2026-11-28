<script lang="ts">
    import { onMount } from "svelte";
    import { Plus, Trash2 } from "@lucide/svelte";
    import { createSiteLink, deleteSiteLink, getSiteLinkConfig, listSiteLinks, type ResourceGroup, type SiteLink } from "$lib/api/resource-groups";
    import CodeBlock from "$lib/components/resource-group/code-block.svelte";

    let { group }: { group: ResourceGroup } = $props();

    let links = $state<SiteLink[]>([]);
    let loading = $state(true);
    let busy = $state(false);
    let error = $state<string | null>(null);
    let name = $state("");
    let publicKey = $state("");
    let endpoint = $state("");
    let networks = $state("");
    let shownConfig = $state<{ link: SiteLink; text: string } | null>(null);

    const parsedNetworks = $derived(networks.split(/[\s,]+/).filter(Boolean));
    const canCreate = $derived(!busy && name.trim() !== "" && publicKey.trim() !== "" && parsedNetworks.length > 0);

    async function load() {
        try {
            links = await listSiteLinks(group.id);
            error = null;
        } catch (e) {
            error = e instanceof Error ? e.message : "Failed to load site links";
        } finally {
            loading = false;
        }
    }

    async function run(action: () => Promise<void>, failure: string) {
        busy = true;
        try {
            await action();
            await load();
        } catch (e) {
            error = e instanceof Error ? e.message : failure;
        } finally {
            busy = false;
        }
    }

    async function create() {
        let created: SiteLink | null = null;
        await run(async () => {
            created = await createSiteLink(group.id, {
                name: name.trim(),
                remote_public_key: publicKey.trim(),
                remote_endpoint: endpoint.trim() || undefined,
                remote_cidrs: parsedNetworks,
            });
            name = publicKey = endpoint = networks = "";
        }, "Failed to create site link");
        if (created) await showConfig(created);
    }

    async function showConfig(link: SiteLink) {
        try {
            shownConfig = { link, text: await getSiteLinkConfig(group.id, link.id) };
            error = null;
        } catch (e) {
            shownConfig = null;
            error = e instanceof Error ? e.message : "Failed to load the remote config";
        }
    }

    const remove = (link: SiteLink) =>
        run(async () => {
            await deleteSiteLink(group.id, link.id);
            if (shownConfig?.link.id === link.id) shownConfig = null;
        }, "Failed to delete site link");

    onMount(load);
</script>

<section class="cx-panel st-panel" aria-labelledby="gs-links">
    <div>
        <h3 id="gs-links">Connections</h3>
        <p>Each connection routes a remote network into {group.name} ({group.internal_cidr}) through the group's gateway node.</p>
    </div>
    {#if error}<p class="cx-hint cx-hint--error">{error}</p>{/if}
    {#if loading}
        <div class="db-skeleton-list" aria-hidden="true">
            {#each { length: 2 } as _, index (index)}<span class="db-skeleton db-skeleton--row"></span>{/each}
        </div>
    {:else if links.length === 0}
        <p class="cx-hint">No connections yet.</p>
    {:else}
        <div class="db-scroll">
            <table class="cx-table">
                <thead><tr><th>Name</th><th>Remote networks</th><th>Endpoint</th><th><span class="db-sr-only">Actions</span></th></tr></thead>
                <tbody>
                    {#each links as link (link.id)}
                        <tr>
                            <td>{link.name}</td>
                            <td class="cx-mono">{link.remote_cidrs.join(", ")}</td>
                            <td class="cx-mono cx-soft">{link.remote_endpoint ?? "—"}</td>
                            <td>
                                <div class="db-actions">
                                    <button class="cx-btn cx-btn--secondary cx-btn--sm" type="button" disabled={busy} onclick={() => showConfig(link)}>Remote config</button>
                                    <button class="cx-icon-btn cx-icon-btn--sm nd-danger" type="button" aria-label="Delete {link.name}" title="Delete" disabled={busy} onclick={() => remove(link)}>
                                        <Trash2 class="cx-i" aria-hidden="true" />
                                    </button>
                                </div>
                            </td>
                        </tr>
                    {/each}
                </tbody>
            </table>
        </div>
    {/if}
</section>

{#if shownConfig}
    <CodeBlock filename="{shownConfig.link.name}.conf" tag="WireGuard" language="ini" code={shownConfig.text} />
    <p class="cx-hint">Add this peer block to the WireGuard config on the remote gateway. Its own key pair stays on that gateway.</p>
{/if}

<section class="cx-panel st-panel" aria-labelledby="gs-new-link">
    <div><h3 id="gs-new-link">Add connection</h3><p>Paste the public key of the remote WireGuard gateway and the networks behind it.</p></div>
    <form
        class="rd-form"
        onsubmit={(event) => {
            event.preventDefault();
            create();
        }}
    >
        <div class="rd-row2">
            <div class="cx-field">
                <label class="cx-label" for="sl-name">Name</label>
                <input class="cx-input" id="sl-name" placeholder="office" autocomplete="off" bind:value={name} />
            </div>
            <div class="cx-field">
                <label class="cx-label" for="sl-endpoint">Remote endpoint (optional)</label>
                <input class="cx-input cx-mono" id="sl-endpoint" placeholder="203.0.113.7:51820" autocomplete="off" bind:value={endpoint} />
            </div>
        </div>
        <div class="cx-field">
            <label class="cx-label" for="sl-key">Remote public key</label>
            <input class="cx-input cx-mono" id="sl-key" autocomplete="off" bind:value={publicKey} />
        </div>
        <div class="cx-field">
            <label class="cx-label" for="sl-networks">Remote networks</label>
            <textarea class="rd-textarea" id="sl-networks" placeholder="192.168.10.0/24" aria-describedby="sl-networks-hint" bind:value={networks}></textarea>
            <p class="cx-hint" id="sl-networks-hint">One CIDR per line or separated by commas. Private ranges between /16 and /29 that do not overlap other groups.</p>
        </div>
        <div class="rd-form-foot">
            <span></span>
            <button class="cx-btn cx-btn--primary cx-btn--sm" type="submit" disabled={!canCreate}>
                <Plus class="cx-i" aria-hidden="true" />
                {busy ? "Working" : "Add connection"}
            </button>
        </div>
    </form>
</section>

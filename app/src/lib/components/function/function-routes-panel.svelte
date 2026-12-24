<script lang="ts">
    import { Plus, Trash2 } from "@lucide/svelte";
    import { auth } from "$lib/auth/store.svelte";
    import { createIngress, deleteIngress, listIngress, type Gateway, type IngressRoute } from "$lib/api/ingress";
    import { Select } from "$lib/components/ui/select";

    let { rgId, functionId, gateways }: { rgId: string; functionId: string; gateways: Gateway[] } = $props();

    let routes = $state<IngressRoute[]>([]);
    let hostname = $state("");
    let gatewayId = $state("");
    let authRequired = $state(false);
    let busy = $state(false);
    let error = $state<string | null>(null);

    const selectedGateway = $derived(gatewayId || gateways[0]?.id || "");

    async function load() {
        try {
            routes = (await listIngress(rgId)).filter((route) => route.function_id === functionId);
        } catch (e) {
            error = e instanceof Error ? e.message : "Failed to load addresses";
        }
    }

    async function change(action: () => Promise<unknown>, failure: string) {
        busy = true;
        error = null;
        try {
            await action();
            await load();
        } catch (e) {
            error = e instanceof Error ? e.message : failure;
        } finally {
            busy = false;
        }
    }

    async function publish() {
        await createIngress(rgId, { hostname: hostname.trim(), gateway_id: selectedGateway, function_id: functionId, tls: true, auth_required: authRequired });
        hostname = "";
    }

    function remove(route: IngressRoute) {
        if (confirm(`Remove ${route.hostname}?`)) change(() => deleteIngress(rgId, route.id), "Failed to remove the address");
    }

    $effect(() => {
        if (auth.user) load();
    });
</script>

<section class="cx-section" aria-labelledby="fn-routes">
    <div class="cx-section__head"><div><h2 id="fn-routes">HTTPS addresses</h2><p>Publishes the function through an API gateway of this resource group.</p></div></div>
    {#if gateways.length === 0}
        <p class="cx-hint">Create an <a class="cx-link" href="/resource-groups/{rgId}/add/gateway">API gateway</a> first.</p>
    {:else}
        <form
            class="cx-form"
            onsubmit={(event) => {
                event.preventDefault();
                change(publish, "Failed to publish the function");
            }}
        >
            <div class="cx-form__row">
                <div><label for="fn-hostname">Hostname</label><p>The domain has to point at the node that runs the gateway.</p></div>
                <div class="cx-form__fields"><input class="cx-control" id="fn-hostname" placeholder="api.example.com" autocomplete="off" required bind:value={hostname} /></div>
            </div>
            <div class="cx-form__row">
                <div><label for="fn-gateway">API gateway</label></div>
                <div class="cx-form__fields">
                    <Select class="cx-control" id="fn-gateway" value={selectedGateway} onchange={(id) => (gatewayId = id)} options={gateways.map((gateway) => ({ value: gateway.id, label: gateway.name }))} />
                </div>
            </div>
            <div class="cx-form__foot">
                <label class="cx-check"><input type="checkbox" bind:checked={authRequired} /> Require CSFX login</label>
                <button class="cx-btn cx-btn--primary cx-btn--sm" type="submit" disabled={busy || !hostname.trim()} aria-busy={busy}>
                    <Plus class="cx-i" aria-hidden="true" />
                    Publish
                </button>
            </div>
        </form>
    {/if}
    {#if error}<p class="cx-hint cx-hint--error" role="alert">{error}</p>{/if}
    <div class="cx-table-frame">
        <table class="cx-table cx-data-table">
            <thead><tr><th>Address</th><th>Access</th><th><span class="db-sr-only">Actions</span></th></tr></thead>
            <tbody>
                {#each routes as route (route.id)}
                    <tr>
                        <td><a class="cx-link" href="https://{route.hostname}" target="_blank" rel="noreferrer">{route.hostname}</a></td>
                        <td class="cx-soft">{route.auth_required ? "CSFX login" : "public"}</td>
                        <td>
                            <button class="cx-icon-btn cx-icon-btn--sm nd-danger" type="button" disabled={busy} aria-label="Remove {route.hostname}" title="Remove address" onclick={() => remove(route)}>
                                <Trash2 class="cx-i" aria-hidden="true" />
                            </button>
                        </td>
                    </tr>
                {:else}
                    <tr><td colspan="3" class="cx-soft">Not published. Only signed-in users can call it from here.</td></tr>
                {/each}
            </tbody>
        </table>
    </div>
</section>

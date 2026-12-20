<script lang="ts">
    import { untrack } from "svelte";
    import { page } from "$app/state";
    import { goto } from "$app/navigation";
    import { Plus, Trash2 } from "@lucide/svelte";
    import { auth } from "$lib/auth/store.svelte";
    import { createIngress, deleteGateway, deleteIngress, listIngress, type IngressRoute } from "$lib/api/ingress";
    import { addSiteDomain, updateSite, type SiteSummary } from "$lib/api/sites";
    import CopyableId from "$lib/components/design-system/copyable-id.svelte";
    import PageHeader from "$lib/components/design-system/page-header.svelte";
    import PageTabs from "$lib/components/design-system/page-tabs.svelte";
    import StatusIndicator from "$lib/components/design-system/status-indicator.svelte";
    import SummaryStrip from "$lib/components/design-system/summary-strip.svelte";
    import { breadcrumb } from "$lib/components/shell/breadcrumb.svelte";
    import ServiceIcon from "$lib/components/shell/service-icon.svelte";
    import ContainerLogsTab from "$lib/components/resource-group/container-logs-tab.svelte";
    import DnsRecordsPanel from "$lib/components/resource-group/dns-records-panel.svelte";
    import { useResourceGroupState } from "$lib/components/resource-group/rg-state.svelte";

    type Tab = "routes" | "logs" | "dns";

    const rg = useResourceGroupState();
    const gatewayId = page.params.gatewayId ?? "";
    const base = `/resource-groups/${rg.rgId}`;
    const tabs: { id: Tab; label: string }[] = [
        { id: "routes", label: "Routes" },
        { id: "logs", label: "Logs" },
        { id: "dns", label: "Local DNS" },
    ];

    let tab = $state<Tab>("routes");
    let routes = $state<IngressRoute[]>([]);
    let busy = $state(false);
    let error = $state<string | null>(null);
    let loadStarted = false;

    let hostname = $state("");
    let workloadId = $state("");
    let containerPort = $state<number | null>(null);
    let tls = $state(true);
    let authRequired = $state(false);

    const gateway = $derived(rg.gateways.find((candidate) => candidate.id === gatewayId) ?? null);
    const gatewayWorkload = $derived(rg.workloads.find((workload) => workload.id === gateway?.workload_id) ?? null);
    const candidates = $derived(
        rg.workloads.filter((workload) => workload.id !== gateway?.workload_id && (workload.ports ?? []).length > 0),
    );
    const staticSites = $derived(rg.sites.filter((site) => site.mode === "static"));
    const selectedSite = $derived(staticSites.find((site) => site.id === workloadId) ?? null);
    const siteRoutes = $derived(
        rg.sites.filter((site) => site.gateway_id === gatewayId).flatMap((site) => site.domains.map((domain) => ({ site, hostname: domain }))),
    );
    const ports = $derived(candidates.find((workload) => workload.id === workloadId)?.ports ?? []);
    const canSubmit = $derived(hostname.trim() !== "" && workloadId !== "" && (selectedSite !== null || containerPort !== null) && !busy);

    const summary = $derived(
        gateway
            ? [
                  { label: "HTTP port", value: gateway.http_port, detail: "", mono: true },
                  { label: "HTTPS port", value: gateway.https_port, detail: "", mono: true },
                  { label: "Connected routes", value: routes.length + siteRoutes.length, detail: "" },
              ]
            : [],
    );

    $effect(() => {
        breadcrumb.set(gateway?.name ?? gatewayId.slice(0, 8));
        return () => breadcrumb.set(null);
    });

    $effect(() => {
        void workloadId;
        containerPort = untrack(() => ports[0]?.container_port ?? null);
    });

    $effect(() => {
        if (auth.user && !loadStarted) {
            loadStarted = true;
            untrack(refresh);
        }
    });

    function workloadName(id: string): string {
        return rg.workloads.find((workload) => workload.id === id)?.name ?? id;
    }

    async function refresh() {
        try {
            const all = await listIngress(rg.rgId);
            routes = all.filter((route) => route.gateway_id === gatewayId);
            error = null;
        } catch (e) {
            error = e instanceof Error ? e.message : "Failed to load routes";
        }
    }

    async function connectSite(site: SiteSummary) {
        await addSiteDomain(rg.rgId, site.id, hostname.trim());
        if (site.gateway_id !== gatewayId) await updateSite(rg.rgId, site.id, { gateway_id: gatewayId });
        await rg.load();
    }

    async function connectWorkload(port: number) {
        await createIngress(rg.rgId, {
            hostname: hostname.trim(),
            gateway_id: gatewayId,
            workload_id: workloadId,
            container_port: port,
            tls,
            auth_required: tls && authRequired,
        });
    }

    async function handleCreate() {
        if ((!selectedSite && containerPort === null)) return;
        busy = true;
        try {
            if (selectedSite) await connectSite(selectedSite);
            else if (containerPort !== null) await connectWorkload(containerPort);
            hostname = "";
            await refresh();
        } catch (e) {
            error = e instanceof Error ? e.message : "Failed to create route";
        } finally {
            busy = false;
        }
    }

    async function handleDeleteRoute(route: IngressRoute) {
        if (!confirm(`Remove ${route.hostname}?`)) return;
        try {
            await deleteIngress(rg.rgId, route.id);
            await refresh();
        } catch (e) {
            error = e instanceof Error ? e.message : "Failed to delete route";
        }
    }

    async function handleDeleteGateway() {
        if (!gateway) return;
        if (!confirm(`Remove gateway ${gateway.name} and all routes behind it?`)) return;
        try {
            await deleteGateway(rg.rgId, gateway.id);
            await rg.load();
            goto(base);
        } catch (e) {
            error = e instanceof Error ? e.message : "Failed to delete gateway";
        }
    }
</script>

<div class="db-content">
    {#if rg.loading}
        <div class="db-skeleton sv-skeleton" aria-hidden="true"></div>
    {:else if !gateway}
        <p class="cx-hint cx-hint--error">Gateway not found.</p>
    {:else}
        <PageHeader kind="API gateway" title={gateway.name}>
            {#snippet icon()}<ServiceIcon name="api-gateway" plain />{/snippet}
            {#snippet status()}
                {#if gatewayWorkload}<StatusIndicator status={gatewayWorkload.status} />{/if}
            {/snippet}
            {#snippet meta()}
                <CopyableId id={gateway?.endpoint ?? ""} label="Copy endpoint" />
                <span>Group <b><a href={base}>{rg.group?.name ?? "Resource group"}</a></b></span>
            {/snippet}
            {#snippet actions()}
                <button class="cx-icon-btn nd-danger" type="button" aria-label="Delete gateway" title="Delete gateway" onclick={handleDeleteGateway}>
                    <Trash2 class="cx-i" aria-hidden="true" />
                </button>
            {/snippet}
            <PageTabs {tabs} active={tab} label="Gateway sections" onselect={(id) => (tab = id)} />
        </PageHeader>

        {#if error}<p class="cx-hint cx-hint--error">{error}</p>{/if}

        {#if tab === "routes"}
            <div class="cx-sections">
                <SummaryStrip items={summary} label="Gateway summary" />

                <section class="cx-section" aria-labelledby="gw-connect">
                    <div class="cx-section__head">
                        <div>
                            <h2 id="gw-connect">Connect a service</h2>
                            <p>Changes reach the gateway within about ten seconds.</p>
                        </div>
                    </div>
                    <form
                        class="cx-form"
                        onsubmit={(event) => {
                            event.preventDefault();
                            if (canSubmit) handleCreate();
                        }}
                    >
                        <div class="cx-form__row">
                            <div><label for="route-hostname">Hostname</label><p>Hostnames inside the local zone resolve automatically, point other hostnames at the agent that runs the gateway.</p></div>
                            <div class="cx-form__fields">
                                <input id="route-hostname" class="cx-control" placeholder="app.csfx.internal" autocomplete="off" bind:value={hostname} />
                            </div>
                        </div>
                        <div class="cx-form__row">
                            <div><label for="route-workload">Service</label><p>A container with published ports or a static site of this resource group.</p></div>
                            <div class="cx-form__fields">
                                <select id="route-workload" class="cx-control" bind:value={workloadId}>
                                    <option value="">Select</option>
                                    <optgroup label="Containers">
                                        {#each candidates as workload (workload.id)}
                                            <option value={workload.id}>{workload.name}</option>
                                        {/each}
                                    </optgroup>
                                    {#if staticSites.length > 0}
                                        <optgroup label="Static sites">
                                            {#each staticSites as site (site.id)}
                                                <option value={site.id}>{site.name}</option>
                                            {/each}
                                        </optgroup>
                                    {/if}
                                </select>
                            </div>
                        </div>
                        <div class="cx-form__row">
                            <div><label for="route-port">Port</label><p>Container port that receives the traffic.</p></div>
                            <div class="cx-form__fields">
                                <select id="route-port" class="cx-control" bind:value={containerPort} disabled={selectedSite !== null || ports.length === 0}>
                                    {#each ports as mapping (mapping.container_port)}
                                        <option value={mapping.container_port}>{mapping.container_port}</option>
                                    {/each}
                                </select>
                            </div>
                        </div>
                        <div class="cx-form__foot">
                            <label style="display: flex; align-items: center; gap: 8px; font-size: 13px">
                                <input type="checkbox" bind:checked={tls} disabled={selectedSite !== null} />
                                TLS
                            </label>
                            <label style="display: flex; align-items: center; gap: 8px; font-size: 13px">
                                <input type="checkbox" bind:checked={authRequired} disabled={selectedSite !== null || !tls} />
                                Require CSFX login
                            </label>
                            <button class="cx-btn cx-btn--primary cx-btn--sm" type="submit" disabled={!canSubmit} aria-busy={busy}>
                                <Plus class="cx-i" aria-hidden="true" />
                                Connect
                            </button>
                        </div>
                    </form>
                </section>

                <section class="cx-section" aria-labelledby="gw-routes">
                    <div class="cx-section__head"><div><h2 id="gw-routes">Routes</h2></div></div>
                    <div class="cx-table-frame">
                        <table class="cx-table cx-data-table">
                            <thead><tr><th>Hostname</th><th>Service</th><th>Port</th><th>TLS</th><th>Login</th><th><span class="db-sr-only">Actions</span></th></tr></thead>
                            <tbody>
                                {#each routes as route (route.id)}
                                    <tr>
                                        <td><code>{route.hostname}</code></td>
                                        <td>{workloadName(route.workload_id)}</td>
                                        <td class="cx-num">{route.container_port}</td>
                                        <td class="cx-soft">{route.tls ? "yes" : "no"}</td>
                                        <td class="cx-soft">{route.auth_required ? "required" : "public"}</td>
                                        <td>
                                            <div class="db-actions" style="justify-content: flex-end">
                                                <button class="cx-icon-btn cx-icon-btn--sm nd-danger" type="button" aria-label="Remove {route.hostname}" title="Remove route" onclick={() => handleDeleteRoute(route)}>
                                                    <Trash2 class="cx-i" aria-hidden="true" />
                                                </button>
                                            </div>
                                        </td>
                                    </tr>
                                {/each}
                                {#each siteRoutes as entry (entry.hostname)}
                                    <tr>
                                        <td><code>{entry.hostname}</code></td>
                                        <td>{entry.site.name}</td>
                                        <td class="cx-soft">static</td>
                                        <td class="cx-soft">yes</td>
                                        <td>
                                            <div class="db-actions" style="justify-content: flex-end">
                                                <a class="cx-link" href="{base}/site/{entry.site.id}">Manage</a>
                                            </div>
                                        </td>
                                    </tr>
                                {/each}
                                {#if routes.length + siteRoutes.length === 0}
                                    <tr><td colspan="5" class="cx-soft">No services connected yet.</td></tr>
                                {/if}
                            </tbody>
                        </table>
                    </div>
                </section>
            </div>
        {:else if tab === "logs"}
            <ContainerLogsTab workloadId={gateway.workload_id} running />
        {:else}
            <DnsRecordsPanel groupId={rg.rgId} />
        {/if}
    {/if}
</div>

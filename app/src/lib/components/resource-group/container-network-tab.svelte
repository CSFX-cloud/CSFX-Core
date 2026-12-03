<script lang="ts">
    import { onMount } from "svelte";
    import { auth } from "$lib/auth/store.svelte";
    import { getNode } from "$lib/api/nodes";
    import type { Workload } from "$lib/api/resource-groups";
    import CopyableId from "$lib/components/design-system/copyable-id.svelte";
    import SummaryStrip from "$lib/components/design-system/summary-strip.svelte";

    let { workload, rgId, groupName, cidr }: { workload: Workload; rgId: string; groupName: string; cidr: string } = $props();

    let nodeIp = $state<string | null>(null);

    const name = $derived(workload.service_name ?? workload.name);
    const host = $derived(`${name}.svc.${rgId}.internal`);
    const ports = $derived(workload.ports ?? []);

    const summary = $derived([
        { label: "Internal DNS", value: name, detail: "", mono: true },
        { label: "Default port", value: ports[0]?.container_port ?? "—", detail: "", mono: true },
        { label: "Network", value: cidr, detail: "", mono: true },
        { label: "Published ports", value: ports.length, detail: "" },
        { label: "Node IP", value: nodeIp ?? "—", detail: "", mono: true },
    ]);

    const addresses = $derived(
        ports.flatMap((port) => [
            { key: `rg-${port.container_port}`, port: port.container_port, scope: "RG-internal (DNS)", value: `${host}:${port.container_port}` },
            ...(port.rg_port ? [{ key: `rgp-${port.container_port}`, port: port.container_port, scope: "RG port (mesh gateway)", value: `rg-gateway:${port.rg_port}` }] : []),
            ...(port.node_port ? [{ key: `ext-${port.container_port}`, port: port.container_port, scope: "External", value: `${nodeIp ?? "node-ip"}:${port.node_port}` }] : []),
        ]),
    );

    onMount(async () => {
        if (!auth.user || !workload.assigned_agent_id) return;
        nodeIp = await getNode(workload.assigned_agent_id)
            .then((node) => node.ip_address)
            .catch(() => null);
    });
</script>

<div class="cx-sections">
    <SummaryStrip items={summary} label="Container network" />
    <section class="cx-section" aria-labelledby="ct-ports">
        <div class="cx-section__head">
            <div>
                <h2 id="ct-ports">Addresses</h2>
                <p>Other resources in {groupName} reach this container by its name on its default port. Use "Connect VPN" to resolve RG-internal hostnames.</p>
            </div>
        </div>
        {#if addresses.length === 0}
            <p class="cx-hint cx-surface" style="text-align: center">No ports published.</p>
        {:else}
            <div class="cx-table-frame">
                <table class="cx-table cx-data-table">
                    <thead><tr><th>Port</th><th>Scope</th><th>Address</th></tr></thead>
                    <tbody>
                        {#each addresses as address (address.key)}
                            <tr>
                                <td class="cx-num">{address.port}</td>
                                <td>{address.scope}</td>
                                <td><CopyableId id={address.value} label="Copy {address.value}" /></td>
                            </tr>
                        {/each}
                    </tbody>
                </table>
            </div>
        {/if}
    </section>
</div>

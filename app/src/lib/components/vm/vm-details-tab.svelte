<script lang="ts">
    import type { Workload } from "$lib/api/resource-groups";
    import CopyableId from "$lib/components/design-system/copyable-id.svelte";
    import { formatCapacity, formatUtc } from "$lib/utils/format";
    import { MILLICORES_PER_VCPU } from "$lib/utils/vm-options";
    import { currentAddresses } from "./vm-edit";

    type Row = { label: string; value: string; mono?: boolean; href?: string; copy?: boolean };
    type Props = { workload: Workload; nodeIp: string | null; groupName: string; groupHref: string };

    let { workload, nodeIp, groupName, groupHref }: Props = $props();

    const sections = $derived<{ id: string; title: string; rows: Row[] }[]>([
        {
            id: "general",
            title: "General",
            rows: [
                { label: "ID", value: workload.id, copy: true },
                { label: "Image", value: workload.image, mono: true },
                { label: "Resource group", value: groupName, href: groupHref },
                { label: "Created", value: `${formatUtc(workload.created_at)} UTC`, mono: true },
            ],
        },
        {
            id: "resources",
            title: "Resources",
            rows: [
                { label: "vCPU", value: String(workload.cpu_millicores / MILLICORES_PER_VCPU), mono: true },
                { label: "Memory", value: formatCapacity(workload.memory_bytes), mono: true },
                { label: "Disk", value: formatCapacity(workload.disk_bytes), mono: true },
                { label: "Architecture", value: workload.vm_config?.architecture ?? "—", mono: true },
            ],
        },
        {
            id: "network",
            title: "Network",
            rows: [
                ...currentAddresses(workload).map((ip, index) => ({ label: index === 0 ? "Primary address" : `Address ${index}`, value: ip || "Pending", copy: ip !== "" })),
                { label: "Adapter model", value: workload.vm_config?.nic_model ?? "—", mono: true },
            ],
        },
        {
            id: "placement",
            title: "Placement",
            rows: [
                { label: "Node", value: nodeIp ?? workload.assigned_agent_id ?? "—", mono: true },
                { label: "Desired state", value: workload.desired_state },
                { label: "Restart policy", value: workload.restart_policy },
            ],
        },
    ]);
</script>

<div class="rd-two">
    {#each sections as section (section.id)}
        <section class="cx-section" aria-labelledby="vm-{section.id}">
            <div class="cx-section__head"><div><h2 id="vm-{section.id}">{section.title}</h2></div></div>
            <dl class="nd-kv cx-surface">
                {#each section.rows as row (row.label)}
                    <div>
                        <dt>{row.label}</dt>
                        <dd class:mono={row.mono}>
                            {#if row.copy}<CopyableId id={row.value} label="Copy {row.label}" />{:else if row.href}<a class="cx-link" href={row.href}>{row.value}</a>{:else}{row.value}{/if}
                        </dd>
                    </div>
                {/each}
            </dl>
        </section>
    {/each}
</div>

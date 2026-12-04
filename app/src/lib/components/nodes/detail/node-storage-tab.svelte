<script lang="ts">
    import { HardDrive } from "@lucide/svelte";
    import type { DiskInfo } from "$lib/api/nodes";
    import EmptyState from "$lib/components/design-system/empty-state.svelte";
    import ErrorState from "$lib/components/design-system/error-state.svelte";
    import StatusIndicator from "$lib/components/design-system/status-indicator.svelte";
    import SummaryStrip, { type SummaryItem } from "$lib/components/design-system/summary-strip.svelte";
    import { usageTone } from "$lib/utils/dashboard";
    import { formatCapacity } from "$lib/utils/format";
    import { diskUsage, smartTone } from "$lib/utils/node-detail";
    import { statusLabel } from "$lib/utils/tone";

    type Props = { hostname: string; disks: DiskInfo[]; loading: boolean; error: string | null };

    let { hostname, disks, loading, error }: Props = $props();

    const totalBytes = $derived(disks.reduce((sum, disk) => sum + disk.total_bytes, 0));
    const usedBytes = $derived(disks.reduce((sum, disk) => sum + disk.used_bytes, 0));
    const failing = $derived(disks.filter((disk) => smartTone(disk.smart?.health) === "danger").length);
    const temperatures = $derived(disks.flatMap((disk) => (disk.smart?.temperature_celsius == null ? [] : [disk.smart.temperature_celsius])));
    const summary = $derived<SummaryItem[]>([
        { label: "Devices", value: disks.length, detail: `on ${hostname}` },
        { label: "Capacity", value: formatCapacity(totalBytes), detail: `· ${formatCapacity(usedBytes)} used`, usage: totalBytes > 0 ? usedBytes / totalBytes : null },
        { label: "Health", value: failing, detail: failing === 1 ? "device failing" : "devices failing" },
        { label: "Hottest", value: temperatures.length ? `${Math.max(...temperatures)} °C` : "—", detail: "SMART temperature" },
    ]);

    const deviceName = (disk: DiskInfo) => disk.device.split("/").pop() ?? disk.device;
</script>

{#if error}
    <ErrorState title="Could not load disks" message={error} />
{:else if loading}
    <div class="db-skeleton sv-skeleton" aria-hidden="true"></div>
{:else if disks.length === 0}
    <EmptyState icon={HardDrive} title="No disks detected" description="Block devices reported by the agent on {hostname} appear here." />
{:else}
    <div class="cx-sections">
        <SummaryStrip items={summary} label="Storage" />
        <section class="cx-section" aria-labelledby="nd-disks">
            <div class="cx-section__head"><div><h2 id="nd-disks">Disks</h2><p>Block devices and their SMART health</p></div></div>
            <div class="cx-table-frame">
                <table class="cx-table cx-data-table">
                    <thead>
                        <tr><th>Device</th><th>Model</th><th>Type</th><th>Mount point</th><th>Usage</th><th>Size</th><th>Temperature</th><th>Health</th></tr>
                    </thead>
                    <tbody>
                        {#each disks as disk (disk.device)}
                            {@const usage = diskUsage(disk)}
                            <tr>
                                <td><b class="cx-num">{deviceName(disk)}</b></td>
                                <td class="cx-soft">{disk.model ?? "—"}</td>
                                <td>{disk.media_type.toUpperCase()}</td>
                                <td class="cx-num">{disk.mount_point ?? "—"}</td>
                                <td>
                                    <div class="cx-usage {usageTone(usage) ? `cx-usage--${usageTone(usage)}` : ''}">
                                        <div class="cx-usage__track"><div class="cx-usage__fill" style="width: {usage}%"></div></div>
                                        <span class="cx-usage__value">{usage.toFixed(0)}%</span>
                                    </div>
                                </td>
                                <td class="cx-num">{formatCapacity(disk.used_bytes)} / {formatCapacity(disk.total_bytes)}</td>
                                <td class="cx-num">{disk.smart?.temperature_celsius == null ? "—" : `${disk.smart.temperature_celsius} °C`}</td>
                                <td><StatusIndicator tone={smartTone(disk.smart?.health)} label={disk.smart ? statusLabel(disk.smart.health) : "No data"} /></td>
                            </tr>
                        {/each}
                    </tbody>
                </table>
            </div>
        </section>
    </div>
{/if}

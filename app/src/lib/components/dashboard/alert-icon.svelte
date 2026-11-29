<script lang="ts">
    import { CircleCheck, CircleX, Cpu, HardDrive, Info, MemoryStick, TriangleAlert } from "@lucide/svelte";
    import type { AlertEvent } from "$lib/api/events";

    const ICONS = {
        online: CircleCheck,
        degraded: TriangleAlert,
        offline: CircleX,
        high_cpu: Cpu,
        high_memory: MemoryStick,
        high_disk: HardDrive,
    };

    let { event }: { event: AlertEvent } = $props();

    const Icon = $derived(ICONS[event.event_type as keyof typeof ICONS] ?? Info);
</script>

<Icon class="cx-alert__icon" size={16} aria-hidden="true" />

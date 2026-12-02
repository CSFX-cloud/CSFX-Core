<script lang="ts">
    import { CircleAlert, CircleCheck, CircleDotDashed, CircleMinus, CirclePause, CircleX, LoaderCircle, RotateCw } from "@lucide/svelte";
    import type { Component } from "svelte";
    import type { Tone } from "$lib/utils/dashboard";
    import { isTransientStatus, statusLabel, statusTone } from "$lib/utils/tone";

    type Props = { status?: string; tone?: Tone | ""; label?: string; title?: string };

    const STATUS_ICONS: Record<string, Component> = {
        stopped: CirclePause,
        available: CircleDotDashed,
        restarting: RotateCw,
        failed: CircleX,
        error: CircleX,
    };
    const TONE_ICONS: Record<string, Component> = { success: CircleCheck, danger: CircleX, warning: CircleAlert };

    let { status, tone, label, title }: Props = $props();

    const resolvedTone = $derived(tone ?? statusTone(status ?? ""));
    const resolvedLabel = $derived(label ?? statusLabel(status ?? ""));
    const transient = $derived(status !== undefined && isTransientStatus(status));
    const restarting = $derived(status?.toLowerCase() === "restarting");
    const Icon = $derived(
        transient ? LoaderCircle : ((status && STATUS_ICONS[status.toLowerCase()]) || TONE_ICONS[resolvedTone] || CircleMinus),
    );
</script>

<span class="cx-status cx-status--{resolvedTone || 'idle'}" data-status={status?.toLowerCase()} {title}>
    <Icon class="cx-i {transient || restarting ? 'cx-status__spin' : ''}" aria-hidden="true" />
    {resolvedLabel}
</span>

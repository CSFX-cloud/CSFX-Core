<script lang="ts">
    type Props = { fraction: number; size?: number; stroke?: number; radius?: number; accent?: boolean };

    let { fraction, size = 20, stroke = 3, radius, accent = false }: Props = $props();

    const resolvedRadius = $derived(radius ?? (size - stroke) / 2);
    const circumference = $derived(2 * Math.PI * resolvedRadius);
    const percent = $derived(Math.round(Math.min(Math.max(fraction, 0), 1) * 100));
</script>

<svg
    class="cx-ring"
    class:cx-ring--accent={accent}
    width={size}
    height={size}
    viewBox="0 0 {size} {size}"
    role="progressbar"
    aria-valuemin="0"
    aria-valuemax="100"
    aria-valuenow={percent}
    style="flex-shrink: 0; transform: rotate(-90deg)"
>
    <circle cx={size / 2} cy={size / 2} r={resolvedRadius} fill="none" stroke="currentColor" stroke-opacity="0.2" stroke-width={stroke} />
    <circle
        class="cx-ring__fill"
        cx={size / 2}
        cy={size / 2}
        r={resolvedRadius}
        fill="none"
        stroke="currentColor"
        stroke-width={stroke}
        stroke-linecap="round"
        stroke-dasharray={circumference}
        stroke-dashoffset={circumference * (1 - percent / 100)}
        style="transition: stroke-dashoffset 0.15s linear"
    />
</svg>

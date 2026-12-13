<script module lang="ts">
	import { defineMeta } from "@storybook/addon-svelte-csf";
	import ProgressRing from "./progress-ring.svelte";

	const { Story } = defineMeta({
		title: "Design System/Progress ring",
		component: ProgressRing,
		tags: ["autodocs"],
	});

	const ROLLOUT_STEPS = 5;
	const rolloutFractions = Array.from({ length: ROLLOUT_STEPS + 1 }, (_, step) => step / ROLLOUT_STEPS);
	const uploadFractions = [0, 0.35, 0.7, 1];
</script>

<Story asChild name="Rollout steps">
	<div class="cx-root" style="display: flex; gap: 20px; align-items: center; padding: 24px">
		{#each rolloutFractions as fraction (fraction)}
			<ProgressRing {fraction} size={14} stroke={1.75} radius={5.25} accent />
		{/each}
	</div>
</Story>

<Story asChild name="Upload progress">
	<div class="cx-root" style="display: flex; gap: 20px; align-items: center; padding: 24px; color: var(--ink)">
		{#each uploadFractions as fraction (fraction)}
			<ProgressRing {fraction} />
		{/each}
	</div>
</Story>

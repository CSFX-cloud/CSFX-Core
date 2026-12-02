<script module lang="ts">
	import { defineMeta } from "@storybook/addon-svelte-csf";
	import StatusIndicator from "./status-indicator.svelte";

	const { Story } = defineMeta({
		title: "Design System/Status indicator",
		component: StatusIndicator,
		tags: ["autodocs"],
	});

	const statuses = ["running", "active", "available", "attached", "stopped", "failed", "error", "restarting", "starting", "pending", "creating", "sealed"];
	const tones = [
		{ tone: "success", label: "Healthy" },
		{ tone: "warning", label: "Degraded" },
		{ tone: "danger", label: "Unhealthy" },
		{ tone: "", label: "Idle" },
	] as const;
</script>

<Story asChild name="All statuses">
	<div class="cx-root" style="display: grid; gap: 12px; padding: 24px">
		{#each statuses as status (status)}
			<StatusIndicator {status} />
		{/each}
	</div>
</Story>

<Story asChild name="Tones with custom labels">
	<div class="cx-root" style="display: grid; gap: 12px; padding: 24px">
		{#each tones as entry (entry.label)}
			<StatusIndicator tone={entry.tone} label={entry.label} />
		{/each}
	</div>
</Story>

<Story asChild name="Transient">
	<div class="cx-root" style="display: flex; gap: 24px; padding: 24px">
		<StatusIndicator status="starting" />
		<StatusIndicator status="restarting" />
		<StatusIndicator status="pending" title="Waiting for a node" />
	</div>
</Story>

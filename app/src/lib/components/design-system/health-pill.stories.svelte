<script module lang="ts">
	import { defineMeta } from "@storybook/addon-svelte-csf";
	import HealthPill from "./health-pill.svelte";

	const { Story } = defineMeta({
		title: "Design System/Health pill",
		component: HealthPill,
		tags: ["autodocs"],
	});

	const failing = [
		{ name: "analytics", tone: "warning" },
		{ name: "web-prod", tone: "danger" },
	] as const;
	const pending = [{ name: "ingest-worker", tone: "warning" }] as const;
	const many = [...failing, { name: "staging", tone: "warning" }, { name: "edge", tone: "danger" }] as const;
</script>

<Story asChild name="Nothing needs attention">
	<div class="cx-root" style="padding: 24px"><HealthPill items={[]} /></div>
</Story>

<Story asChild name="Failing first">
	<div class="cx-root" style="padding: 24px"><HealthPill items={[...failing]} /></div>
</Story>

<Story asChild name="Pending only">
	<div class="cx-root" style="padding: 24px"><HealthPill items={[...pending]} /></div>
</Story>

<Story asChild name="More than two">
	<div class="cx-root" style="padding: 24px"><HealthPill items={[...many]} /></div>
</Story>

<Story asChild name="Filter applied">
	<div class="cx-root" style="padding: 24px"><HealthPill items={[...failing]} pressed /></div>
</Story>

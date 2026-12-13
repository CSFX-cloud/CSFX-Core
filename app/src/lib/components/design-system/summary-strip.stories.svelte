<script module lang="ts">
	import { defineMeta } from "@storybook/addon-svelte-csf";
	import SummaryStrip from "./summary-strip.svelte";

	const { Story } = defineMeta({
		title: "Design System/Summary strip",
		component: SummaryStrip,
		tags: ["autodocs"],
	});

	const groupSummary = [
		{ label: "Resources", value: 10, detail: "· 2 volumes, 1 bucket" },
		{ label: "Needs attention", value: 1, detail: "· 1 pending" },
		{ label: "Compute", value: 1.75, detail: "vCPU · 42.0% in use", usage: 0.42 },
		{ label: "Memory", value: "1.8 GB", detail: "· 0.9 GB in use", usage: 0.5 },
		{ label: "Storage", value: "25 GB", detail: "· 2 block, 1 object", usage: 0.64 },
	];
	const quiet = groupSummary.map((item) => ({ ...item, value: 0, detail: "", usage: null }));
</script>

<Story asChild name="Resource group">
	<div class="cx-root" style="padding: 24px"><SummaryStrip items={groupSummary} /></div>
</Story>

<Story asChild name="Empty group">
	<div class="cx-root" style="padding: 24px"><SummaryStrip items={quiet} /></div>
</Story>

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
		{ label: "Compute", value: 1.75, detail: "vCPU · 1.8 GB" },
		{ label: "Storage", value: "25 GB", detail: "· 2 block, 1 object" },
		{ label: "Private network", value: "10.42.0.0/24", detail: "· 254 addresses", mono: true },
	];
	const quiet = groupSummary.map((item) => ({ ...item, value: item.mono ? item.value : 0, detail: "" }));
</script>

<Story asChild name="Resource group">
	<div class="cx-root" style="padding: 24px"><SummaryStrip items={groupSummary} /></div>
</Story>

<Story asChild name="Empty group">
	<div class="cx-root" style="padding: 24px"><SummaryStrip items={quiet} /></div>
</Story>

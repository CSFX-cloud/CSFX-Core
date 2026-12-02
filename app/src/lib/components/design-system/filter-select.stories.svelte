<script module lang="ts">
	import { Box, Cpu, HardDrive, ShieldCheck } from "@lucide/svelte";
	import { defineMeta } from "@storybook/addon-svelte-csf";
	import { clickElements } from "$lib/story-mocks/play";
	import FilterSelect from "./filter-select.svelte";

	const { Story } = defineMeta({
		title: "Design System/Filter select",
		component: FilterSelect,
		tags: ["autodocs"],
	});

	const views = [
		{ value: "compute", label: "Compute", icon: Cpu },
		{ value: "containers", label: "Containers", icon: Box },
		{ value: "storage", label: "Storage", icon: HardDrive },
		{ value: "security", label: "Security", icon: ShieldCheck },
	];
	const types = [
		{ value: "vm", label: "Virtual machine", service: "virtual-machines" },
		{ value: "container", label: "Container", service: "docker-containers" },
		{ value: "volume", label: "Volume", service: "block-storage" },
		{ value: "bucket", label: "Bucket", service: "object-storage" },
	];
	const states = ["running", "available", "failed", "restarting", "stopped"].map((status) => ({ value: status, label: status, status }));
</script>

<Story asChild name="Default">
	<div class="cx-root" style="display: flex; gap: 8px; padding: 24px">
		<FilterSelect label="View" allLabel="All resources" options={views} value="" />
		<FilterSelect label="Type" options={types} value="" />
		<FilterSelect label="Status" options={states} value="" />
	</div>
</Story>

<Story asChild name="Active filter">
	<div class="cx-root" style="display: flex; gap: 8px; padding: 24px">
		<FilterSelect label="Type" options={types} value="container" />
		<FilterSelect label="Status" options={states} value="failed" />
	</div>
</Story>

<Story asChild name="Icon menu open" play={clickElements(".cx-filter-select")}>
	<div class="cx-root" style="min-height: 280px; padding: 24px">
		<FilterSelect label="View" allLabel="All resources" options={views} value="storage" />
	</div>
</Story>

<Story asChild name="Service menu open" play={clickElements(".cx-filter-select")}>
	<div class="cx-root" style="min-height: 280px; padding: 24px">
		<FilterSelect label="Type" options={types} value="" />
	</div>
</Story>

<Story asChild name="Status menu open" play={clickElements(".cx-filter-select")}>
	<div class="cx-root" style="min-height: 300px; padding: 24px">
		<FilterSelect label="Status" options={states} value="running" />
	</div>
</Story>

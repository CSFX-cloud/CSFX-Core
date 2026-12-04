<script module lang="ts">
	import { Box, Cpu, HardDrive, ShieldCheck } from "@lucide/svelte";
	import { defineMeta } from "@storybook/addon-svelte-csf";
	import { clickElements } from "$lib/story-mocks/play";
	import RgIcon from "$lib/components/rg-icon.svelte";
	import { sampleGroups } from "$lib/story-mocks/resource-group-fixtures";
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
	const health = [
		{ value: "success", label: "Healthy", tone: "success" as const },
		{ value: "warning", label: "Pending", tone: "warning" as const },
		{ value: "danger", label: "Failing", tone: "danger" as const },
		{ value: "idle", label: "Empty", tone: "" as const },
	];
	const groups = sampleGroups.map((group) => ({ value: group.id, label: group.name }));
</script>

{#snippet groupIcon(id: string)}
	{@const group = sampleGroups.find((candidate) => candidate.id === id)}
	{#if group}<RgIcon id={group.id} icon={group.icon} color={group.color} hasIconImage={false} size={16} />{/if}
{/snippet}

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

<Story asChild name="Custom icon menu open" play={clickElements(".cx-filter-select")}>
	<div class="cx-root" style="min-height: 240px; padding: 24px">
		<FilterSelect label="Resource group" options={groups} value="" optionIcon={groupIcon} />
	</div>
</Story>

<Story asChild name="Tone menu open" play={clickElements(".cx-filter-select")}>
	<div class="cx-root" style="min-height: 240px; padding: 24px">
		<FilterSelect label="Health" options={health} value="danger" />
	</div>
</Story>

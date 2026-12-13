<script module lang="ts">
	import { RefreshCw, Search } from "@lucide/svelte";
	import { defineMeta } from "@storybook/addon-svelte-csf";
	import FilterSelect from "./filter-select.svelte";

	const { Story } = defineMeta({
		title: "Design System/Toolbar",
		tags: ["autodocs"],
	});

	const types = [
		{ value: "vm", label: "Virtual machine", service: "virtual-machines" },
		{ value: "container", label: "Container", service: "docker-containers" },
	];
	const states = ["running", "failed"].map((status) => ({ value: status, label: status, status }));
</script>

{#snippet toolbar(query: string, dense: boolean)}
	<div class="cx-toolbar">
		<label class="cx-search-field">
			<Search class="cx-i" aria-hidden="true" />
			<input type="search" placeholder="Filter by name" aria-label="Filter by name" value={query} />
		</label>
		<FilterSelect label="Type" options={types} value="" />
		<FilterSelect label="Status" options={states} value={query ? "running" : ""} />
		<div class="cx-segmented" role="group" aria-label="Row density">
			<button type="button" aria-pressed={!dense}>Comfortable</button>
			<button type="button" aria-pressed={dense}>Compact</button>
		</div>
		<button class="cx-icon-btn cx-toolbar__icon" type="button" aria-label="Refresh"><RefreshCw class="cx-i" aria-hidden="true" /></button>
	</div>
{/snippet}

<Story asChild name="Default">
	<div class="cx-root" style="padding: 24px">{@render toolbar("", false)}</div>
</Story>

<Story asChild name="Filtered and compact">
	<div class="cx-root" style="padding: 24px">{@render toolbar("nginx", true)}</div>
</Story>

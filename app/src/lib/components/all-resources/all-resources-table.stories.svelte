<script module lang="ts">
	import { defineMeta } from "@storybook/addon-svelte-csf";
	import { sampleGroupMap, sampleOverviewRows, sampleRowOwners } from "$lib/story-mocks/all-resources-fixtures";
	import { clickElements } from "$lib/story-mocks/play";
	import AllResourcesTable from "./all-resources-table.svelte";

	const { Story } = defineMeta({
		title: "All resources/Resource table",
		component: AllResourcesTable,
		parameters: { layout: "fullscreen" },
	});
</script>

{#snippet table(refreshing = false)}
	<div class="cx-root" style="min-height: 100vh; padding: 24px">
		<AllResourcesTable rows={sampleOverviewRows} groups={sampleGroupMap} owners={sampleRowOwners} {refreshing} onRefresh={async () => {}} onError={() => {}} />
	</div>
{/snippet}

<Story asChild name="Comfortable">{@render table()}</Story>

<Story asChild name="Compact" play={clickElements(".cx-segmented button:last-child")}>{@render table()}</Story>

<Story asChild name="Selected rows" play={clickElements("tbody .cx-checkbox", 2)}>{@render table()}</Story>

<Story asChild name="Non-workload selection" play={clickElements("tbody tr:nth-child(3) .cx-checkbox")}>{@render table()}</Story>

<Story asChild name="Group filter open" play={clickElements(".cx-filter-select:nth-of-type(3)")}>{@render table()}</Story>

<Story asChild name="Refreshing">{@render table(true)}</Story>

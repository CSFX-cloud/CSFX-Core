<script module lang="ts">
	import { defineMeta } from "@storybook/addon-svelte-csf";
	import { sampleGroupListOwners, sampleGroupListRows } from "$lib/story-mocks/group-list-fixtures";
	import { clickElements } from "$lib/story-mocks/play";
	import GroupListTable from "./group-list-table.svelte";

	const { Story } = defineMeta({
		title: "Resource groups/Group table",
		component: GroupListTable,
		parameters: { layout: "fullscreen" },
	});
</script>

{#snippet table(refreshing = false)}
	<div class="cx-root" style="min-height: 100vh; padding: 24px">
		<GroupListTable rows={sampleGroupListRows} owners={sampleGroupListOwners} {refreshing} onRefresh={async () => {}} onPin={async () => {}} onDelete={() => {}} />
	</div>
{/snippet}

<Story asChild name="Comfortable">{@render table()}</Story>

<Story asChild name="Compact" play={clickElements(".cx-segmented button:last-child")}>{@render table()}</Story>

<Story asChild name="Selected rows" play={clickElements("tbody .cx-checkbox", 2)}>{@render table()}</Story>

<Story asChild name="Health filter open" play={clickElements(".cx-filter-select")}>{@render table()}</Story>

<Story asChild name="Refreshing">{@render table(true)}</Story>

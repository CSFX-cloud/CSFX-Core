<script module lang="ts">
	import { defineMeta } from "@storybook/addon-svelte-csf";
	import { sampleGroupListOwners, sampleGroupListRows } from "$lib/story-mocks/group-list-fixtures";
	import { clickElements } from "$lib/story-mocks/play";
	import GroupListRow from "./group-list-row.svelte";

	const { Story } = defineMeta({
		title: "Resource groups/Group row",
		component: GroupListRow,
		parameters: { layout: "fullscreen" },
	});
</script>

{#snippet row(index: number, selected = false)}
	{@const item = sampleGroupListRows[index]}
	<div class="cx-root" style="min-height: 100vh; padding: 24px">
		<div class="cx-table-frame">
			<table class="cx-table cx-data-table">
				<tbody>
					<GroupListRow row={item} owner={sampleGroupListOwners.get(item.group.id)} {selected} onSelect={() => {}} onTogglePin={() => {}} onDelete={() => {}} />
				</tbody>
			</table>
		</div>
	</div>
{/snippet}

<Story asChild name="Failing">{@render row(0)}</Story>

<Story asChild name="Selected">{@render row(0, true)}</Story>

<Story asChild name="Pending">{@render row(1)}</Story>

<Story asChild name="Healthy">{@render row(2)}</Story>

<Story asChild name="Empty">{@render row(3)}</Story>

<Story asChild name="Action menu open" play={clickElements(".rs-more")}>{@render row(0)}</Story>

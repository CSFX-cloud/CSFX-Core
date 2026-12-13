<script module lang="ts">
	import { defineMeta } from "@storybook/addon-svelte-csf";
	import { sampleGroupMap, sampleOverviewRows, sampleRowOwners } from "$lib/story-mocks/all-resources-fixtures";
	import { clickElements } from "$lib/story-mocks/play";
	import OverviewRow from "./overview-row.svelte";

	const { Story } = defineMeta({
		title: "All resources/Overview row",
		component: OverviewRow,
		parameters: { layout: "fullscreen" },
	});
</script>

{#snippet row(index: number, selected = false)}
	{@const item = sampleOverviewRows[index]}
	<div class="cx-root" style="min-height: 100vh; padding: 24px">
		<div class="cx-table-frame">
			<table class="cx-table cx-data-table">
				<tbody>
					<OverviewRow
						row={item}
						group={item.groupId ? sampleGroupMap.get(item.groupId) : undefined}
						owner={sampleRowOwners.get(item.id)}
						{selected}
						onSelect={() => {}}
						onRestart={item.service === "docker-containers" ? () => {} : undefined}
						onStop={item.service === "docker-containers" ? () => {} : undefined}
					/>
				</tbody>
			</table>
		</div>
	</div>
{/snippet}

<Story asChild name="Workload">{@render row(0)}</Story>

<Story asChild name="Selected">{@render row(0, true)}</Story>

<Story asChild name="Failed">{@render row(1)}</Story>

<Story asChild name="Without status">{@render row(4)}</Story>

<Story asChild name="Action menu open" play={clickElements(".rs-more")}>{@render row(0)}</Story>

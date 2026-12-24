<script module lang="ts">
	import { defineMeta } from "@storybook/addon-svelte-csf";
	import { clickElements } from "$lib/story-mocks/play";
	import { GROUP_ID, sampleBuckets, sampleOwners, sampleVolumes, sampleWorkloads } from "$lib/story-mocks/resource-group-fixtures";
	import ResourceTable from "./resource-table.svelte";

	const { Story } = defineMeta({
		title: "Resource group/Resource table",
		component: ResourceTable,
		parameters: { layout: "fullscreen" },
	});

	const nodeNames = new Map<string, string>();
</script>

{#snippet table(withResources: boolean)}
	<div class="cx-root" style="min-height: 100vh; padding: 24px">
		<ResourceTable
			groupId={GROUP_ID}
			groupName="web-prod"
			base="/resource-groups/{GROUP_ID}"
			workloads={withResources ? sampleWorkloads : []}
			volumes={withResources ? sampleVolumes : []}
			buckets={withResources ? sampleBuckets : []}
			vaults={[]}
			sites={[]}
			functions={[]}
			registries={[]}
			gateways={[]}
			clusters={[]}
			databases={[]}
			{nodeNames}
			owners={sampleOwners}
			onChanged={async () => {}}
			onError={() => {}}
		/>
	</div>
{/snippet}

<Story asChild name="Comfortable">{@render table(true)}</Story>

<Story asChild name="Compact" play={clickElements(".cx-segmented button:last-child")}>{@render table(true)}</Story>

<Story asChild name="Selected rows" play={clickElements("tbody .cx-checkbox", 2)}>{@render table(true)}</Story>

<Story asChild name="Rollout expanded" play={clickElements(".rg-roll-btn")}>{@render table(true)}</Story>

<Story asChild name="Empty group">{@render table(false)}</Story>

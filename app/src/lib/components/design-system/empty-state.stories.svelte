<script module lang="ts">
	import { Box, Plus } from "@lucide/svelte";
	import { defineMeta } from "@storybook/addon-svelte-csf";
	import EmptyState from "./empty-state.svelte";

	const { Story } = defineMeta({
		title: "Design System/Empty state",
		component: EmptyState,
		tags: ["autodocs"],
	});
</script>

<Story asChild name="With action">
	<div class="cx-root" style="padding: 24px">
		<EmptyState icon={Box} title="No containers yet." description="Containers live inside a resource group and join its private network. 3 resource groups available.">
			<a class="cx-btn cx-btn--primary cx-btn--sm" href="/resource-groups"><Plus class="cx-i" aria-hidden="true" />Deploy container</a>
		</EmptyState>
	</div>
</Story>

<Story asChild name="Without action">
	<div class="cx-root" style="padding: 24px">
		<EmptyState icon={Box} title="No volumes attached." description="Attach a volume to keep data across restarts." />
	</div>
</Story>

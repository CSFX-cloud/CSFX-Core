<script module lang="ts">
	import { defineMeta } from "@storybook/addon-svelte-csf";
	import ErrorState from "./error-state.svelte";

	const { Story } = defineMeta({
		title: "Design System/Error state",
		component: ErrorState,
		tags: ["autodocs"],
	});
</script>

<Story asChild name="With retry">
	<div class="cx-root" style="padding: 24px">
		<ErrorState message="Failed to load resources: the cluster API did not respond." onretry={() => {}} />
	</div>
</Story>

<Story asChild name="Without retry">
	<div class="cx-root" style="padding: 24px">
		<ErrorState title="Could not save" message="Image cannot be empty" />
	</div>
</Story>

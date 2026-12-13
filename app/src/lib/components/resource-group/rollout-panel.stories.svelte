<script module lang="ts">
	import { defineMeta } from "@storybook/addon-svelte-csf";
	import { rollout, workload } from "$lib/story-mocks/resource-group-fixtures";
	import RolloutPanel from "./rollout-panel.svelte";

	const { Story } = defineMeta({
		title: "Resource group/Rollout panel",
		component: RolloutPanel,
		tags: ["autodocs"],
	});

	const starting = workload({ ...rollout.next, status: "starting" });
	const draining = workload({ ...rollout.previous, retire_after: "2099-01-01T00:00:00" });
</script>

<Story asChild name="Shifting traffic">
	<div class="cx-root" style="width: 960px">
		<RolloutPanel next={rollout.next} previous={rollout.previous} owner="ben" />
	</div>
</Story>

<Story asChild name="Starting replica">
	<div class="cx-root" style="width: 960px">
		<RolloutPanel next={starting} previous={rollout.previous} />
	</div>
</Story>

<Story asChild name="Draining previous version">
	<div class="cx-root" style="width: 960px">
		<RolloutPanel next={rollout.next} previous={draining} />
	</div>
</Story>

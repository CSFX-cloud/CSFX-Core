<script module lang="ts">
	import { defineMeta } from "@storybook/addon-svelte-csf";
	import { DateInput } from "$lib/components/ui/date-input";
	import { NumberInput } from "$lib/components/ui/number-input";
	import { Select } from "$lib/components/ui/select";
	import { clickElements } from "$lib/story-mocks/play";
	import FormDrawer from "./form-drawer.svelte";

	const { Story } = defineMeta({
		title: "Design System/Form drawer",
		component: FormDrawer,
		tags: ["autodocs"],
	});

	const targets = [
		{ value: "local", label: "local (default)" },
		{ value: "offsite", label: "offsite, encrypted" },
	];
</script>

<script lang="ts">
	let drawer = $state<FormDrawer | null>(null);
</script>

<Story name="Create form" play={clickElements("button.open")}>
	{#snippet template()}
		<button class="cx-btn cx-btn--primary cx-btn--sm open" type="button" onclick={() => drawer?.open()}>New export</button>
		<FormDrawer bind:this={drawer} title="New export" subtitle="Choose what to export and where to write it">
			{#snippet footer()}
				<button class="cx-btn cx-btn--ghost cx-btn--sm" type="button" onclick={() => drawer?.close()}>Cancel</button>
				<button class="cx-btn cx-btn--primary cx-btn--sm" type="submit" form="story-form">Start export</button>
			{/snippet}
			<form id="story-form" class="md__fields">
				<div class="cx-field">
					<label class="cx-label" for="story-target">Target</label>
					<Select id="story-target" value="local" options={targets} />
				</div>
				<div class="cx-field">
					<label class="cx-label" for="story-retention">Retention (days)</label>
					<NumberInput id="story-retention" value={30} min={1} max={365} />
				</div>
				<div class="cx-field">
					<label class="cx-label" for="story-expires">Expires</label>
					<DateInput id="story-expires" value="" />
				</div>
			</form>
		</FormDrawer>
	{/snippet}
</Story>

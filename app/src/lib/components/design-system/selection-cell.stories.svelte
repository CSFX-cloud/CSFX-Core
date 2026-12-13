<script module lang="ts">
	import { defineMeta } from "@storybook/addon-svelte-csf";
	import SelectionCell from "./selection-cell.svelte";

	const { Story } = defineMeta({
		title: "Design System/Selection cell",
		component: SelectionCell,
		tags: ["autodocs"],
	});

	const states = [
		{ label: "Unchecked", checked: false },
		{ label: "Checked", checked: true },
		{ label: "Mixed", checked: "mixed" },
	] as const;
</script>

<Story asChild name="States">
	<div class="cx-root" style="padding: 24px">
		<table class="cx-table cx-data-table" style="width: auto">
			<tbody>
				{#each states as state (state.label)}
					<tr>
						<SelectionCell checked={state.checked} label={state.label} ontoggle={() => {}} />
						<td>{state.label}</td>
					</tr>
				{/each}
				<tr>
					<SelectionCell checked={false} label="Not selectable" />
					<td>Not selectable</td>
				</tr>
			</tbody>
		</table>
	</div>
</Story>

<Story asChild name="Header cell">
	<div class="cx-root" style="padding: 24px">
		<table class="cx-table cx-data-table" style="width: auto">
			<thead><tr><SelectionCell header checked="mixed" label="Select all" ontoggle={() => {}} /><th>Name</th></tr></thead>
		</table>
	</div>
</Story>

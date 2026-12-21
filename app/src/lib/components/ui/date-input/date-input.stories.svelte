<script module lang="ts">
	import { defineMeta } from "@storybook/addon-svelte-csf";
	import { DateInput } from "./index.js";

	const { Story } = defineMeta({
		title: "ui/Date input",
		component: DateInput,
		tags: ["autodocs"],
		argTypes: {
			disabled: { control: "boolean" },
		},
		args: { value: "", disabled: false },
	});
</script>

<Story name="Empty">
	{#snippet template(args)}
		<div style="width: 260px"><DateInput {...args} /></div>
	{/snippet}
</Story>

<Story name="Selected" args={{ value: "2027-03-14" }}>
	{#snippet template(args)}
		<div style="width: 260px"><DateInput {...args} /></div>
	{/snippet}
</Story>

<Story name="Disabled" args={{ value: "2027-03-14", disabled: true }}>
	{#snippet template(args)}
		<div style="width: 260px"><DateInput {...args} /></div>
	{/snippet}
</Story>

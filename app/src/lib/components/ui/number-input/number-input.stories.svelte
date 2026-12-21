<script module lang="ts">
	import { defineMeta } from "@storybook/addon-svelte-csf";
	import { NumberInput } from "./index.js";

	const { Story } = defineMeta({
		title: "ui/Number input",
		component: NumberInput,
		tags: ["autodocs"],
		argTypes: {
			min: { control: "number" },
			max: { control: "number" },
			step: { control: "number" },
			disabled: { control: "boolean" },
		},
		args: { min: 1, max: 65535, disabled: false },
	});
</script>

<Story name="Default" args={{ value: 8080 }}>
	{#snippet template(args)}
		<div style="width: 220px"><NumberInput {...args} /></div>
	{/snippet}
</Story>

<Story name="Empty" args={{ value: null, placeholder: "Unlimited", min: 0 }}>
	{#snippet template(args)}
		<div style="width: 220px"><NumberInput {...args} /></div>
	{/snippet}
</Story>

<Story name="Decimal step" args={{ value: 0.5, min: 0.5, step: 0.5 }}>
	{#snippet template(args)}
		<div style="width: 220px"><NumberInput {...args} /></div>
	{/snippet}
</Story>

<Story name="Disabled" args={{ value: 3, disabled: true }}>
	{#snippet template(args)}
		<div style="width: 220px"><NumberInput {...args} /></div>
	{/snippet}
</Story>

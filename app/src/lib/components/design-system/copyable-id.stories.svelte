<script module lang="ts">
	import { defineMeta } from "@storybook/addon-svelte-csf";
	import CopyableId from "./copyable-id.svelte";

	const { Story } = defineMeta({
		title: "Design System/Copyable ID",
		component: CopyableId,
		tags: ["autodocs"],
	});

	const ID = "81760aad-de26-43e7-bb86-83a7e8f7bdbd";
</script>

<Story asChild name="Full">
	<div class="cx-root" style="padding: 24px"><CopyableId id={ID} /></div>
</Story>

<Story asChild name="Short">
	<div class="cx-root" style="padding: 24px"><CopyableId id={ID} short /></div>
</Story>

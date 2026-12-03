<script module lang="ts">
	import { defineMeta } from "@storybook/addon-svelte-csf";
	import { mockApi } from "$lib/story-mocks/api-mock";
	import { signedInPage } from "$lib/story-mocks/app-state";
	import AppLayout from "../+layout.svelte";
	import NodesPage from "./+page.svelte";

	const { Story } = defineMeta({
		title: "Pages/Hardware/Nodes",
		parameters: { layout: "fullscreen", ...signedInPage("/nodes") },
		beforeEach: () => mockApi(),
	});
</script>

<Story name="Default">
	<AppLayout><NodesPage /></AppLayout>
</Story>

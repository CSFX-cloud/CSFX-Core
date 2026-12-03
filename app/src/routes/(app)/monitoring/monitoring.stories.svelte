<script module lang="ts">
	import { defineMeta } from "@storybook/addon-svelte-csf";
	import { mockApi } from "$lib/story-mocks/api-mock";
	import { signedInPage } from "$lib/story-mocks/app-state";
	import AppLayout from "../+layout.svelte";
	import TopologyPage from "./+page.svelte";

	const { Story } = defineMeta({
		title: "Pages/Monitoring/Topology",
		parameters: { layout: "fullscreen", ...signedInPage("/monitoring") },
		beforeEach: () => mockApi(),
	});
</script>

<Story name="Default">
	<AppLayout><TopologyPage /></AppLayout>
</Story>

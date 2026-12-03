<script module lang="ts">
	import { defineMeta } from "@storybook/addon-svelte-csf";
	import { mockApi } from "$lib/story-mocks/api-mock";
	import { signedInPage } from "$lib/story-mocks/app-state";
	import AppLayout from "../+layout.svelte";
	import LogsPage from "./+page.svelte";

	const { Story } = defineMeta({
		title: "Pages/Monitoring/Logs",
		parameters: { layout: "fullscreen", ...signedInPage("/logs") },
		beforeEach: () => mockApi(),
	});
</script>

<Story name="Default">
	<AppLayout><LogsPage /></AppLayout>
</Story>

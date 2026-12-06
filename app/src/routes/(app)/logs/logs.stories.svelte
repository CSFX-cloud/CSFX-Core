<script module lang="ts">
	import { defineMeta } from "@storybook/addon-svelte-csf";
	import { mockApi, storyApiRoutes } from "$lib/story-mocks/api-mock";
	import { logsRoutes } from "$lib/story-mocks/logs-fixtures";
	import { signedInPage } from "$lib/story-mocks/app-state";
	import AppLayout from "../+layout.svelte";
	import LogsPage from "./+page.svelte";

	const { Story } = defineMeta({
		title: "Pages/Monitoring/Logs",
		parameters: { layout: "fullscreen", ...signedInPage("/logs") },
		beforeEach: () => mockApi({ ...storyApiRoutes, ...logsRoutes }),
	});
</script>

<Story name="Default">
	<AppLayout><LogsPage /></AppLayout>
</Story>

<script module lang="ts">
	import { defineMeta } from "@storybook/addon-svelte-csf";
	import { mockApi, storyApiRoutes } from "$lib/story-mocks/api-mock";
	import { telemetryRoutes } from "$lib/story-mocks/telemetry-fixtures";
	import { signedInPage } from "$lib/story-mocks/app-state";
	import AppLayout from "../+layout.svelte";
	import LatencyPage from "./+page.svelte";

	const { Story } = defineMeta({
		title: "Pages/Monitoring/Latency",
		parameters: { layout: "fullscreen", ...signedInPage("/latency") },
		beforeEach: () => mockApi({ ...storyApiRoutes, ...telemetryRoutes }),
	});
</script>

<Story name="Default">
	<AppLayout><LatencyPage /></AppLayout>
</Story>

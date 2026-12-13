<script module lang="ts">
	import { defineMeta } from "@storybook/addon-svelte-csf";
	import { mockApi, storyApiRoutes } from "$lib/story-mocks/api-mock";
	import { logsRoutes } from "$lib/story-mocks/logs-fixtures";
	import { topologyRoutes } from "$lib/story-mocks/topology-fixtures";
	import { signedInPage } from "$lib/story-mocks/app-state";
	import AppLayout from "../+layout.svelte";
	import TopologyPage from "./+page.svelte";

	const { Story } = defineMeta({
		title: "Pages/Monitoring/Topology",
		parameters: { layout: "fullscreen", ...signedInPage("/monitoring") },
		beforeEach: () => mockApi({ ...storyApiRoutes, ...logsRoutes, ...topologyRoutes }),
	});
</script>

<Story name="Default">
	<AppLayout><TopologyPage /></AppLayout>
</Story>

<script module lang="ts">
	import { defineMeta } from "@storybook/addon-svelte-csf";
	import { mockApi, storyApiRoutes } from "$lib/story-mocks/api-mock";
	import { signedInPage } from "$lib/story-mocks/app-state";
	import { sampleNodes } from "$lib/story-mocks/cluster-fixtures";
	import AppLayout from "../+layout.svelte";
	import NodesPage from "./+page.svelte";

	const HOUR_MS = 3_600_000;
	const maintenance = sampleNodes.map((node, index) => (index === 1 ? { ...node, cordoned: true, maintenance_until: new Date(Date.now() + HOUR_MS).toISOString() } : node));

	const { Story } = defineMeta({
		title: "Pages/Hardware/Nodes",
		parameters: { layout: "fullscreen", ...signedInPage("/nodes") },
	});

	const withRoutes = (routes: Record<string, unknown>) => () => mockApi({ ...storyApiRoutes, ...routes });
</script>

<Story name="Default" beforeEach={withRoutes({})}>
	<AppLayout><NodesPage /></AppLayout>
</Story>

<Story name="Maintenance" beforeEach={withRoutes({ "/agents": maintenance })}>
	<AppLayout><NodesPage /></AppLayout>
</Story>

<Story name="Empty" beforeEach={withRoutes({ "/agents": [] })}>
	<AppLayout><NodesPage /></AppLayout>
</Story>

<script module lang="ts">
	import { defineMeta } from "@storybook/addon-svelte-csf";
	import { mockApi, storyApiRoutes } from "$lib/story-mocks/api-mock";
	import { signedInPage } from "$lib/story-mocks/app-state";
	import { sampleNodes } from "$lib/story-mocks/cluster-fixtures";
	import AppLayout from "../../+layout.svelte";
	import NodePage from "./+page.svelte";

	const HOUR_MS = 3_600_000;
	const [primary, , offline] = sampleNodes;
	const maintenanceNode = { ...primary, cordoned: true, maintenance_until: new Date(Date.now() + 2 * HOUR_MS).toISOString() };

	const { Story } = defineMeta({
		title: "Pages/Hardware/Node",
		parameters: { layout: "fullscreen" },
	});

	const pageFor = (id: string, tab = "summary") => signedInPage(`/nodes/${id}?tab=${tab}`, { id });
	const withRoutes = (routes: Record<string, unknown>) => () => mockApi({ ...storyApiRoutes, ...routes });
	const withoutPath = (path: string) => () => mockApi(Object.fromEntries(Object.entries(storyApiRoutes).filter(([key]) => key !== path)));
</script>

<Story name="Summary" parameters={pageFor(primary.id)} beforeEach={withRoutes({})}>
	<AppLayout><NodePage /></AppLayout>
</Story>

<Story name="Hardware" parameters={pageFor(primary.id, "hardware")} beforeEach={withRoutes({})}>
	<AppLayout><NodePage /></AppLayout>
</Story>

<Story name="Storage" parameters={pageFor(primary.id, "storage")} beforeEach={withRoutes({})}>
	<AppLayout><NodePage /></AppLayout>
</Story>

<Story name="Workloads" parameters={pageFor(primary.id, "workloads")} beforeEach={withRoutes({})}>
	<AppLayout><NodePage /></AppLayout>
</Story>

<Story name="Network" parameters={pageFor(primary.id, "network")} beforeEach={withRoutes({})}>
	<AppLayout><NodePage /></AppLayout>
</Story>

<Story name="Alerts" parameters={pageFor(primary.id, "alerts")} beforeEach={withRoutes({})}>
	<AppLayout><NodePage /></AppLayout>
</Story>

<Story name="Cordoned in maintenance" parameters={pageFor(primary.id)} beforeEach={withRoutes({ [`/agents/${primary.id}`]: maintenanceNode })}>
	<AppLayout><NodePage /></AppLayout>
</Story>

<Story name="Offline" parameters={pageFor(offline.id, "hardware")} beforeEach={withoutPath(`/agents/${offline.id}/metrics/latest`)}>
	<AppLayout><NodePage /></AppLayout>
</Story>

<Story name="No workloads" parameters={pageFor(primary.id, "workloads")} beforeEach={withRoutes({ "/workloads": [] })}>
	<AppLayout><NodePage /></AppLayout>
</Story>

<Story name="No disks" parameters={pageFor(primary.id, "storage")} beforeEach={withRoutes({ [`/agents/${primary.id}/disks`]: [] })}>
	<AppLayout><NodePage /></AppLayout>
</Story>

<Story name="Not found" parameters={pageFor("00000000-0000-4000-8000-000000000000")} beforeEach={withRoutes({})}>
	<AppLayout><NodePage /></AppLayout>
</Story>

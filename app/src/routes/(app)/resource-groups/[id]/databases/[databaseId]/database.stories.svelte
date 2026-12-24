<script module lang="ts">
	import { defineMeta } from "@storybook/addon-svelte-csf";
	import { mockApi } from "$lib/story-mocks/api-mock";
	import { signedInPage } from "$lib/story-mocks/app-state";
	import { DATABASE_ID, DATABASE_PATH, databaseRoutes, databaseWith, emptySchema } from "$lib/story-mocks/database-fixtures";
	import { clickElements } from "$lib/story-mocks/play";
	import ResourceGroupContext from "$lib/story-mocks/resource-group-context.svelte";
	import { GROUP_ID } from "$lib/story-mocks/resource-group-fixtures";
	import AppLayout from "../../../../+layout.svelte";
	import DatabasePage from "./+page.svelte";

	const { Story } = defineMeta({
		title: "Pages/Resources/PostgreSQL database",
		parameters: { layout: "fullscreen", ...signedInPage(DATABASE_PATH, { id: GROUP_ID, databaseId: DATABASE_ID }) },
		beforeEach: () => mockApi(databaseRoutes),
	});

	const openTab = (position: number) => clickElements(`.cx-page-tabs button:nth-child(${position})`);
	const runSql = async (context: { canvasElement: HTMLElement }) => {
		await openTab(3)(context);
		await clickElements(".dbs-sql__run")(context);
	};
	const withRoutes = (routes: Record<string, unknown>) => () => mockApi(routes);
</script>

<Story name="Overview">
	<AppLayout><ResourceGroupContext><DatabasePage /></ResourceGroupContext></AppLayout>
</Story>

<Story name="Tables" play={openTab(2)}>
	<AppLayout><ResourceGroupContext><DatabasePage /></ResourceGroupContext></AppLayout>
</Story>

<Story name="SQL editor" play={runSql}>
	<AppLayout><ResourceGroupContext><DatabasePage /></ResourceGroupContext></AppLayout>
</Story>

<Story name="Schema graph" play={openTab(4)}>
	<AppLayout><ResourceGroupContext><DatabasePage /></ResourceGroupContext></AppLayout>
</Story>

<Story name="Replication" play={openTab(5)}>
	<AppLayout><ResourceGroupContext><DatabasePage /></ResourceGroupContext></AppLayout>
</Story>

<Story name="Backups" play={openTab(6)}>
	<AppLayout><ResourceGroupContext><DatabasePage /></ResourceGroupContext></AppLayout>
</Story>

<Story name="Performance" play={openTab(7)}>
	<AppLayout><ResourceGroupContext><DatabasePage /></ResourceGroupContext></AppLayout>
</Story>

<Story name="Connect" play={openTab(8)}>
	<AppLayout><ResourceGroupContext><DatabasePage /></ResourceGroupContext></AppLayout>
</Story>

<Story name="Scaling" play={openTab(9)}>
	<AppLayout><ResourceGroupContext><DatabasePage /></ResourceGroupContext></AppLayout>
</Story>

<Story name="No tables" beforeEach={withRoutes({ ...databaseRoutes, [`${DATABASE_PATH}/schema`]: emptySchema })} play={openTab(2)}>
	<AppLayout><ResourceGroupContext><DatabasePage /></ResourceGroupContext></AppLayout>
</Story>

<Story name="Provisioning" beforeEach={withRoutes(databaseWith({ status: "provisioning", status_reason: "1/3 nodes ready", host: null }))}>
	<AppLayout><ResourceGroupContext><DatabasePage /></ResourceGroupContext></AppLayout>
</Story>

<Story name="Degraded" beforeEach={withRoutes(databaseWith({ status: "degraded", status_reason: "2/3 database members healthy" }))}>
	<AppLayout><ResourceGroupContext><DatabasePage /></ResourceGroupContext></AppLayout>
</Story>

<Story name="Archived" beforeEach={withRoutes(databaseWith({ status: "archived", status_reason: "backups are kept until 2027-01-23", retirement: { requested_at: "2026-12-24T09:00:00", keep_until: "2027-01-23T09:00:00" }, nodes: [], host: null }))} play={openTab(6)}>
	<AppLayout><ResourceGroupContext><DatabasePage /></ResourceGroupContext></AppLayout>
</Story>

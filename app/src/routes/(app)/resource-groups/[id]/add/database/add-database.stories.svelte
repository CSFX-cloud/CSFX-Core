<script module lang="ts">
	import { defineMeta } from "@storybook/addon-svelte-csf";
	import { mockApi } from "$lib/story-mocks/api-mock";
	import { signedInPage } from "$lib/story-mocks/app-state";
	import { databaseRoutes } from "$lib/story-mocks/database-fixtures";
	import { clickElements } from "$lib/story-mocks/play";
	import ResourceGroupContext from "$lib/story-mocks/resource-group-context.svelte";
	import { GROUP_ID } from "$lib/story-mocks/resource-group-fixtures";
	import AppLayout from "../../../../+layout.svelte";
	import AddDatabasePage from "./+page.svelte";

	const { Story } = defineMeta({
		title: "Pages/Resources/Add PostgreSQL database",
		parameters: { layout: "fullscreen", ...signedInPage(`/resource-groups/${GROUP_ID}/add/database`) },
		beforeEach: () => mockApi(databaseRoutes),
	});
</script>

<Story name="Defaults">
	<AppLayout><ResourceGroupContext><AddDatabasePage /></ResourceGroupContext></AppLayout>
</Story>

<Story name="All options" play={clickElements(".dbs-advanced summary")}>
	<AppLayout><ResourceGroupContext><AddDatabasePage /></ResourceGroupContext></AppLayout>
</Story>

<script module lang="ts">
	import { defineMeta } from "@storybook/addon-svelte-csf";
	import { mockApi } from "$lib/story-mocks/api-mock";
	import { signedInPage } from "$lib/story-mocks/app-state";
	import { emptyGroupListApiRoutes, failingGroupListApiRoutes, groupListApiRoutes, healthyGroupListApiRoutes, partialGroupListApiRoutes } from "$lib/story-mocks/group-list-fixtures";
	import { clickElements } from "$lib/story-mocks/play";
	import AppLayout from "../+layout.svelte";
	import ResourceGroupsPage from "./+page.svelte";

	const { Story } = defineMeta({
		title: "Pages/Resources/Resource groups",
		parameters: { layout: "fullscreen", ...signedInPage("/resource-groups") },
	});
</script>

<Story name="Overview" beforeEach={() => mockApi(groupListApiRoutes)}>
	<AppLayout><ResourceGroupsPage /></AppLayout>
</Story>

<Story name="All healthy" beforeEach={() => mockApi(healthyGroupListApiRoutes)}>
	<AppLayout><ResourceGroupsPage /></AppLayout>
</Story>

<Story name="Attention filter" beforeEach={() => mockApi(groupListApiRoutes)} play={clickElements(".cx-health-pill")}>
	<AppLayout><ResourceGroupsPage /></AppLayout>
</Story>

<Story name="Selected rows" beforeEach={() => mockApi(groupListApiRoutes)} play={clickElements("tbody .cx-checkbox", 2)}>
	<AppLayout><ResourceGroupsPage /></AppLayout>
</Story>

<Story name="Create dialog" beforeEach={() => mockApi(groupListApiRoutes)} play={clickElements(".cx-page-header .cx-btn--primary")}>
	<AppLayout><ResourceGroupsPage /></AppLayout>
</Story>

<Story name="Partial data" beforeEach={() => mockApi(partialGroupListApiRoutes)}>
	<AppLayout><ResourceGroupsPage /></AppLayout>
</Story>

<Story name="Empty" beforeEach={() => mockApi(emptyGroupListApiRoutes)}>
	<AppLayout><ResourceGroupsPage /></AppLayout>
</Story>

<Story name="Error" beforeEach={() => mockApi(failingGroupListApiRoutes)}>
	<AppLayout><ResourceGroupsPage /></AppLayout>
</Story>

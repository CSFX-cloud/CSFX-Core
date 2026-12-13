<script module lang="ts">
	import { defineMeta } from "@storybook/addon-svelte-csf";
	import { allResourcesApiRoutes, emptyApiRoutes, failingApiRoutes, healthyApiRoutes } from "$lib/story-mocks/all-resources-fixtures";
	import { mockApi } from "$lib/story-mocks/api-mock";
	import { signedInPage } from "$lib/story-mocks/app-state";
	import { clickElements } from "$lib/story-mocks/play";
	import AppLayout from "../+layout.svelte";
	import AllResourcesPage from "./+page.svelte";

	const { Story } = defineMeta({
		title: "Pages/Resources/All resources",
		parameters: { layout: "fullscreen", ...signedInPage("/all-resources") },
	});
</script>

<Story name="Overview" beforeEach={() => mockApi(allResourcesApiRoutes)}>
	<AppLayout><AllResourcesPage /></AppLayout>
</Story>

<Story name="All healthy" beforeEach={() => mockApi(healthyApiRoutes)}>
	<AppLayout><AllResourcesPage /></AppLayout>
</Story>

<Story name="Attention filter" beforeEach={() => mockApi(allResourcesApiRoutes)} play={clickElements(".cx-health-pill")}>
	<AppLayout><AllResourcesPage /></AppLayout>
</Story>

<Story name="Selected rows" beforeEach={() => mockApi(allResourcesApiRoutes)} play={clickElements("tbody .cx-checkbox", 3)}>
	<AppLayout><AllResourcesPage /></AppLayout>
</Story>

<Story name="Empty" beforeEach={() => mockApi(emptyApiRoutes)}>
	<AppLayout><AllResourcesPage /></AppLayout>
</Story>

<Story name="Error" beforeEach={() => mockApi(failingApiRoutes)}>
	<AppLayout><AllResourcesPage /></AppLayout>
</Story>

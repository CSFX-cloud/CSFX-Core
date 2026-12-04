<script module lang="ts">
	import { defineMeta } from "@storybook/addon-svelte-csf";
	import { allResourcesApiRoutes, emptyApiRoutes, failingApiRoutes } from "$lib/story-mocks/all-resources-fixtures";
	import { mockApi } from "$lib/story-mocks/api-mock";
	import { signedInPage } from "$lib/story-mocks/app-state";
	import AppLayout from "../+layout.svelte";
	import ListPage from "./+page.svelte";

	const { Story } = defineMeta({
		title: "Pages/Resources/Virtual machines",
		parameters: { layout: "fullscreen", ...signedInPage("/virtual-machines") },
	});
</script>

<Story name="Overview" beforeEach={() => mockApi(allResourcesApiRoutes)}>
	<AppLayout><ListPage /></AppLayout>
</Story>

<Story name="Empty" beforeEach={() => mockApi(emptyApiRoutes)}>
	<AppLayout><ListPage /></AppLayout>
</Story>

<Story name="Error" beforeEach={() => mockApi(failingApiRoutes)}>
	<AppLayout><ListPage /></AppLayout>
</Story>

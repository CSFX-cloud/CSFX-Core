<script module lang="ts">
	import { defineMeta } from "@storybook/addon-svelte-csf";
	import { mockApi } from "$lib/story-mocks/api-mock";
	import { signedInPage } from "$lib/story-mocks/app-state";
	import { clickElements } from "$lib/story-mocks/play";
	import ResourceGroupContext from "$lib/story-mocks/resource-group-context.svelte";
	import { GROUP_ID } from "$lib/story-mocks/resource-group-fixtures";
	import AppLayout from "../../../+layout.svelte";
	import AddResourcePage from "./+page.svelte";

	const { Story } = defineMeta({
		title: "Pages/Resources/Add resource",
		parameters: { layout: "fullscreen", ...signedInPage(`/resource-groups/${GROUP_ID}/add`) },
		beforeEach: () => mockApi(),
	});
</script>

<Story name="Overview">
	<AppLayout><ResourceGroupContext><AddResourcePage /></ResourceGroupContext></AppLayout>
</Story>

<Story name="Category filter" play={clickElements(".cx-page-tabs button", 3)}>
	<AppLayout><ResourceGroupContext><AddResourcePage /></ResourceGroupContext></AppLayout>
</Story>

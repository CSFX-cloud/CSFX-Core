<script module lang="ts">
	import { defineMeta } from "@storybook/addon-svelte-csf";
	import { mockApi } from "$lib/story-mocks/api-mock";
	import { signedInPage } from "$lib/story-mocks/app-state";
	import ResourceGroupContext from "$lib/story-mocks/resource-group-context.svelte";
	import { GROUP_ID } from "$lib/story-mocks/resource-group-fixtures";
	import AppLayout from "../../../../+layout.svelte";
	import AddContainerPage from "./+page.svelte";

	const { Story } = defineMeta({
		title: "Pages/Resources/Add container",
		parameters: { layout: "fullscreen", ...signedInPage(`/resource-groups/${GROUP_ID}/add/container`) },
		beforeEach: () => mockApi(),
	});
</script>

<Story name="Default">
	<AppLayout><ResourceGroupContext><AddContainerPage /></ResourceGroupContext></AppLayout>
</Story>

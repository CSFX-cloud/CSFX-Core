<script module lang="ts">
	import { defineMeta } from "@storybook/addon-svelte-csf";
	import { mockApi } from "$lib/story-mocks/api-mock";
	import { signedInPage } from "$lib/story-mocks/app-state";
	import { GROUP_ID } from "$lib/story-mocks/resource-group-fixtures";
	import AppSidebar from "./app-sidebar.svelte";

	const { Story } = defineMeta({
		title: "Shell/Sidebar",
		component: AppSidebar,
		parameters: { layout: "fullscreen" },
		beforeEach: () => mockApi(),
	});
</script>

<Story asChild name="Resources section" parameters={signedInPage(`/resource-groups/${GROUP_ID}`)}>
	<div class="cx-root"><AppSidebar /></div>
</Story>

<Story asChild name="Home with favorites" parameters={signedInPage("/")}>
	<div class="cx-root"><AppSidebar /></div>
</Story>

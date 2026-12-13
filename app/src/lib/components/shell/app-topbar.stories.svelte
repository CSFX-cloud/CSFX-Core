<script module lang="ts">
	import { defineMeta } from "@storybook/addon-svelte-csf";
	import { mockApi } from "$lib/story-mocks/api-mock";
	import { signedInPage } from "$lib/story-mocks/app-state";
	import { clickElements } from "$lib/story-mocks/play";
	import { GROUP_ID } from "$lib/story-mocks/resource-group-fixtures";
	import AppTopbar from "./app-topbar.svelte";

	const { Story } = defineMeta({
		title: "Shell/Topbar",
		component: AppTopbar,
		parameters: { layout: "fullscreen", ...signedInPage(`/resource-groups/${GROUP_ID}`) },
		beforeEach: () => mockApi(),
	});
</script>

<Story asChild name="Inside a resource group">
	<div class="cx-root" style="min-height: 320px"><AppTopbar /></div>
</Story>

<Story asChild name="Outside a resource group" parameters={signedInPage("/virtual-machines")}>
	<div class="cx-root" style="min-height: 320px"><AppTopbar /></div>
</Story>

<Story asChild name="Context switcher open" play={clickElements(".ctx-sw")}>
	<div class="cx-root" style="min-height: 320px"><AppTopbar /></div>
</Story>

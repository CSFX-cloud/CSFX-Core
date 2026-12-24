<script module lang="ts">
	import { defineMeta } from "@storybook/addon-svelte-csf";
	import { mockApi, storyApiRoutes } from "$lib/story-mocks/api-mock";
	import { signedInPage } from "$lib/story-mocks/app-state";
	import { FUNCTION_ID, functionRoutes } from "$lib/story-mocks/function-fixtures";
	import ResourceGroupContext from "$lib/story-mocks/resource-group-context.svelte";
	import { GROUP_ID } from "$lib/story-mocks/resource-group-fixtures";
	import AppLayout from "../../../../+layout.svelte";
	import FunctionPage from "./+page.svelte";

	const path = `/resource-groups/${GROUP_ID}/function/${FUNCTION_ID}`;
	const onTab = (tab: string) => signedInPage(`${path}?tab=${tab}`, { functionId: FUNCTION_ID });

	const { Story } = defineMeta({
		title: "Pages/Resources/Function",
		parameters: { layout: "fullscreen", ...onTab("overview") },
		beforeEach: () => mockApi({ ...storyApiRoutes, ...functionRoutes(GROUP_ID) }),
	});
</script>

<Story name="Overview">
	<AppLayout><ResourceGroupContext><FunctionPage /></ResourceGroupContext></AppLayout>
</Story>

<Story name="Code" parameters={onTab("code")}>
	<AppLayout><ResourceGroupContext><FunctionPage /></ResourceGroupContext></AppLayout>
</Story>

<Story name="Test" parameters={onTab("test")}>
	<AppLayout><ResourceGroupContext><FunctionPage /></ResourceGroupContext></AppLayout>
</Story>

<Story name="Logs" parameters={onTab("logs")}>
	<AppLayout><ResourceGroupContext><FunctionPage /></ResourceGroupContext></AppLayout>
</Story>

<Story name="Versions" parameters={onTab("versions")}>
	<AppLayout><ResourceGroupContext><FunctionPage /></ResourceGroupContext></AppLayout>
</Story>

<Story name="Triggers" parameters={onTab("triggers")}>
	<AppLayout><ResourceGroupContext><FunctionPage /></ResourceGroupContext></AppLayout>
</Story>

<Story name="Settings" parameters={onTab("settings")}>
	<AppLayout><ResourceGroupContext><FunctionPage /></ResourceGroupContext></AppLayout>
</Story>

<script module lang="ts">
	import { defineMeta } from "@storybook/addon-svelte-csf";
	import { mockApi, storyApiRoutes } from "$lib/story-mocks/api-mock";
	import { signedInPage } from "$lib/story-mocks/app-state";
	import AppLayout from "../../../+layout.svelte";
	import SettingsLayout from "../+layout.svelte";
	import PatchNotesPage from "./+page.svelte";

	const { Story } = defineMeta({
		title: "Pages/Settings/Patch notes",
		parameters: { layout: "fullscreen", ...signedInPage("/admin/settings/patch-notes") },
	});

	const withRoutes = (routes: Record<string, unknown>) => () => mockApi({ ...storyApiRoutes, ...routes });
</script>

<Story name="Default" beforeEach={withRoutes({})}>
	<AppLayout><SettingsLayout><PatchNotesPage /></SettingsLayout></AppLayout>
</Story>


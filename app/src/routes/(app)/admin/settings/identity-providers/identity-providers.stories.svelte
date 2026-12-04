<script module lang="ts">
	import { defineMeta } from "@storybook/addon-svelte-csf";
	import { mockApi, storyApiRoutes } from "$lib/story-mocks/api-mock";
	import { signedInPage } from "$lib/story-mocks/app-state";
	import { clickElements } from "$lib/story-mocks/play";
	import AppLayout from "../../../+layout.svelte";
	import SettingsLayout from "../+layout.svelte";
	import IdentityProvidersPage from "./+page.svelte";

	const { Story } = defineMeta({
		title: "Pages/Settings/Identity providers",
		parameters: { layout: "fullscreen", ...signedInPage("/admin/settings/identity-providers") },
	});

	const withRoutes = (routes: Record<string, unknown>) => () => mockApi({ ...storyApiRoutes, ...routes });
</script>

<Story name="Default" beforeEach={withRoutes({})}>
	<AppLayout><SettingsLayout><IdentityProvidersPage /></SettingsLayout></AppLayout>
</Story>

<Story name="Empty" beforeEach={withRoutes({ "/identity-providers": [] })}>
	<AppLayout><SettingsLayout><IdentityProvidersPage /></SettingsLayout></AppLayout>
</Story>

<Story name="Add provider" beforeEach={withRoutes({})} play={clickElements(".st-head .cx-btn--primary")}>
	<AppLayout><SettingsLayout><IdentityProvidersPage /></SettingsLayout></AppLayout>
</Story>

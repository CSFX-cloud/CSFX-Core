<script module lang="ts">
	import { defineMeta } from "@storybook/addon-svelte-csf";
	import { mockApi, storyApiRoutes } from "$lib/story-mocks/api-mock";
	import { signedInPage } from "$lib/story-mocks/app-state";
	import AppLayout from "../../../+layout.svelte";
	import SettingsLayout from "../+layout.svelte";
	import VaultPage from "./+page.svelte";

	const { Story } = defineMeta({
		title: "Pages/Settings/Vaults",
		parameters: { layout: "fullscreen", ...signedInPage("/admin/settings/vault") },
	});

	const withRoutes = (routes: Record<string, unknown>) => () => mockApi({ ...storyApiRoutes, ...routes });
</script>

<Story name="Default" beforeEach={withRoutes({})}>
	<AppLayout><SettingsLayout><VaultPage /></SettingsLayout></AppLayout>
</Story>

<Story name="No rule" beforeEach={withRoutes({ "/admin/settings/vault": { secret_name_pattern: null } })}>
	<AppLayout><SettingsLayout><VaultPage /></SettingsLayout></AppLayout>
</Story>

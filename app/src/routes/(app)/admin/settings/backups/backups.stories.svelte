<script module lang="ts">
	import { defineMeta } from "@storybook/addon-svelte-csf";
	import { mockApi, storyApiRoutes } from "$lib/story-mocks/api-mock";
	import { signedInPage } from "$lib/story-mocks/app-state";
	import AppLayout from "../../../+layout.svelte";
	import SettingsLayout from "../+layout.svelte";
	import BackupsPage from "./+page.svelte";

	const { Story } = defineMeta({
		title: "Pages/Settings/Backups",
		parameters: { layout: "fullscreen", ...signedInPage("/admin/settings/backups") },
	});

	const withRoutes = (routes: Record<string, unknown>) => () => mockApi({ ...storyApiRoutes, ...routes });
</script>

<Story name="Default" beforeEach={withRoutes({})}>
	<AppLayout><SettingsLayout><BackupsPage /></SettingsLayout></AppLayout>
</Story>

<Story name="Empty" beforeEach={withRoutes({ "/admin/export-targets": [], "/exports": [] })}>
	<AppLayout><SettingsLayout><BackupsPage /></SettingsLayout></AppLayout>
</Story>

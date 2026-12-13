<script module lang="ts">
	import { defineMeta } from "@storybook/addon-svelte-csf";
	import { mockApi, storyApiRoutes } from "$lib/story-mocks/api-mock";
	import { signedInPage } from "$lib/story-mocks/app-state";
	import AppLayout from "../../../+layout.svelte";
	import SettingsLayout from "../+layout.svelte";
	import NotificationsPage from "./+page.svelte";

	const { Story } = defineMeta({
		title: "Pages/Settings/Notifications",
		parameters: { layout: "fullscreen", ...signedInPage("/admin/settings/notifications") },
	});

	const withRoutes = (routes: Record<string, unknown>) => () => mockApi({ ...storyApiRoutes, ...routes });
</script>

<Story name="Default" beforeEach={withRoutes({})}>
	<AppLayout><SettingsLayout><NotificationsPage /></SettingsLayout></AppLayout>
</Story>

<Story name="Disabled" beforeEach={withRoutes({ "/admin/settings/notifications": { enabled: false, server_url: "https://ntfy.sh", topic: "", token_set: false, min_severity: "warning" } })}>
	<AppLayout><SettingsLayout><NotificationsPage /></SettingsLayout></AppLayout>
</Story>

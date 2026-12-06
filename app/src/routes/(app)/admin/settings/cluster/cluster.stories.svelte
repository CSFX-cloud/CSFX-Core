<script module lang="ts">
	import { defineMeta } from "@storybook/addon-svelte-csf";
	import { mockApi, storyApiRoutes } from "$lib/story-mocks/api-mock";
	import { signedInPage } from "$lib/story-mocks/app-state";
	import AppLayout from "../../../+layout.svelte";
	import SettingsLayout from "../+layout.svelte";
	import ClusterPage from "./+page.svelte";

	const { Story } = defineMeta({
		title: "Pages/Settings/Cluster",
		parameters: { layout: "fullscreen", ...signedInPage("/admin/settings/cluster") },
	});

	const withRoutes = (routes: Record<string, unknown>) => () => mockApi({ ...storyApiRoutes, ...routes });
</script>

<Story name="Default" beforeEach={withRoutes({})}>
	<AppLayout><SettingsLayout><ClusterPage /></SettingsLayout></AppLayout>
</Story>

<Story name="Not configured" beforeEach={withRoutes({ "/cluster/vip": { vip: null } })}>
	<AppLayout><SettingsLayout><ClusterPage /></SettingsLayout></AppLayout>
</Story>

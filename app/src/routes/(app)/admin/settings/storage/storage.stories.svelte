<script module lang="ts">
	import { defineMeta } from "@storybook/addon-svelte-csf";
	import { mockApi, storyApiRoutes } from "$lib/story-mocks/api-mock";
	import { signedInPage } from "$lib/story-mocks/app-state";
	import { cephInactive } from "$lib/story-mocks/settings-fixtures";
	import AppLayout from "../../../+layout.svelte";
	import SettingsLayout from "../+layout.svelte";
	import StoragePage from "./+page.svelte";

	const { Story } = defineMeta({
		title: "Pages/Settings/Storage",
		parameters: { layout: "fullscreen", ...signedInPage("/admin/settings/storage") },
	});

	const withRoutes = (routes: Record<string, unknown>) => () => mockApi({ ...storyApiRoutes, ...routes });
</script>

<Story name="Active" beforeEach={withRoutes({})}>
	<AppLayout><SettingsLayout><StoragePage /></SettingsLayout></AppLayout>
</Story>

<Story name="Local volumes" beforeEach={withRoutes({ "/storage/ceph": cephInactive, "/admin/settings/ceph": { osd_file_max_gb: 80 } })}>
	<AppLayout><SettingsLayout><StoragePage /></SettingsLayout></AppLayout>
</Story>

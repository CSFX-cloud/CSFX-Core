<script module lang="ts">
	import { defineMeta } from "@storybook/addon-svelte-csf";
	import { mockApi } from "$lib/story-mocks/api-mock";
	import { signedInPage } from "$lib/story-mocks/app-state";
	import { clickElements } from "$lib/story-mocks/play";
	import AppLayout from "../../../+layout.svelte";
	import SettingsLayout from "../+layout.svelte";
	import RolesPage from "./+page.svelte";

	const { Story } = defineMeta({
		title: "Pages/Settings/Roles",
		parameters: { layout: "fullscreen", ...signedInPage("/admin/settings/roles") },
		beforeEach: () => mockApi(),
	});
</script>

<Story name="Default">
	<AppLayout><SettingsLayout><RolesPage /></SettingsLayout></AppLayout>
</Story>

<Story name="Create role" play={clickElements(".st-head .cx-btn--primary")}>
	<AppLayout><SettingsLayout><RolesPage /></SettingsLayout></AppLayout>
</Story>

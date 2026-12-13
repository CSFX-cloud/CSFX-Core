<script module lang="ts">
	import { defineMeta } from "@storybook/addon-svelte-csf";
	import { mockApi } from "$lib/story-mocks/api-mock";
	import { signedInPage } from "$lib/story-mocks/app-state";
	import { clickElements } from "$lib/story-mocks/play";
	import AppLayout from "../../../+layout.svelte";
	import SettingsLayout from "../+layout.svelte";
	import UsersPage from "./+page.svelte";

	const { Story } = defineMeta({
		title: "Pages/Settings/Users",
		parameters: { layout: "fullscreen", ...signedInPage("/admin/settings/users") },
		beforeEach: () => mockApi(),
	});
</script>

<Story name="Default">
	<AppLayout><SettingsLayout><UsersPage /></SettingsLayout></AppLayout>
</Story>

<Story name="Create user" play={clickElements(".st-head .cx-btn--primary")}>
	<AppLayout><SettingsLayout><UsersPage /></SettingsLayout></AppLayout>
</Story>

<Story name="Edit user" play={clickElements("td .rs-link", 2)}>
	<AppLayout><SettingsLayout><UsersPage /></SettingsLayout></AppLayout>
</Story>

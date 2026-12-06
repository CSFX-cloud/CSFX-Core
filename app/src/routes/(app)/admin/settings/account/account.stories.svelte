<script module lang="ts">
	import { defineMeta } from "@storybook/addon-svelte-csf";
	import { mockApi } from "$lib/story-mocks/api-mock";
	import { signedInPage } from "$lib/story-mocks/app-state";
	import AppLayout from "../../../+layout.svelte";
	import SettingsLayout from "../+layout.svelte";
	import AccountPage from "./+page.svelte";

	const { Story } = defineMeta({
		title: "Pages/Settings/Account",
		parameters: { layout: "fullscreen", ...signedInPage("/admin/settings/account") },
		beforeEach: () => mockApi(),
	});
</script>

<Story name="Default">
	<AppLayout><SettingsLayout><AccountPage /></SettingsLayout></AppLayout>
</Story>

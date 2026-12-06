<script module lang="ts">
	import { defineMeta } from "@storybook/addon-svelte-csf";
	import { mockApi } from "$lib/story-mocks/api-mock";
	import { signedInPage } from "$lib/story-mocks/app-state";
	import AppLayout from "../../../+layout.svelte";
	import SettingsLayout from "../+layout.svelte";
	import GeneralPage from "./+page.svelte";

	const { Story } = defineMeta({
		title: "Pages/Settings/General",
		parameters: { layout: "fullscreen", ...signedInPage("/admin/settings/general") },
		beforeEach: () => mockApi(),
	});
</script>

<Story name="Default">
	<AppLayout><SettingsLayout><GeneralPage /></SettingsLayout></AppLayout>
</Story>

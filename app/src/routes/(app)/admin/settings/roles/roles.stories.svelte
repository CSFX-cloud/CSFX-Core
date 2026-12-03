<script module lang="ts">
	import { defineMeta } from "@storybook/addon-svelte-csf";
	import { mockApi } from "$lib/story-mocks/api-mock";
	import { signedInPage } from "$lib/story-mocks/app-state";
	import AppLayout from "../../../+layout.svelte";
	import RolesPage from "./+page.svelte";

	const { Story } = defineMeta({
		title: "Pages/Settings/Roles",
		parameters: { layout: "fullscreen", ...signedInPage("/admin/settings/roles") },
		beforeEach: () => mockApi(),
	});
</script>

<Story name="Default">
	<AppLayout><RolesPage /></AppLayout>
</Story>

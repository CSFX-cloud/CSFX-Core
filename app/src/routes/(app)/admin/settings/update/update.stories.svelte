<script module lang="ts">
	import { defineMeta } from "@storybook/addon-svelte-csf";
	import { mockApi } from "$lib/story-mocks/api-mock";
	import { signedInPage } from "$lib/story-mocks/app-state";
	import AppLayout from "../../../+layout.svelte";
	import UpdatesPage from "./+page.svelte";

	const { Story } = defineMeta({
		title: "Pages/Ops/Updates",
		parameters: { layout: "fullscreen", ...signedInPage("/admin/settings/update") },
		beforeEach: () => mockApi(),
	});
</script>

<Story name="Default">
	<AppLayout><UpdatesPage /></AppLayout>
</Story>

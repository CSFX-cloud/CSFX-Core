<script module lang="ts">
	import { defineMeta } from "@storybook/addon-svelte-csf";
	import { mockApi } from "$lib/story-mocks/api-mock";
	import { signedInPage } from "$lib/story-mocks/app-state";
	import AppLayout from "../+layout.svelte";
	import NotificationsPage from "./+page.svelte";

	const { Story } = defineMeta({
		title: "Pages/Home/Notifications",
		parameters: { layout: "fullscreen", ...signedInPage("/notifications") },
		beforeEach: () => mockApi(),
	});
</script>

<Story name="Default">
	<AppLayout><NotificationsPage /></AppLayout>
</Story>

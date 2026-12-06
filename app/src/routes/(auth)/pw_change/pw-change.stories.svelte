<script module lang="ts">
	import { defineMeta } from "@storybook/addon-svelte-csf";
	import { mockApi } from "$lib/story-mocks/api-mock";
	import { signedOutPage } from "$lib/story-mocks/app-state";
	import AuthLayout from "../+layout.svelte";
	import AuthPage from "./+page.svelte";

	const routes = { "/setup/status": { state: "ready", version: "0.42.0", ca_fingerprint: null }, "/auth/providers": [] };

	const { Story } = defineMeta({
		title: "Pages/Auth/Password change",
		parameters: { layout: "fullscreen", ...signedOutPage("/pw_change") },
		beforeEach: () => mockApi(routes),
	});
</script>

<Story name="Default">
	<AuthLayout><AuthPage /></AuthLayout>
</Story>

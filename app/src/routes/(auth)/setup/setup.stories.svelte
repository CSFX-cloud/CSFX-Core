<script module lang="ts">
	import { defineMeta } from "@storybook/addon-svelte-csf";
	import { mockApi } from "$lib/story-mocks/api-mock";
	import { signedOutPage } from "$lib/story-mocks/app-state";
	import AuthLayout from "../+layout.svelte";
	import AuthPage from "./+page.svelte";

	const routes = { "/setup/status": { state: "setup_required", version: "0.42.0", ca_fingerprint: "AB:CD:EF:01:23:45:67:89:AB:CD:EF:01:23:45:67:89:AB:CD:EF:01:23:45:67:89:AB:CD:EF:01:23:45:67:89" }, "/auth/providers": [] };

	const { Story } = defineMeta({
		title: "Pages/Auth/Setup",
		parameters: { layout: "fullscreen", ...signedOutPage("/setup") },
		beforeEach: () => mockApi(routes),
	});
</script>

<Story name="Default">
	<AuthLayout><AuthPage /></AuthLayout>
</Story>

<script module lang="ts">
	import { defineMeta } from "@storybook/addon-svelte-csf";
	import { mockApi } from "$lib/story-mocks/api-mock";
	import { signedOutPage } from "$lib/story-mocks/app-state";
	import { pendingLogin } from "$lib/auth/pending-login";
	import AuthLayout from "../+layout.svelte";
	import AuthPage from "./+page.svelte";

	const routes = { "/setup/status": { state: "ready", version: "0.42.0", ca_fingerprint: null }, "/auth/providers": [] };

	const { Story } = defineMeta({
		title: "Pages/Auth/Two-factor code",
		parameters: { layout: "fullscreen", ...signedOutPage("/otp") },
		beforeEach: () => {
			pendingLogin.set("admin", "story-password");
			const restore = mockApi(routes);
			return () => {
				restore();
				pendingLogin.clear();
			};
		},
	});
</script>

<Story name="Default">
	<AuthLayout><AuthPage /></AuthLayout>
</Story>

<script module lang="ts">
	import { defineMeta } from "@storybook/addon-svelte-csf";
	import { mockApi } from "$lib/story-mocks/api-mock";
	import { signedOutPage } from "$lib/story-mocks/app-state";
	import AuthLayout from "../+layout.svelte";
	import AuthPage from "./+page.svelte";

	const routes = { "/setup/status": { state: "ready", version: "0.42.0", ca_fingerprint: null }, "/auth/providers": [] };
	const ssoProviders = [
		{ slug: "keycloak", display_name: "Keycloak" },
		{ slug: "entra", display_name: "Microsoft Entra ID" },
	];

	const { Story } = defineMeta({
		title: "Pages/Auth/Login",
		parameters: { layout: "fullscreen", ...signedOutPage("/login") },
		beforeEach: () => mockApi(routes),
	});
</script>

<Story name="Default">
	<AuthLayout><AuthPage /></AuthLayout>
</Story>

<Story name="With SSO providers" beforeEach={() => mockApi({ ...routes, "/auth/providers": ssoProviders })}>
	<AuthLayout><AuthPage /></AuthLayout>
</Story>

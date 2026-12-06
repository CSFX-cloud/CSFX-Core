<script module lang="ts">
	import { defineMeta } from "@storybook/addon-svelte-csf";
	import { signedOutPage } from "$lib/story-mocks/app-state";
	import AuthLayout from "../../+layout.svelte";
	import AuthPage from "./+page.svelte";

	const { Story } = defineMeta({
		title: "Pages/Auth/SSO callback",
		parameters: { layout: "fullscreen", ...signedOutPage("/login/callback") },
	});
</script>

<Story name="Default">
	<AuthLayout><AuthPage /></AuthLayout>
</Story>

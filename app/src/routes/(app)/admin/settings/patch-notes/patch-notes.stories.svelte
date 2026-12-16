<script module lang="ts">
	import { defineMeta } from "@storybook/addon-svelte-csf";
	import { mockApi, storyApiRoutes } from "$lib/story-mocks/api-mock";
	import { signedInPage } from "$lib/story-mocks/app-state";
	import { expect, userEvent, within } from "storybook/test";
	import AppLayout from "../../../+layout.svelte";
	import SettingsLayout from "../+layout.svelte";
	import PatchNotesPage from "./+page.svelte";

	const { Story } = defineMeta({
		title: "Pages/Settings/Patch notes",
		parameters: { layout: "fullscreen", ...signedInPage("/admin/settings/patch-notes") },
	});

	const withRoutes = (routes: Record<string, unknown>) => () => mockApi({ ...storyApiRoutes, ...routes });

	const openSbom = async ({ canvasElement }: { canvasElement: HTMLElement }) => {
		const page = within(canvasElement.ownerDocument.body);
		await userEvent.click((await page.findAllByRole("button", { name: "SBOM" }))[1]);
		await expect(await page.findByText("3 of 3 packages")).toBeInTheDocument();
		await userEvent.type(page.getByRole("searchbox", { name: "Filter packages" }), "tokio");
		await expect(await page.findByText("1 of 3 packages")).toBeInTheDocument();
	};
</script>

<Story name="Default" beforeEach={withRoutes({})}>
	<AppLayout><SettingsLayout><PatchNotesPage /></SettingsLayout></AppLayout>
</Story>


<Story name="SBOM" beforeEach={withRoutes({})} play={openSbom}>
	<AppLayout><SettingsLayout><PatchNotesPage /></SettingsLayout></AppLayout>
</Story>

<script module lang="ts">
	import { defineMeta } from "@storybook/addon-svelte-csf";
	import { expect, userEvent, within } from "storybook/test";
	import { mockApi } from "$lib/story-mocks/api-mock";
	import { mockWorkloadSocket } from "$lib/story-mocks/workload-streams";
	import { clickElements } from "$lib/story-mocks/play";
	import { signedInPage } from "$lib/story-mocks/app-state";
	import ResourceGroupContext from "$lib/story-mocks/resource-group-context.svelte";
	import { GROUP_ID, sampleWorkloads } from "$lib/story-mocks/resource-group-fixtures";
	import AppLayout from "../../../../+layout.svelte";
	import ContainerPage from "./+page.svelte";

	const { Story } = defineMeta({
		title: "Pages/Resources/Container",
		parameters: { layout: "fullscreen" },
		beforeEach: () => {
			const restoreApi = mockApi();
			const restoreSocket = mockWorkloadSocket();
			return () => {
				restoreApi();
				restoreSocket();
			};
		},
	});

	const openDeleteDialog = async ({ canvasElement }: { canvasElement: HTMLElement }) => {
		const canvas = within(canvasElement);
		await userEvent.click(await canvas.findByRole("button", { name: "Delete" }));
		await expect(await canvas.findByLabelText(/to confirm/)).toBeVisible();
	};

	const pageFor = (index: number) => signedInPage(`/resource-groups/${GROUP_ID}/container/${sampleWorkloads[index].id}`, { workloadId: sampleWorkloads[index].id });
</script>

<Story name="Running" parameters={pageFor(0)}>
	<AppLayout><ResourceGroupContext><ContainerPage /></ResourceGroupContext></AppLayout>
</Story>

<Story name="Shell" parameters={pageFor(0)} play={clickElements(".cx-page-tabs button", 2)}>
	<AppLayout><ResourceGroupContext><ContainerPage /></ResourceGroupContext></AppLayout>
</Story>

<Story name="Performance" parameters={pageFor(0)} play={clickElements(".cx-page-tabs button", 3)}>
	<AppLayout><ResourceGroupContext><ContainerPage /></ResourceGroupContext></AppLayout>
</Story>

<Story name="Network" parameters={pageFor(0)} play={clickElements(".cx-page-tabs button", 4)}>
	<AppLayout><ResourceGroupContext><ContainerPage /></ResourceGroupContext></AppLayout>
</Story>

<Story name="Storage" parameters={pageFor(0)} play={clickElements(".cx-page-tabs button", 5)}>
	<AppLayout><ResourceGroupContext><ContainerPage /></ResourceGroupContext></AppLayout>
</Story>

<Story name="Settings" parameters={pageFor(0)} play={clickElements(".cx-page-tabs button", 6)}>
	<AppLayout><ResourceGroupContext><ContainerPage /></ResourceGroupContext></AppLayout>
</Story>

<Story name="Stopped" parameters={pageFor(2)}>
	<AppLayout><ResourceGroupContext><ContainerPage /></ResourceGroupContext></AppLayout>
</Story>

<Story name="Failed" parameters={pageFor(3)}>
	<AppLayout><ResourceGroupContext><ContainerPage /></ResourceGroupContext></AppLayout>
</Story>

<Story name="Delete dialog" parameters={pageFor(0)} play={openDeleteDialog}>
	<AppLayout><ResourceGroupContext><ContainerPage /></ResourceGroupContext></AppLayout>
</Story>

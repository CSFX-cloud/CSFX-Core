<script module lang="ts">
	import { defineMeta } from "@storybook/addon-svelte-csf";
	import { expect, userEvent, within } from "storybook/test";
	import { mockApi } from "$lib/story-mocks/api-mock";
	import { mockWorkloadSocket } from "$lib/story-mocks/workload-streams";
	import { clickElements } from "$lib/story-mocks/play";
	import { signedInPage } from "$lib/story-mocks/app-state";
	import ResourceGroupContext from "$lib/story-mocks/resource-group-context.svelte";
	import { GROUP_ID, sampleVms } from "$lib/story-mocks/resource-group-fixtures";
	import type { Workload } from "$lib/api/resource-groups";
	import AppLayout from "../../../../+layout.svelte";
	import VmPage from "./+page.svelte";

	const { Story } = defineMeta({
		title: "Pages/Resources/Virtual machine",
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

	const pageFor = (vm: Workload) => signedInPage(`/resource-groups/${GROUP_ID}/vm/${vm.id}`, { workloadId: vm.id });
</script>

<Story name="Running" parameters={pageFor(sampleVms.running)}>
	<AppLayout><ResourceGroupContext><VmPage /></ResourceGroupContext></AppLayout>
</Story>

<Story name="Serial shell" parameters={pageFor(sampleVms.running)} play={clickElements(".cx-segmented button", 2)}>
	<AppLayout><ResourceGroupContext><VmPage /></ResourceGroupContext></AppLayout>
</Story>

<Story name="Stopped" parameters={pageFor(sampleVms.stopped)}>
	<AppLayout><ResourceGroupContext><VmPage /></ResourceGroupContext></AppLayout>
</Story>

<Story name="Performance" parameters={pageFor(sampleVms.running)} play={clickElements(".cx-page-tabs button", 2)}>
	<AppLayout><ResourceGroupContext><VmPage /></ResourceGroupContext></AppLayout>
</Story>

<Story name="Details" parameters={pageFor(sampleVms.running)} play={clickElements(".cx-page-tabs button", 3)}>
	<AppLayout><ResourceGroupContext><VmPage /></ResourceGroupContext></AppLayout>
</Story>

<Story name="Settings" parameters={pageFor(sampleVms.running)} play={clickElements(".cx-page-tabs button", 4)}>
	<AppLayout><ResourceGroupContext><VmPage /></ResourceGroupContext></AppLayout>
</Story>

<Story name="Delete dialog" parameters={pageFor(sampleVms.running)} play={openDeleteDialog}>
	<AppLayout><ResourceGroupContext><VmPage /></ResourceGroupContext></AppLayout>
</Story>

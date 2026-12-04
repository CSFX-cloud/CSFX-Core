<script module lang="ts">
	import { defineMeta } from "@storybook/addon-svelte-csf";
	import { mockApi } from "$lib/story-mocks/api-mock";
	import { signedInPage } from "$lib/story-mocks/app-state";
	import { GROUP_ID, sampleGroup, sampleVolumes, sampleWorkloads, usageHistory } from "$lib/story-mocks/resource-group-fixtures";
	import { storageRows } from "$lib/utils/storage";
	import WorkloadInsightsTab from "$lib/components/workload/workload-insights-tab.svelte";
	import ContainerNetworkTab from "./container-network-tab.svelte";
	import ContainerSettingsTab from "./container-settings-tab.svelte";
	import StorageUsageTab from "./storage-usage-tab.svelte";

	const { Story } = defineMeta({
		title: "Resource group/Container tabs",
		parameters: { layout: "padded", ...signedInPage(`/resource-groups/${GROUP_ID}`) },
		beforeEach: () => mockApi(),
	});

	const container = sampleWorkloads[0];
	const rows = storageRows([container], sampleVolumes);
	const none = async () => {};
</script>

<Story asChild name="Performance">
	<div class="cx-root"><WorkloadInsightsTab workload={container} history={usageHistory()} /></div>
</Story>

<Story asChild name="Network">
	<div class="cx-root"><ContainerNetworkTab workload={container} rgId={GROUP_ID} groupName={sampleGroup.name} cidr={sampleGroup.internal_cidr} /></div>
</Story>

<Story asChild name="Storage">
	<div class="cx-root"><StorageUsageTab {rows} title={container.name} rgId={GROUP_ID} workload={container} available={[]} restart={none} onChanged={none} /></div>
</Story>

<Story asChild name="Settings">
	<div class="cx-root"><ContainerSettingsTab workload={container} onRedeployed={none} /></div>
</Story>

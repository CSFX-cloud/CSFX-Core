<script module lang="ts">
	import { defineMeta } from "@storybook/addon-svelte-csf";
	import { mockApi } from "$lib/story-mocks/api-mock";
	import { signedInPage } from "$lib/story-mocks/app-state";
	import { clickElements } from "$lib/story-mocks/play";
	import ResourceGroupContext from "$lib/story-mocks/resource-group-context.svelte";
	import { GROUP_ID } from "$lib/story-mocks/resource-group-fixtures";
	import AppLayout from "../../+layout.svelte";
	import OverviewPage from "./+page.svelte";
	import SettingsLayout from "./settings/+layout.svelte";
	import GeneralSettingsPage from "./settings/general/+page.svelte";

	const BASE = `/resource-groups/${GROUP_ID}`;
	const created = { resource_group_id: GROUP_ID, created_at: "2026-12-01T09:12:00Z" };
	const inventory = {
		vaults: [{ ...created, id: "vault-1", name: "kv-prod", sealed: false, soft_delete_days: 30 }],
		registries: [{ ...created, id: "registry-1", name: "main", prefix: "web-prod/main/" }],
	};

	const { Story } = defineMeta({
		title: "Pages/Resources/Resource group",
		parameters: { layout: "fullscreen" },
		beforeEach: () => mockApi(),
	});
</script>

<Story name="Overview" parameters={signedInPage(BASE)} play={clickElements(".rg-roll-btn")}>
	<AppLayout>
		<ResourceGroupContext {inventory}><OverviewPage /></ResourceGroupContext>
	</AppLayout>
</Story>

<Story name="Settings" parameters={signedInPage(`${BASE}/settings/general`)}>
	<AppLayout>
		<ResourceGroupContext>
			<SettingsLayout><GeneralSettingsPage /></SettingsLayout>
		</ResourceGroupContext>
	</AppLayout>
</Story>

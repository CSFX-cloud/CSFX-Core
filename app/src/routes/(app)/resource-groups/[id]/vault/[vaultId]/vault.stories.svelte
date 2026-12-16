<script module lang="ts">
	import { defineMeta } from "@storybook/addon-svelte-csf";
	import { mockApi, storyApiRoutes } from "$lib/story-mocks/api-mock";
	import { clickElements } from "$lib/story-mocks/play";
	import { signedInPage } from "$lib/story-mocks/app-state";
	import ResourceGroupContext from "$lib/story-mocks/resource-group-context.svelte";
	import { GROUP_ID } from "$lib/story-mocks/resource-group-fixtures";
	import AppLayout from "../../../../+layout.svelte";
	import VaultPage from "./+page.svelte";

	const vaultId = "vault-1";
	const path = `/resource-groups/${GROUP_ID}/vaults/${vaultId}`;
	const createdAt = "2026-12-01T09:12:00Z";
	const routes = (sealed: boolean) => ({
		...storyApiRoutes,
		[path]: { id: vaultId, resource_group_id: GROUP_ID, name: "kv-prod", sealed, soft_delete_days: 30, created_at: createdAt, secret_count: 2, grant_count: 1, reads_24h: 148, denied_24h: 3 },
		[`${path}/secrets`]: [
			{ name: "database-url", version: 4, updated_at: createdAt, expires_at: null, deleted: false },
			{ name: "legacy-api-key", version: 1, updated_at: createdAt, expires_at: null, deleted: true },
		],
		[`${path}/grants`]: [{ id: "grant-1", vault_id: vaultId, principal: "api-backend", capability: "read_secrets", scope: "*", requires_approval: false, created_at: createdAt }],
		[`${path}/audit`]: [
			{ id: "audit-1", occurred_at: createdAt, actor: "api-backend", action: "read", target: "database-url", source: "10.42.0.7", result: "allowed" },
			{ id: "audit-2", occurred_at: createdAt, actor: "batch-import", action: "read", target: "database-url", source: "10.42.0.9", result: "denied: no grant" },
		],
	});

	const { Story } = defineMeta({
		title: "Pages/Resources/Key vault",
		parameters: { layout: "fullscreen", ...signedInPage(`/resource-groups/${GROUP_ID}/vault/${vaultId}`, { vaultId }) },
		beforeEach: () => mockApi(routes(false)),
	});
</script>

<Story name="Secrets">
	<AppLayout><ResourceGroupContext><VaultPage /></ResourceGroupContext></AppLayout>
</Story>

<Story name="Access" play={clickElements(".cx-page-tabs button", 2)}>
	<AppLayout><ResourceGroupContext><VaultPage /></ResourceGroupContext></AppLayout>
</Story>

<Story name="Sealed" beforeEach={() => mockApi(routes(true))}>
	<AppLayout><ResourceGroupContext><VaultPage /></ResourceGroupContext></AppLayout>
</Story>

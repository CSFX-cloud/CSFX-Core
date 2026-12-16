<script module lang="ts">
	import { defineMeta } from "@storybook/addon-svelte-csf";
	import { mockApi, storyApiRoutes } from "$lib/story-mocks/api-mock";
	import { clickElements } from "$lib/story-mocks/play";
	import { signedInPage } from "$lib/story-mocks/app-state";
	import ResourceGroupContext from "$lib/story-mocks/resource-group-context.svelte";
	import { GROUP_ID } from "$lib/story-mocks/resource-group-fixtures";
	import AppLayout from "../../../../+layout.svelte";
	import RegistryPage from "./+page.svelte";

	const registryId = "registry-1";
	const path = `/resource-groups/${GROUP_ID}/registries/${registryId}`;
	const createdAt = "2026-12-01T09:12:00Z";
	const routes = (repositories: object[], tokens: object[]) => ({
		...storyApiRoutes,
		[path]: { id: registryId, resource_group_id: GROUP_ID, name: "main", prefix: "web-prod/main/", created_at: createdAt, tokens },
		[`${path}/images`]: { repositories },
	});
	const filled = routes(
		[
			{
				repository: "api-backend",
				tags: [
					{ tag: "v1.11", digest: "sha256:9f86d081884c7d659a2feaa0", size_bytes: 84_512_300 },
					{ tag: "v1.10", digest: "sha256:2c26b46b68ffc68ff99b453c", size_bytes: 83_998_120 },
				],
			},
		],
		[{ id: "token-1", name: "ci-pipeline", username: "ci-pipeline-a1b2", scope: "push", created_at: createdAt, last_used_at: createdAt }],
	);

	const { Story } = defineMeta({
		title: "Pages/Resources/Container registry",
		parameters: { layout: "fullscreen", ...signedInPage(`/resource-groups/${GROUP_ID}/registry/${registryId}`, { registryId }) },
		beforeEach: () => mockApi(filled),
	});
</script>

<Story name="Images">
	<AppLayout><ResourceGroupContext><RegistryPage /></ResourceGroupContext></AppLayout>
</Story>

<Story name="Access" play={clickElements(".cx-page-tabs button", 2)}>
	<AppLayout><ResourceGroupContext><RegistryPage /></ResourceGroupContext></AppLayout>
</Story>

<Story name="Empty" beforeEach={() => mockApi(routes([], []))}>
	<AppLayout><ResourceGroupContext><RegistryPage /></ResourceGroupContext></AppLayout>
</Story>

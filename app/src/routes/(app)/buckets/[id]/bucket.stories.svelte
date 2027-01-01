<script module lang="ts">
	import { defineMeta } from "@storybook/addon-svelte-csf";
	import { mockApi, storyApiRoutes } from "$lib/story-mocks/api-mock";
	import { clickElements } from "$lib/story-mocks/play";
	import { signedInPage } from "$lib/story-mocks/app-state";
	import { sampleBuckets } from "$lib/story-mocks/resource-group-fixtures";
	import AppLayout from "../../+layout.svelte";
	import BucketPage from "./+page.svelte";

	const bucket = sampleBuckets[0];
	const path = `/buckets/${bucket.id}`;
	const routes = (objects: object[], folders: string[]) => ({
		...storyApiRoutes,
		[path]: bucket,
		"/dns/zone": { zone: "csfx.internal", servers: ["10.0.0.2"], console_host: "console.csfx.internal", storage_host: "s3.csfx.internal" },
		[`${path}/objects`]: { objects, folders },
		[`${path}/keys`]: [
			{ id: "key-1", bucket_id: bucket.id, name: "ci-upload", garage_key_id: "GK31c2f218a2e44f485b94239e", permissions: "read, write", expires_at: null, last_rotated_at: null, created_at: bucket.created_at },
		],
	});
	const filled = routes(
		[
			{ key: "dump-2026-12-15.sql.gz", size: 48_210_332, last_modified: "2026-12-15 02:00" },
			{ key: "manifest.json", size: 2_114, last_modified: "2026-12-15 02:01" },
		],
		["daily/", "weekly/"],
	);

	const { Story } = defineMeta({
		title: "Pages/Resources/Bucket",
		parameters: { layout: "fullscreen", ...signedInPage(path, { id: bucket.id }) },
		beforeEach: () => mockApi(filled),
	});
</script>

<Story name="Objects">
	<AppLayout><BucketPage /></AppLayout>
</Story>

<Story name="Integration" play={clickElements(".cx-page-tabs button", 2)}>
	<AppLayout><BucketPage /></AppLayout>
</Story>

<Story name="Settings" play={clickElements(".cx-page-tabs button", 3)}>
	<AppLayout><BucketPage /></AppLayout>
</Story>

<Story name="Empty" beforeEach={() => mockApi(routes([], []))}>
	<AppLayout><BucketPage /></AppLayout>
</Story>

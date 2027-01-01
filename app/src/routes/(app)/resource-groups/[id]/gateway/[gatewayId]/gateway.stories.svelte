<script module lang="ts">
	import { defineMeta } from "@storybook/addon-svelte-csf";
	import type { Gateway } from "$lib/api/ingress";
	import { mockApi, storyApiRoutes } from "$lib/story-mocks/api-mock";
	import { clickElements } from "$lib/story-mocks/play";
	import { signedInPage } from "$lib/story-mocks/app-state";
	import ResourceGroupContext from "$lib/story-mocks/resource-group-context.svelte";
	import { GROUP_ID, sampleWorkloads } from "$lib/story-mocks/resource-group-fixtures";
	import AppLayout from "../../../../+layout.svelte";
	import GatewayPage from "./+page.svelte";

	const createdAt = "2026-12-01T09:12:00Z";
	const gateway: Gateway = {
		id: "gateway-1",
		resource_group_id: GROUP_ID,
		workload_id: sampleWorkloads[0].id,
		name: "edge",
		http_port: 80,
		https_port: 443,
		endpoint: "edge.csfx.internal",
		status: "running",
		created_at: createdAt,
	};
	const group = `/resource-groups/${GROUP_ID}`;
	const routes = (ingress: object[], records: object[]) => ({
		...storyApiRoutes,
		[`${group}/ingress`]: ingress,
		[`${group}/dns-records`]: records,
		"/dns/zone": { zone: "csfx.internal", servers: ["10.0.0.2"], console_host: "console.csfx.internal", storage_host: "s3.csfx.internal" },
	});
	const filled = routes(
		[{ id: "route-1", resource_group_id: GROUP_ID, workload_id: sampleWorkloads[1].id, gateway_id: gateway.id, hostname: "app.csfx.internal", container_port: 8080, tls: true, auth_required: false, created_at: createdAt }],
		[{ id: "record-1", resource_group_id: GROUP_ID, name: "db.csfx.internal", record_type: "A", value: "10.0.0.9", ttl: 300, created_at: createdAt }],
	);

	const { Story } = defineMeta({
		title: "Pages/Resources/API gateway",
		parameters: { layout: "fullscreen", ...signedInPage(`${group}/gateway/${gateway.id}`, { gatewayId: gateway.id }) },
		beforeEach: () => mockApi(filled),
	});
</script>

<Story name="Routes">
	<AppLayout><ResourceGroupContext inventory={{ gateways: [gateway] }}><GatewayPage /></ResourceGroupContext></AppLayout>
</Story>

<Story name="Local DNS" play={clickElements(".cx-page-tabs button", 3)}>
	<AppLayout><ResourceGroupContext inventory={{ gateways: [gateway] }}><GatewayPage /></ResourceGroupContext></AppLayout>
</Story>

<Story name="Empty" beforeEach={() => mockApi(routes([], []))}>
	<AppLayout><ResourceGroupContext inventory={{ gateways: [gateway] }}><GatewayPage /></ResourceGroupContext></AppLayout>
</Story>

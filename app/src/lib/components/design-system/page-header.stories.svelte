<script module lang="ts">
	import { Plus, Settings } from "@lucide/svelte";
	import { defineMeta } from "@storybook/addon-svelte-csf";
	import RgIcon from "$lib/components/rg-icon.svelte";
	import CopyableId from "./copyable-id.svelte";
	import PageHeader from "./page-header.svelte";
	import PageTabs from "./page-tabs.svelte";
	import StatusIndicator from "./status-indicator.svelte";

	const { Story } = defineMeta({
		title: "Design System/Page header",
		component: PageHeader,
		tags: ["autodocs"],
	});

	const ID = "81760aad-de26-43e7-bb86-83a7e8f7bdbd";
	const BASE = `/resource-groups/${ID}`;
	const tabs = [
		{ href: BASE, label: "Resources", count: 10 },
		{ href: `${BASE}/access`, label: "Access", count: 3 },
		{ href: `${BASE}/activity`, label: "Activity" },
		{ href: `${BASE}/settings`, label: "Settings" },
	];
</script>

{#snippet icon()}
	<RgIcon id={ID} icon="mdi:web" color="#14b8a6" hasIconImage={false} size={26} />
{/snippet}

{#snippet actions()}
	<a class="cx-btn cx-btn--secondary cx-btn--sm" href="{BASE}/settings"><Settings class="cx-i" aria-hidden="true" />Settings</a>
	<a class="cx-btn cx-btn--primary cx-btn--sm" href="{BASE}/add"><Plus class="cx-i" aria-hidden="true" />Add resource</a>
{/snippet}

{#snippet meta()}
	<CopyableId id={ID} />
	<span>Network <b>10.42.0.0/24</b></span>
	<span>Owner <b>admin</b></span>
	<span>Created <b>2026-11-02 08:14 UTC</b> by admin</span>
{/snippet}

<Story asChild name="Full">
	<div class="cx-root" style="padding: 24px">
		<PageHeader kind="Resource group" title="web-prod" description="Public web tier and its data services" {icon} {actions} {meta}>
			{#snippet status()}<StatusIndicator tone="success" label="Healthy" />{/snippet}
			<PageTabs {tabs} pathname={BASE} />
		</PageHeader>
	</div>
</Story>

<Story asChild name="Degraded without description">
	<div class="cx-root" style="padding: 24px">
		<PageHeader kind="Resource group" title="web-prod" {icon} {actions} {meta}>
			{#snippet status()}<StatusIndicator tone="danger" label="1 failing" />{/snippet}
			<PageTabs {tabs} pathname="{BASE}/settings/general" />
		</PageHeader>
	</div>
</Story>

<Story asChild name="Title only">
	<div class="cx-root" style="padding: 24px">
		<PageHeader kind="Virtual machine" title="build-runner-01" />
	</div>
</Story>

<Story asChild name="Without tabs">
	<div class="cx-root" style="padding: 24px">
		<PageHeader kind="Resource group" title="staging" {icon} {actions} {meta}>
			{#snippet status()}<StatusIndicator status="stopped" />{/snippet}
		</PageHeader>
	</div>
</Story>

<script module lang="ts">
	import { defineMeta } from "@storybook/addon-svelte-csf";
	import PageTabs from "./page-tabs.svelte";

	const { Story } = defineMeta({
		title: "Design System/Page tabs",
		component: PageTabs,
		tags: ["autodocs"],
	});

	const BASE = "/resource-groups/81760aad";
	const tabs = [
		{ href: BASE, label: "Resources", count: 10 },
		{ href: `${BASE}/access`, label: "Access", count: 3 },
		{ href: `${BASE}/activity`, label: "Activity" },
		{ href: `${BASE}/settings`, label: "Settings" },
	];
</script>

<Story asChild name="First tab active">
	<div class="cx-root" style="padding: 24px"><PageTabs {tabs} pathname={BASE} /></div>
</Story>

<Story asChild name="Nested path active">
	<div class="cx-root" style="padding: 24px"><PageTabs {tabs} pathname="{BASE}/settings/vpn" /></div>
</Story>

<Story asChild name="Without counts">
	<div class="cx-root" style="padding: 24px">
		<PageTabs tabs={tabs.map(({ href, label }) => ({ href, label }))} pathname="{BASE}/activity" />
	</div>
</Story>

<Story asChild name="Buttons">
	<div class="cx-root" style="padding: 24px">
		<PageTabs tabs={[{ id: "logs", label: "Logs" }, { id: "shell", label: "Shell" }, { id: "settings", label: "Settings" }]} active="shell" onselect={() => {}} />
	</div>
</Story>

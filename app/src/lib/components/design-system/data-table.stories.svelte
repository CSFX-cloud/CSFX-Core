<script module lang="ts">
	import { RefreshCw, Square } from "@lucide/svelte";
	import { defineMeta } from "@storybook/addon-svelte-csf";
	import BulkBar from "./bulk-bar.svelte";
	import CopyableId from "./copyable-id.svelte";
	import OwnerCell from "./owner-cell.svelte";
	import SelectionCell from "./selection-cell.svelte";
	import StatusIndicator from "./status-indicator.svelte";

	const { Story } = defineMeta({
		title: "Design System/Data table",
		tags: ["autodocs"],
	});

	const rows = [
		{ id: "3f2a9c1e-8b7d-4e6f-a5c4-1b2d3e4f5a6b", name: "nginx-frontend", status: "running", details: "0.25 vCPU, 256 MB", owner: "admin", created: "2026-11-30 09:12" },
		{ id: "7c1e4b2a-9d8f-4a3b-b6c5-2d3e4f5a6b7c", name: "redis-cache", status: "restarting", details: "0.5 vCPU, 512 MB", owner: "ben", created: "2026-11-29 17:45" },
		{ id: "a9b8c7d6-e5f4-4a3b-92c1-d0e9f8a7b6c5", name: "batch-import", status: "failed", details: "1 vCPU, 1 GB", owner: undefined, created: "2026-11-28 08:03" },
		{ id: "d4c3b2a1-0f9e-4d8c-87b6-a5f4e3d2c1b0", name: "db-data", status: "available", details: "20 GB block", owner: "clara", created: "2026-11-27 14:30" },
		{ id: "e1f2a3b4-c5d6-4e7f-8a9b-0c1d2e3f4a5b", name: "worker-queue", status: "stopped", details: "0.25 vCPU, 128 MB", owner: "admin", created: "2026-11-26 11:58" },
	];
</script>

{#snippet table(dense: boolean, selected: string[])}
	{@const headerState = selected.length === 0 ? false : selected.length === rows.length ? true : "mixed"}
	<div class="cx-table-frame">
		<table class="cx-table cx-data-table" class:cx-data-table--dense={dense}>
			<thead>
				<tr>
					<SelectionCell header checked={headerState} label="Select all" ontoggle={() => {}} />
					<th>Name</th><th>Status</th><th>ID</th><th>Details</th><th>Owner</th><th>Created (UTC)</th>
				</tr>
			</thead>
			<tbody>
				{#each rows as row (row.id)}
					<tr aria-selected={selected.includes(row.id)}>
						<SelectionCell checked={selected.includes(row.id)} label="Select {row.name}" ontoggle={() => {}} />
						<td><div class="rs-name"><span class="rs-link">{row.name}</span></div></td>
						<td><StatusIndicator status={row.status} /></td>
						<td><CopyableId id={row.id} short /></td>
						<td class="cx-soft">{row.details}</td>
						<OwnerCell name={row.owner} />
						<td class="cx-num">{row.created}</td>
					</tr>
				{/each}
			</tbody>
		</table>
	</div>
{/snippet}

<Story asChild name="Comfortable">
	<div class="cx-root" style="padding: 24px">{@render table(false, [])}</div>
</Story>

<Story asChild name="Dense">
	<div class="cx-root" style="padding: 24px">{@render table(true, [])}</div>
</Story>

<Story asChild name="Selected rows">
	<div class="cx-root rg-list" style="padding: 24px">
		<BulkBar count={2} onclear={() => {}}>
			<button class="cx-btn cx-btn--secondary cx-btn--sm" type="button"><RefreshCw class="cx-i" aria-hidden="true" />Restart</button>
			<button class="cx-btn cx-btn--secondary cx-btn--sm" type="button"><Square class="cx-i" aria-hidden="true" />Stop</button>
		</BulkBar>
		{@render table(false, [rows[0].id, rows[2].id])}
	</div>
</Story>

<Story asChild name="All selected">
	<div class="cx-root" style="padding: 24px">{@render table(true, rows.map((row) => row.id))}</div>
</Story>

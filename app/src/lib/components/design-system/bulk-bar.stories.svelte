<script module lang="ts">
	import { RefreshCw, Square } from "@lucide/svelte";
	import { defineMeta } from "@storybook/addon-svelte-csf";
	import BulkBar from "./bulk-bar.svelte";

	const { Story } = defineMeta({
		title: "Design System/Bulk bar",
		component: BulkBar,
		tags: ["autodocs"],
	});
</script>

{#snippet actions(disabled: boolean)}
	<button class="cx-btn cx-btn--secondary cx-btn--sm" type="button" {disabled}><RefreshCw class="cx-i" aria-hidden="true" />Restart</button>
	<button class="cx-btn cx-btn--secondary cx-btn--sm" type="button" {disabled}><Square class="cx-i" aria-hidden="true" />Stop</button>
{/snippet}

<Story asChild name="Actions available">
	<div class="cx-root" style="padding: 24px">
		<BulkBar count={3} onclear={() => {}}>{@render actions(false)}</BulkBar>
	</div>
</Story>

<Story asChild name="Actions unavailable">
	<div class="cx-root" style="padding: 24px">
		<BulkBar count={1} onclear={() => {}}>{@render actions(true)}</BulkBar>
	</div>
</Story>

<script module lang="ts">
	import { defineMeta } from "@storybook/addon-svelte-csf";
	import OwnerCell from "./owner-cell.svelte";

	const { Story } = defineMeta({
		title: "Design System/Owner cell",
		component: OwnerCell,
		tags: ["autodocs"],
	});
</script>

<Story asChild name="Owners">
	<div class="cx-root" style="padding: 24px">
		<table class="cx-table cx-data-table" style="width: auto">
			<tbody>
				<tr><OwnerCell name="admin" /></tr>
				<tr><OwnerCell name="ben" /></tr>
				<tr><OwnerCell /></tr>
			</tbody>
		</table>
	</div>
</Story>

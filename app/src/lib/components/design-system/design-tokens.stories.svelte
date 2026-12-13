<script module lang="ts">
	import { defineMeta } from "@storybook/addon-svelte-csf";

	const { Story } = defineMeta({
		title: "Design System/Foundations/Tokens",
		tags: ["autodocs"],
		parameters: { docs: { description: { component: "Tokens are CSS custom properties defined on .cx-root in csfx-design-system.css. A light theme overrides them under :root[data-theme=\"light\"]." } } },
	});

	const colorGroups = [
		{ title: "Surfaces", tokens: ["--bg-000", "--bg-100", "--bg-200", "--bg-300", "--bg-inset"] },
		{ title: "Borders", tokens: ["--border-100", "--border-200", "--border-control", "--marker"] },
		{ title: "Ink", tokens: ["--ink", "--ink-soft", "--ink-muted"] },
		{ title: "Accent and focus", tokens: ["--cx-accent", "--accent-hover", "--on-accent", "--focus-ring", "--focus-halo"] },
		{ title: "Status", tokens: ["--success", "--success-tint", "--warning", "--warning-tint", "--danger", "--danger-tint", "--info", "--info-tint"] },
		{ title: "Charts and progress", tokens: ["--chart-cpu", "--chart-memory", "--chart-rx", "--chart-tx"] },
		{ title: "Stage", tokens: ["--stage-slate", "--stage-olive", "--stage-teal", "--stage-ember"] },
	];
	const spacing = ["--space-1", "--space-2", "--space-3", "--space-4", "--space-5", "--space-6", "--space-7", "--space-8", "--space-9"];
	const radii = ["--radius-xs", "--radius-sm", "--radius-md", "--radius-lg", "--radius-pill"];
	const typeScale = [
		{ role: "Page title", font: "600 24px/30px var(--font-sans)", sample: "web-prod" },
		{ role: "Summary value", font: "500 16px/22px var(--font-sans)", sample: "1.75 vCPU" },
		{ role: "Panel heading", font: "500 14px/20px var(--font-sans)", sample: "Rolling out api-backend" },
		{ role: "Body and table", font: "400 13px/18px var(--font-sans)", sample: "nginx-frontend" },
		{ role: "Label and column header", font: "500 12px/16px var(--font-sans)", sample: "Created (UTC)" },
		{ role: "Identifier", font: "400 12px/18px var(--font-mono)", sample: "81760aad" },
		{ role: "Count", font: "400 11px/1 var(--font-mono)", sample: "10" },
		{ role: "Navigation group", font: "500 10px/14px var(--font-mono)", sample: "COMPUTE" },
	];
</script>

<Story asChild name="Colors">
	<div class="cx-root" style="display: grid; gap: 24px; padding: 24px">
		{#each colorGroups as group (group.title)}
			<section style="display: grid; gap: 8px">
				<h3 class="cx-label">{group.title}</h3>
				<div style="display: grid; grid-template-columns: repeat(auto-fill, minmax(160px, 1fr)); gap: 12px">
					{#each group.tokens as token (token)}
						<div style="display: grid; gap: 6px">
							<span style="height: 48px; border: 1px solid var(--border-200); border-radius: var(--radius-sm); background: var({token})"></span>
							<code class="cx-mono" style="font-size: 12px; color: var(--ink-soft)">{token}</code>
						</div>
					{/each}
				</div>
			</section>
		{/each}
	</div>
</Story>

<Story asChild name="Spacing">
	<div class="cx-root" style="display: grid; gap: 10px; padding: 24px">
		{#each spacing as token (token)}
			<div style="display: flex; align-items: center; gap: 16px">
				<code class="cx-mono" style="width: 96px; font-size: 12px; color: var(--ink-soft)">{token}</code>
				<span style="height: 12px; width: var({token}); background: var(--chart-cpu); border-radius: 2px"></span>
			</div>
		{/each}
	</div>
</Story>

<Story asChild name="Radii">
	<div class="cx-root" style="display: flex; flex-wrap: wrap; gap: 20px; padding: 24px">
		{#each radii as token (token)}
			<div style="display: grid; gap: 6px; justify-items: center">
				<span style="width: 72px; height: 48px; border: 1px solid var(--border-control); border-radius: var({token}); background: var(--bg-200)"></span>
				<code class="cx-mono" style="font-size: 12px; color: var(--ink-soft)">{token}</code>
			</div>
		{/each}
	</div>
</Story>

<Story asChild name="Type scale">
	<div class="cx-root" style="display: grid; gap: 14px; padding: 24px">
		{#each typeScale as entry (entry.role)}
			<div style="display: grid; grid-template-columns: 200px 280px 1fr; align-items: baseline; gap: 16px">
				<span style="font-size: 13px; color: var(--ink-muted)">{entry.role}</span>
				<code class="cx-mono" style="font-size: 12px; color: var(--ink-soft)">{entry.font}</code>
				<span style="font: {entry.font}; color: var(--ink)">{entry.sample}</span>
			</div>
		{/each}
	</div>
</Story>

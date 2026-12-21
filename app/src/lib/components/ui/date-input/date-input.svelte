<script lang="ts">
	import { Calendar } from "bits-ui";
	import { CalendarDate, parseDate, type DateValue } from "@internationalized/date";
	import { CalendarDays, ChevronLeft, ChevronRight, X } from "@lucide/svelte";
	import { AnchoredMenu } from "$lib/components/design-system/anchored-menu.svelte";

	type Props = { class?: string; value?: string; min?: string; id?: string; placeholder?: string; disabled?: boolean; "aria-label"?: string };

	let { class: className = "cx-input", value = $bindable(""), min, id, placeholder = "Pick a date", disabled = false, "aria-label": ariaLabel }: Props = $props();

	const menu = new AnchoredMenu();
	menu.keepOpenInside = true;

	const ISO_DATE = /^\d{4}-\d{2}-\d{2}$/;
	const parse = (raw: string | undefined) => (raw && ISO_DATE.test(raw) ? parseDate(raw) : undefined);

	const selected = $derived(parse(value));
	const minValue = $derived(parse(min));
	const label = $derived(
		selected ? selected.toDate("UTC").toLocaleDateString("en", { year: "numeric", month: "short", day: "numeric", timeZone: "UTC" }) : placeholder,
	);

	function closeOnEscape(event: KeyboardEvent) {
		if (!menu.open || event.key !== "Escape") return;
		event.preventDefault();
		event.stopPropagation();
		menu.close();
	}

	$effect(() => {
		if (!menu.open) return;
		window.addEventListener("scroll", menu.close, true);
		return () => window.removeEventListener("scroll", menu.close, true);
	});

	function pick(next: DateValue | undefined) {
		value = next ? new CalendarDate(next.year, next.month, next.day).toString() : "";
		menu.close();
	}
</script>

<svelte:window onclick={menu.closeOnOutside} onkeydown={closeOnEscape} onresize={menu.close} />

<div class="cx-date">
	<button {id} class="{className} cx-date__trigger" type="button" {disabled} aria-label={ariaLabel} aria-haspopup="dialog" aria-expanded={menu.open} bind:this={menu.trigger} onclick={menu.toggle}>
		<span class="cx-date__value" data-placeholder={selected ? undefined : ""}>{label}</span>
		<CalendarDays class="cx-date__icon" size={16} />
	</button>
	{#if selected && !disabled}
		<button class="cx-date__clear" type="button" aria-label="Clear date" onclick={() => pick(undefined)}><X size={14} /></button>
	{/if}
</div>

{#if menu.open}
	<div class="am-menu cx-date__panel" role="dialog" aria-label="Choose a date" bind:this={menu.panel} style="top: {menu.position.top}px; left: {menu.position.left}px">
		<Calendar.Root type="single" value={selected} minValue={minValue} onValueChange={pick} weekStartsOn={1} fixedWeeks preventDeselect class="cx-cal">
			{#snippet children({ months, weekdays })}
				<Calendar.Header class="cx-cal__head">
					<Calendar.PrevButton class="cx-cal__nav" aria-label="Previous month"><ChevronLeft size={16} /></Calendar.PrevButton>
					<Calendar.Heading class="cx-cal__title" />
					<Calendar.NextButton class="cx-cal__nav" aria-label="Next month"><ChevronRight size={16} /></Calendar.NextButton>
				</Calendar.Header>
				{#each months as month (month.value.toString())}
					<Calendar.Grid class="cx-cal__grid">
						<Calendar.GridHead>
							<Calendar.GridRow class="cx-cal__row">
								{#each weekdays as day (day)}
									<Calendar.HeadCell class="cx-cal__weekday">{day.slice(0, 2)}</Calendar.HeadCell>
								{/each}
							</Calendar.GridRow>
						</Calendar.GridHead>
						<Calendar.GridBody>
							{#each month.weeks as week (week[0]?.toString())}
								<Calendar.GridRow class="cx-cal__row">
									{#each week as day (day.toString())}
										<Calendar.Cell date={day} month={month.value} class="cx-cal__cell">
											<Calendar.Day class="cx-cal__day" />
										</Calendar.Cell>
									{/each}
								</Calendar.GridRow>
							{/each}
						</Calendar.GridBody>
					</Calendar.Grid>
				{/each}
			{/snippet}
		</Calendar.Root>
	</div>
{/if}

<style>
	.cx-date {
		position: relative;
		display: flex;
		align-items: center;
		width: 100%;
	}
	.cx-date__trigger {
		display: flex;
		align-items: center;
		justify-content: space-between;
		gap: 8px;
		text-align: left;
		cursor: pointer;
	}
	.cx-date__trigger[aria-expanded="true"] {
		border-color: var(--ink);
		box-shadow: 0 0 0 3px var(--focus-halo);
	}
	.cx-date__trigger:disabled {
		opacity: 0.5;
		cursor: not-allowed;
	}
	.cx-date__value[data-placeholder] {
		color: var(--ink-muted);
	}
	.cx-date :global(.cx-date__icon) {
		flex-shrink: 0;
		color: var(--ink-muted);
	}
	.cx-date__clear {
		position: absolute;
		right: 36px;
		display: grid;
		place-items: center;
		width: 22px;
		height: 22px;
		padding: 0;
		border: 0;
		border-radius: var(--radius-sm);
		background: none;
		color: var(--ink-muted);
		cursor: pointer;
	}
	.cx-date__clear:hover {
		background: var(--bg-300);
		color: var(--ink);
	}
	.cx-date__panel {
		display: block;
		min-width: 0;
		padding: 10px;
	}
	.cx-date__panel :global(.cx-cal__head) {
		display: flex;
		align-items: center;
		justify-content: space-between;
		margin-bottom: 6px;
	}
	.cx-date__panel :global(.cx-cal__title) {
		font: 500 13px/1 var(--font-sans);
		color: var(--ink);
	}
	.cx-date__panel :global(.cx-cal__nav) {
		display: grid;
		place-items: center;
		width: 28px;
		height: 28px;
		border: 0;
		border-radius: var(--radius-sm);
		background: none;
		color: var(--ink-soft);
		cursor: pointer;
	}
	.cx-date__panel :global(.cx-cal__nav:hover) {
		background: var(--bg-300);
		color: var(--ink);
	}
	.cx-date__panel :global(.cx-cal__grid) {
		border-collapse: collapse;
	}
	.cx-date__panel :global(.cx-cal__weekday) {
		width: 34px;
		padding-bottom: 4px;
		font: 400 11px/1 var(--font-sans);
		color: var(--ink-muted);
		text-align: center;
	}
	.cx-date__panel :global(.cx-cal__cell) {
		padding: 1px;
		text-align: center;
	}
	.cx-date__panel :global(.cx-cal__day) {
		display: grid;
		place-items: center;
		width: 32px;
		height: 32px;
		border-radius: var(--radius-sm);
		font: 400 13px/1 var(--font-sans);
		color: var(--ink-soft);
		cursor: pointer;
	}
	.cx-date__panel :global(.cx-cal__day:hover) {
		background: var(--bg-300);
		color: var(--ink);
	}
	.cx-date__panel :global(.cx-cal__day[data-today]) {
		box-shadow: inset 0 0 0 1px var(--border-200);
	}
	.cx-date__panel :global(.cx-cal__day[data-outside-month]) {
		color: var(--ink-muted);
		opacity: 0.5;
	}
	.cx-date__panel :global(.cx-cal__day[data-selected]) {
		background: var(--cx-accent);
		color: var(--on-accent);
	}
	.cx-date__panel :global(.cx-cal__day[data-disabled]) {
		opacity: 0.3;
		pointer-events: none;
	}
</style>

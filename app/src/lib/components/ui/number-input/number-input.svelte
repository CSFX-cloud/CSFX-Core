<script lang="ts" generics="T extends number | string | null">
	import { ChevronDown, ChevronUp } from "@lucide/svelte";
	import type { HTMLInputAttributes } from "svelte/elements";

	type Props = Omit<HTMLInputAttributes, "value" | "min" | "max" | "step" | "type"> & {
		value?: T;
		min?: number;
		max?: number;
		step?: number | "any";
	};

	let { value = $bindable(), min, max, step = 1, class: className = "cx-input", disabled = false, ...rest }: Props = $props();

	const stride = $derived(step === "any" ? 1 : step);
	const decimal = $derived(step === "any" || stride % 1 !== 0);
	const signed = $derived(min === undefined || min < 0);

	const format = (next: T | undefined) => (next === null || next === undefined ? "" : String(next));

	function parse(raw: string): number | null {
		const parsed = Number(raw.replace(",", "."));
		return raw.trim() === "" || !Number.isFinite(parsed) ? null : parsed;
	}

	const current = $derived(parse(format(value)));

	function emit(next: number | null): T {
		if (typeof value === "string") return (next === null ? "" : String(next)) as T;
		return next as T;
	}

	function clamp(next: number): number {
		return Math.min(max ?? Infinity, Math.max(min ?? -Infinity, next));
	}

	let text = $state(format(value));
	let element = $state<HTMLInputElement | null>(null);

	$effect(() => {
		const outside = current !== null && (current < (min ?? -Infinity) || current > (max ?? Infinity));
		element?.setCustomValidity(outside ? `Enter a value between ${min ?? "-"} and ${max ?? "-"}` : "");
	});

	$effect(() => {
		if (parse(text) !== current) text = format(value);
	});

	function sanitize(raw: string): string {
		const allowed = decimal ? /[^0-9.,]/g : /[^0-9]/g;
		const negative = signed && raw.startsWith("-") ? "-" : "";
		return negative + raw.replace(allowed, "");
	}

	function commit(next: number | null) {
		value = emit(next);
		text = next === null ? "" : String(next);
	}

	function nudge(direction: 1 | -1) {
		const base = current ?? min ?? 0;
		commit(clamp(Number((current === null ? base : base + direction * stride).toFixed(6))));
	}

	function onkeydown(event: KeyboardEvent) {
		if (event.key !== "ArrowUp" && event.key !== "ArrowDown") return;
		event.preventDefault();
		nudge(event.key === "ArrowUp" ? 1 : -1);
	}
</script>

<div class="cx-number">
	<input
		{...rest}
		bind:this={element}
		class={className}
		type="text"
		inputmode={decimal ? "decimal" : "numeric"}
		autocomplete="off"
		{disabled}
		value={text}
		oninput={(event) => {
			text = sanitize(event.currentTarget.value);
			event.currentTarget.value = text;
			value = emit(parse(text));
		}}
		onblur={() => current !== null && commit(clamp(current))}
		{onkeydown}
	/>
	<div class="cx-number__steps">
		<button type="button" tabindex="-1" aria-label="Increase" disabled={disabled || (max !== undefined && current !== null && current >= max)} onclick={() => nudge(1)}>
			<ChevronUp size={12} />
		</button>
		<button type="button" tabindex="-1" aria-label="Decrease" disabled={disabled || (min !== undefined && current !== null && current <= min)} onclick={() => nudge(-1)}>
			<ChevronDown size={12} />
		</button>
	</div>
</div>

<style>
	.cx-number {
		position: relative;
		display: flex;
		align-items: center;
		width: 100%;
	}
	.cx-number input {
		padding-right: 30px;
	}
	.cx-number__steps {
		position: absolute;
		top: 3px;
		right: 3px;
		bottom: 3px;
		display: grid;
		width: 22px;
	}
	.cx-number__steps button {
		display: grid;
		place-items: center;
		padding: 0;
		border: 0;
		border-radius: var(--radius-sm);
		background: none;
		color: var(--ink-muted);
		cursor: pointer;
	}
	.cx-number__steps button:hover:not(:disabled) {
		background: var(--bg-300);
		color: var(--ink);
	}
	.cx-number__steps button:disabled {
		opacity: 0.35;
		cursor: default;
	}
</style>

<script lang="ts">
    import { createJoinToken, type JoinToken } from '$lib/api/nodes';
    import FormDrawer from '$lib/components/design-system/form-drawer.svelte';
    import { Select } from '$lib/components/ui/select';
    import { ZONE_HINT, ZONE_PATTERN } from '$lib/utils/nodes';

    const TTL_OPTIONS = [
        { value: '1', label: '1 hour' },
        { value: '24', label: '24 hours' },
        { value: '72', label: '3 days' },
    ];
    const ROLE_OPTIONS: { value: JoinToken['role']; label: string }[] = [
        { value: 'worker', label: 'Worker' },
        { value: 'master', label: 'Master (control plane)' },
    ];

    let dialog = $state<FormDrawer | null>(null);
    let role = $state<JoinToken['role']>('worker');
    let ttlHours = $state(1);
    let zone = $state('');
    let busy = $state(false);
    let error = $state<string | null>(null);
    let result = $state<JoinToken | null>(null);
    let copied = $state(false);

    const trimmedZone = $derived(zone.trim());
    const zoneValid = $derived(trimmedZone === '' || ZONE_PATTERN.test(trimmedZone));

    export function open() {
        result = null;
        error = null;
        copied = false;
        dialog?.open();
    }

    async function generate() {
        busy = true;
        error = null;
        try {
            result = await createJoinToken(role, ttlHours, trimmedZone || undefined);
        } catch (e) {
            error = e instanceof Error ? e.message : 'Failed to create join token';
        } finally {
            busy = false;
        }
    }

    async function copy() {
        if (!result) return;
        await navigator.clipboard.writeText(result.join_string);
        copied = true;
    }
</script>

<FormDrawer bind:this={dialog} title="Add node">
    {#snippet footer()}
        {#if result}
            <button class="cx-btn cx-btn--secondary cx-btn--sm" type="button" onclick={copy}>{copied ? 'Copied' : 'Copy'}</button>
            <button class="cx-btn cx-btn--primary cx-btn--sm" type="button" onclick={() => dialog?.close()}>Done</button>
        {:else}
            <button class="cx-btn cx-btn--ghost cx-btn--sm" type="button" onclick={() => dialog?.close()}>Cancel</button>
            <button class="cx-btn cx-btn--primary cx-btn--sm" type="button" onclick={generate} disabled={busy || !zoneValid} aria-busy={busy}>
                {busy ? 'Creating' : 'Create join string'}
            </button>
        {/if}
    {/snippet}
    {#if result}
        <p class="cx-hint">
            Open the web UI of the new {result.role} node and enter this value together with the setup code shown on its console, or set it as CSFX_JOIN. It works once and expires at {new Date(result.expires_at).toLocaleString()}.
        </p>
        <code class="cx-mono" style="word-break: break-all">{result.join_string}</code>
    {:else}
        <div class="md__fields">
            <div class="cx-field">
                <label class="cx-label" for="join-role">Role</label>
                <Select id="join-role" bind:value={role} options={ROLE_OPTIONS} />
            </div>
            <div class="cx-field">
                <label class="cx-label" for="join-ttl">Valid for</label>
                <Select id="join-ttl" value={String(ttlHours)} options={TTL_OPTIONS} onchange={(next) => (ttlHours = Number(next))} />
            </div>
            <div class="cx-field">
                <label class="cx-label" for="join-zone">Zone (optional)</label>
                <input class="cx-input" id="join-zone" type="text" maxlength="63" autocomplete="off" aria-invalid={!zoneValid} bind:value={zone} />
                <p class="cx-hint">{ZONE_HINT} Replicas are spread across zones.</p>
            </div>
            {#if error}<p class="cx-hint cx-hint--error">{error}</p>{/if}
        </div>
    {/if}
</FormDrawer>

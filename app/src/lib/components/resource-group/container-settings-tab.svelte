<script lang="ts">
    import { Select } from "$lib/components/ui/select";
    import { NumberInput } from "$lib/components/ui/number-input";
    import { untrack } from "svelte";
    import { RefreshCw } from "@lucide/svelte";
    import { updateWorkload, type Workload } from "$lib/api/resource-groups";

    let { workload, onRedeployed }: { workload: Workload; onRedeployed: () => Promise<unknown> } = $props();

    const initial = untrack(() => workload);

    let image = $state(initial.image);
    let envText = $state(
        Object.entries(initial.env_vars ?? {})
            .map(([key, value]) => `${key}=${value}`)
            .join("\n"),
    );
    const RESTART_POLICIES: { value: "always" | "on-failure" | "never"; label: string }[] = [
        { value: "always", label: "Always" },
        { value: "on-failure", label: "On failure" },
        { value: "never", label: "Never" },
    ];

    let restartPolicy = $state(initial.restart_policy as "always" | "on-failure" | "never");
    let maxRestarts = $state(initial.max_restarts !== null ? String(initial.max_restarts) : "");
    let error = $state<string | null>(null);
    let saving = $state(false);

    function parseEnv(raw: string): Record<string, string> {
        const result: Record<string, string> = {};
        for (const line of raw.split("\n")) {
            const trimmed = line.trim();
            if (!trimmed) continue;
            const separator = trimmed.indexOf("=");
            if (separator === -1) throw new Error(`Invalid env var line: "${trimmed}" (expected KEY=VALUE)`);
            result[trimmed.slice(0, separator)] = trimmed.slice(separator + 1);
        }
        return result;
    }

    function parseMaxRestarts(raw: string): number | null {
        if (raw.trim() === "") return null;
        const value = Number(raw);
        if (!Number.isInteger(value) || value < 0) throw new Error("Max restarts must be a non-negative integer");
        return value;
    }

    async function redeploy() {
        saving = true;
        error = null;
        try {
            if (!image.trim()) throw new Error("Image cannot be empty");
            await updateWorkload(workload.id, {
                image: image.trim(),
                env_vars: parseEnv(envText),
                restart_policy: restartPolicy,
                max_restarts: parseMaxRestarts(maxRestarts),
            });
            await onRedeployed();
        } catch (e) {
            error = e instanceof Error ? e.message : "Failed to save settings";
        } finally {
            saving = false;
        }
    }
</script>

<section class="cx-section" aria-labelledby="ct-set">
    <div class="cx-section__head"><div><h2 id="ct-set">Configuration</h2><p>Changes apply on the next redeploy.</p></div></div>
    <form
        class="cx-form"
        onsubmit={(event) => {
            event.preventDefault();
            redeploy();
        }}
    >
        <div class="cx-form__row">
            <div><label for="s-image">Image</label><p>Registry reference the container is created from.</p></div>
            <div class="cx-form__fields">
                <input class="cx-control cx-mono" id="s-image" placeholder="nginx:latest" autocomplete="off" bind:value={image} />
            </div>
        </div>
        <div class="cx-form__row">
            <div><label for="s-env">Environment variables</label><p>One KEY=value per line. Plain values are shown masked, keep them to leave a value unchanged.</p></div>
            <div class="cx-form__fields">
                <textarea class="cx-control" id="s-env" placeholder="KEY=value or KEY=vault://<vault-id>/<secret-name>" aria-describedby="s-env-hint" bind:value={envText}></textarea>
                <p id="s-env-hint">Reference a vault secret as KEY=vault://&lt;vault-id&gt;/&lt;secret-name&gt;; it is resolved at start.</p>
            </div>
        </div>
        <div class="cx-form__row">
            <div><label for="s-restart-policy">Restart</label><p>What happens when the container exits.</p></div>
            <div class="cx-form__fields">
                <Select class="cx-control" id="s-restart-policy" bind:value={restartPolicy} options={RESTART_POLICIES} />
                <NumberInput class="cx-control" id="s-max-restarts" min={0} placeholder="Max restarts, unlimited" aria-label="Max restarts" bind:value={maxRestarts} />
            </div>
        </div>
        {#if error}<p class="cx-hint cx-hint--error" style="padding: 0 16px">{error}</p>{/if}
        <div class="cx-form__foot">
            <p>Redeploying recreates the container and pulls the image again if it changed.</p>
            <button class="cx-btn cx-btn--primary cx-btn--sm" type="submit" disabled={saving} aria-busy={saving}>
                <RefreshCw class="cx-i" aria-hidden="true" />
                {saving ? "Redeploying" : "Redeploy"}
            </button>
        </div>
    </form>
</section>

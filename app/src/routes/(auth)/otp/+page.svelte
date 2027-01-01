<script lang="ts">
    import { ChevronRight, CircleCheck } from "@lucide/svelte";
    import { REGEXP_ONLY_DIGITS } from "bits-ui";
    import { goto } from "$app/navigation";
    import { page } from "$app/state";
    import { safeNextPath } from "$lib/auth/next-path";
    import { onDestroy, onMount } from "svelte";
    import CodeInput from "$lib/components/auth/code-input.svelte";
    import { login } from "$lib/auth/api";
    import { pendingLogin } from "$lib/auth/pending-login";
    import Spinner from "$lib/components/ui/spinner/spinner.svelte";
    import { toast } from "svelte-sonner";

    type Status = "idle" | "loading" | "success";

    let otpValue = $state("");
    let status = $state<Status>("idle");
    let useRecoveryCode = $state(false);

    const codeEntered = $derived(useRecoveryCode ? otpValue.trim() !== "" : otpValue.length === 6);

    onMount(() => {
        if (!pendingLogin.get()) goto("/login");
    });

    onDestroy(() => pendingLogin.clear());

    async function handleVerify() {
        const credentials = pendingLogin.get();
        if (!codeEntered || !credentials) return;
        status = "loading";
        try {
            const response = await login(credentials.username, credentials.password, otpValue.trim());
            pendingLogin.clear();
            status = "success";
            const target = response.force_password_change ? "/pw_change" : safeNextPath(page.url.searchParams.get("next"));
            setTimeout(() => goto(target, { invalidateAll: true }), 600);
        } catch {
            status = "idle";
            otpValue = "";
            toast.error("Invalid code", {
                description: "Each code works once. Wait for the next one and try again",
            });
        }
    }

    $effect(() => {
        if (!useRecoveryCode && otpValue.length === 6) handleVerify();
    });
</script>

<form
    class="su-pane"
    onsubmit={(event) => {
        event.preventDefault();
        handleVerify();
    }}
>
    <div style="display: grid; gap: 12px">
        <h1 class="cx-headline cx-auth__title">Two-factor verification.</h1>
        <p class="su-lead">{useRecoveryCode ? "Enter one of your recovery codes." : "Enter the 6-digit code from your authenticator app."}</p>
    </div>

    {#if useRecoveryCode}
        <div class="cx-field">
            <label class="cx-label" for="recovery-code">Recovery code</label>
            <input class="cx-input" id="recovery-code" autocomplete="off" placeholder="xxxx-xxxx-xxxx-xxxx" bind:value={otpValue} />
        </div>
    {:else}
        <fieldset class="cx-field" style="border: 0; margin: 0; padding: 0; min-width: 0">
            <legend class="cx-label" style="padding: 0; margin-bottom: 8px">Authentication code</legend>
            <CodeInput bind:value={otpValue} length={6} groupSize={3} pattern={REGEXP_ONLY_DIGITS} label="Authentication code" />
        </fieldset>
    {/if}

    <button
        class="cx-btn cx-btn--primary cx-btn--block"
        type="submit"
        disabled={status !== "idle" || !codeEntered}
        aria-busy={status === "loading"}
    >
        {#if status === "loading"}
            <Spinner />
        {:else if status === "success"}
            <CircleCheck class="cx-i" aria-hidden="true" />
        {:else}
            Verify <ChevronRight class="cx-i cx-chev" aria-hidden="true" />
        {/if}
    </button>
    <button
        class="cx-btn cx-btn--ghost cx-btn--block"
        type="button"
        disabled={status !== "idle"}
        onclick={() => {
            useRecoveryCode = !useRecoveryCode;
            otpValue = "";
        }}
    >
        {useRecoveryCode ? "Use authenticator app" : "Use a recovery code"}
    </button>
</form>

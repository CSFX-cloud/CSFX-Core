<script lang="ts">
    import { ChevronRight, CircleCheck } from "@lucide/svelte";
    import PasswordInput from "$lib/components/auth/password-input.svelte";
    import { goto } from "$app/navigation";
    import { changePassword } from "$lib/auth/api";
    import { auth } from "$lib/auth/store.svelte";
    import Spinner from "$lib/components/ui/spinner/spinner.svelte";
    import { toast } from "svelte-sonner";

    type Status = "idle" | "loading" | "success";

    const MIN_PASSWORD_LENGTH = 8;

    let newPassword = $state("");
    let confirmPassword = $state("");
    let status = $state<Status>("idle");

    const tooShort = $derived(newPassword.length > 0 && newPassword.length < MIN_PASSWORD_LENGTH);
    const mismatch = $derived(confirmPassword.length > 0 && newPassword !== confirmPassword);
    const canSubmit = $derived(newPassword.length >= MIN_PASSWORD_LENGTH && newPassword === confirmPassword && status === "idle");

    async function handleSubmit() {
        if (!canSubmit || !auth.user) return;
        status = "loading";
        try {
            await changePassword("", newPassword);
            status = "success";
            setTimeout(() => goto("/", { invalidateAll: true }), 600);
        } catch {
            status = "idle";
            toast.error("Failed to change password", {
                description: "Please try again",
            });
        }
    }
</script>

<form
    class="su-pane"
    onsubmit={(event) => {
        event.preventDefault();
        handleSubmit();
    }}
>
    <div style="display: grid; gap: 12px">
        <h1 class="cx-headline cx-auth__title">Change your password.</h1>
        <p class="su-lead">A new password is required before you continue.</p>
    </div>

    <div style="display: grid; gap: 16px">
        <div class="cx-field">
            <label class="cx-label" for="new-password">New password</label>
            <PasswordInput id="new-password" autocomplete="new-password" placeholder="At least {MIN_PASSWORD_LENGTH} characters" bind:value={newPassword} />
            {#if tooShort}
                <p class="cx-hint cx-hint--error">
                    At least {MIN_PASSWORD_LENGTH} characters ({newPassword.length} / {MIN_PASSWORD_LENGTH})
                </p>
            {/if}
        </div>
        <div class="cx-field">
            <label class="cx-label" for="confirm-password">Confirm password</label>
            <PasswordInput id="confirm-password" autocomplete="new-password" invalid={mismatch} bind:value={confirmPassword} />
            {#if mismatch}<p class="cx-hint cx-hint--error">Passwords do not match</p>{/if}
        </div>
    </div>

    <button class="cx-btn cx-btn--primary cx-btn--block" type="submit" disabled={!canSubmit} aria-busy={status === "loading"}>
        {#if status === "loading"}
            <Spinner />
        {:else if status === "success"}
            <CircleCheck class="cx-i" aria-hidden="true" />
        {:else}
            Change password <ChevronRight class="cx-i cx-chev" aria-hidden="true" />
        {/if}
    </button>
</form>
